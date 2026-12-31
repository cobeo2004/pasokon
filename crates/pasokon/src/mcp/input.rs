//! Stdin that reports its end to the shutdown token.

use tokio::io::DuplexStream;
use tokio_util::sync::CancellationToken;

const BUFFER_BYTES: usize = 64 * 1024;

/// Standard input for the MCP server; its end or an error cancels `shutdown`.
///
/// A task of its own reads it: rmcp stops reading while it answers a malformed message, and a
/// client that no longer reads stdout would then hide the end of its input.
pub fn stdin(shutdown: CancellationToken) -> DuplexStream {
    let (mut writer, reader) = tokio::io::duplex(BUFFER_BYTES);
    tokio::spawn(async move {
        let _ = tokio::io::copy(&mut tokio::io::stdin(), &mut writer).await;
        shutdown.cancel();
    });
    reader
}
