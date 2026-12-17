//! Network front of the fast board: the firmware's HTTP server (static files from `/sd/www`) and the `/command`
//! and `/upload` WebSockets, served on listening sockets the bench bound and passed in (plan 31). Every accepted
//! WebSocket `/command` connection becomes a console; its bytes go to the engine as [`NetEvent`]s and the
//! engine's replies come back as frames, one text frame per firmware `printf` (one [`ConsoleOutput::send`]).
//!
//! The behaviour (status lines, headers, content types, upgrade rules, `/upload` state machine, close frames) is
//! the firmware's, see `docs/plan/31-phase-fast-mode.md` and the console research.
use tokio::sync::mpsc;

/// Identifies one console connection for the lifetime of the process (never reused).
pub type ConsoleId = u64;

/// A frame the engine sends to a console.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OutFrame {
    /// One text frame (bytes as the firmware printed them).
    Text(Vec<u8>),
    /// Send the close frame `88 02 03 e8` and drop the connection.
    Close,
}

/// Sending half of a console's output.
#[derive(Debug, Clone)]
pub struct ConsoleOutput {
    sender: mpsc::UnboundedSender<OutFrame>,
}

impl ConsoleOutput {
    /// Wraps a sender.
    pub fn new(sender: mpsc::UnboundedSender<OutFrame>) -> Self {
        Self { sender }
    }

    /// Sends one text frame; a closed connection is ignored (the firmware drops output to a gone client).
    pub fn send(&self, bytes: impl Into<Vec<u8>>) {
        let bytes = bytes.into();
        if !bytes.is_empty() {
            let _ = self.sender.send(OutFrame::Text(bytes));
        }
    }

    /// Asks the connection to close.
    pub fn close(&self) {
        let _ = self.sender.send(OutFrame::Close);
    }

    /// The connection is gone.
    pub fn is_closed(&self) -> bool {
        self.sender.is_closed()
    }
}

/// What the network tells the engine.
#[derive(Debug)]
pub enum NetEvent {
    /// A `/command` WebSocket opened.
    Opened {
        /// Its id.
        console: ConsoleId,
        /// Where replies go.
        output: ConsoleOutput,
    },
    /// Payload bytes of one client frame (text or binary), in order.
    Input {
        /// Console.
        console: ConsoleId,
        /// Bytes.
        bytes: Vec<u8>,
    },
    /// The connection closed.
    Closed {
        /// Console.
        console: ConsoleId,
    },
}

mod http;
mod server;
#[cfg(test)]
mod tests;
mod upload;
mod websocket;
pub use server::*;
