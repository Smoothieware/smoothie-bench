//! Owns the accepted HTTP connections through the drain deadline.
use super::{router, system, Shared};
use axum::body::Body;
use axum::extract::ConnectInfo;
use axum::{Extension, Router};
use hyper::server::conn::http1::Builder;
use hyper_util::rt::TokioIo;
use hyper_util::service::TowerToHyperService;
use std::future::Future;
use std::pin::pin;
use std::sync::Arc;
use std::time::Duration;
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::watch;
use tokio::task::JoinSet;
use tower::ServiceExt;

const DRAIN_LIMIT: Duration = Duration::from_secs(2);

async fn wait_for_shutdown(mut closing: watch::Receiver<bool>) {
    let _ = closing.wait_for(|closing| *closing).await;
}

async fn connection(stream: TcpStream, app: Router, closing: watch::Receiver<bool>) {
    let service =
        TowerToHyperService::new(app.map_request(|request: axum::http::Request<_>| request.map(Body::new)));
    let mut connection = pin!(Builder::new().serve_connection(TokioIo::new(stream), service).with_upgrades());
    tokio::select! {
        _ = &mut connection => {}
        () = wait_for_shutdown(closing) => {
            connection.as_mut().graceful_shutdown();
            let _ = connection.await;
        }
    }
}

/// Serves the API until shutdown is requested and its connections have closed or timed out.
///
/// # Errors
/// An I/O error preparing the listener.
pub async fn serve(
    listener: TcpListener,
    state: Shared,
    shutdown: impl Future<Output = ()> + Send + 'static,
) -> std::io::Result<()> {
    listener.local_addr()?;
    let sampling = tokio::spawn(system::sample_processes(Arc::clone(&state)));
    let app = router(Arc::clone(&state));
    let closing = state.closing.subscribe();
    let mut shutdown_requested = pin!(wait_for_shutdown(closing.clone()));
    let mut connections = JoinSet::new();
    let mut shutdown = pin!(shutdown);
    let result = loop {
        tokio::select! {
            biased;
            () = &mut shutdown => {
                state.request_shutdown("signal");
                break Ok(());
            }
            () = &mut shutdown_requested => break Ok(()),
            Some(_) = connections.join_next(), if !connections.is_empty() => {}
            accepted = listener.accept() => match accepted {
                Ok((stream, peer)) => {
                    connections.spawn(connection(
                        stream, app.clone().layer(Extension(ConnectInfo(peer))), closing.clone(),
                    ));
                }
                Err(error) if matches!(error.kind(), std::io::ErrorKind::Interrupted |
                    std::io::ErrorKind::ConnectionAborted | std::io::ErrorKind::ConnectionReset) => {}
                Err(error) => {
                    state.request_shutdown("API listener failed");
                    break Err(error);
                }
            }
        }
    };
    drop(listener);
    sampling.abort();
    let mut sockets = state.sockets.subscribe();
    let drained = tokio::time::timeout(DRAIN_LIMIT, async {
        while connections.join_next().await.is_some() {}
        // After the HTTP tasks have gone, there can be no new WebSocket upgrades.
        let _ = sockets.wait_for(|count| *count == 0).await;
    })
    .await;
    if drained.is_err() {
        connections.shutdown().await;
    }
    result
}
