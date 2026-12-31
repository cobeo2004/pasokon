//! Stdin that reports its end to the shutdown token.

use std::io;
use std::pin::Pin;
use std::task::{Context, Poll};

use tokio::io::{AsyncRead, ReadBuf};
use tokio_util::sync::CancellationToken;

/// Wraps a reader and cancels `shutdown` when a read gives no bytes or fails.
pub struct EndOfInput<R> {
    inner: R,
    shutdown: CancellationToken,
}

impl<R> EndOfInput<R> {
    /// Wraps one reader.
    pub fn new(inner: R, shutdown: CancellationToken) -> Self {
        Self { inner, shutdown }
    }
}

/// Wraps standard input for the MCP server.
pub fn stdin(shutdown: CancellationToken) -> EndOfInput<tokio::io::Stdin> {
    EndOfInput::new(tokio::io::stdin(), shutdown)
}

impl<R: AsyncRead + Unpin> AsyncRead for EndOfInput<R> {
    fn poll_read(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        let this = self.get_mut();
        let before = buf.filled().len();
        let outcome = Pin::new(&mut this.inner).poll_read(cx, buf);
        let ended = match &outcome {
            Poll::Ready(Ok(())) => buf.filled().len() == before,
            Poll::Ready(Err(_)) => true,
            Poll::Pending => false,
        };
        if ended {
            this.shutdown.cancel();
        }
        outcome
    }
}
