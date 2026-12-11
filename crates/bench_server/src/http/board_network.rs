//! Whether a board's firmware network is up (the first-run checklist, spec 07).
use super::error::ApiError;
use super::Shared;
use axum::extract::{Path, State};
use axum::Json;
use bench_config::board_api::{BoardNetwork, BoardState};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

/// The port redirect accepts connections before the firmware listens, so only an answer counts.
async fn answers(host: &str, port: u16) -> bool {
    let exchange = async {
        let mut stream = TcpStream::connect((host, port)).await.ok()?;
        stream.write_all(b"GET / HTTP/1.0\r\n\r\n").await.ok()?;
        let mut first = [0_u8; 5];
        stream.read_exact(&mut first).await.ok()?;
        Some(&first == b"HTTP/")
    };
    tokio::time::timeout(Duration::from_millis(700), exchange).await.ok().flatten().unwrap_or(false)
}

/// `GET /boards/{id}/network`.
pub async fn network(
    State(state): State<Shared>,
    Path(id): Path<String>,
) -> Result<Json<BoardNetwork>, ApiError> {
    let board = super::boards::parse(&id)?;
    let definition = state.boards.read(&board).map_err(|e| super::boards::store_error(&e))?;
    let is_running = state.runtime.status(&definition.board_id).state == Some(BoardState::Running);
    let port = definition.ports.redirects.iter().find(|r| r.name == "http").map(|r| r.host_port);
    let host = if definition.ports.bind == "0.0.0.0" { "127.0.0.1" } else { definition.ports.bind.as_str() };
    let is_ready = match port {
        Some(port) if is_running => answers(host, port).await,
        _ => false,
    };
    Ok(Json(BoardNetwork { is_ready }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::net::TcpListener;

    #[tokio::test]
    async fn only_an_http_answer_counts_as_ready() {
        for (reply, expected) in [(&b"HTTP/1.1 200 OK\r\n\r\n"[..], true), (&b""[..], false)] {
            let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
            let port = listener.local_addr().unwrap().port();
            let server = tokio::spawn(async move {
                let (mut stream, _) = listener.accept().await.unwrap();
                let mut request = [0_u8; 64];
                let _ = stream.read(&mut request).await.unwrap();
                stream.write_all(reply).await.unwrap();
            });
            assert_eq!(answers("127.0.0.1", port).await, expected);
            server.await.unwrap();
        }
    }
}
