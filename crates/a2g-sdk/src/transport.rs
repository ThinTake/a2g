//! Local IPC transport for A2G SDK (§3.1, §3.3).
//!
//! Windows: `\\.\pipe\agentbus-<safe_username>-v1`
//! Unix: `$XDG_RUNTIME_DIR/agentbus/abusd.sock` or `/tmp/agentbus-<uid>/abusd.sock`
//! Framing: Compact NDJSON terminated by `\n`, capped at 16 MB.

use tokio::io::{AsyncRead, AsyncWrite};
use tokio_util::codec::{Framed, LinesCodec};

use crate::error::A2gSdkError;

/// Max frame size per spec §3.3 (16 MB).
pub const MAX_LINE_LEN: usize = 16 * 1024 * 1024;

/// Default IPC endpoint per platform (§3.1).
pub fn default_ipc_endpoint() -> String {
    #[cfg(windows)]
    {
        default_pipe_name()
    }
    #[cfg(unix)]
    {
        if let Ok(dir) = std::env::var("XDG_RUNTIME_DIR") {
            return format!("{dir}/agentbus/abusd.sock");
        }
        #[cfg(target_os = "macos")]
        {
            if let Some(home) = std::env::var_os("HOME") {
                let mut p = std::path::PathBuf::from(home);
                p.push("Library/Application Support/agentbus/abusd.sock");
                return p.to_string_lossy().to_string();
            }
        }
        let uid = std::env::var("UID").unwrap_or_else(|_| "1000".to_string());
        format!("/tmp/agentbus-{uid}/abusd.sock")
    }
}

#[cfg(windows)]
pub fn default_pipe_name() -> String {
    let user = std::env::var("USERNAME")
        .or_else(|_| std::env::var("USER"))
        .unwrap_or_else(|_| "default".to_string());
    let safe: String = user
        .chars()
        .map(|c| if c.is_alphanumeric() { c } else { '_' })
        .collect();
    format!(r"\\.\pipe\agentbus-{safe}-v1")
}

pub fn is_pipe_endpoint(s: &str) -> bool {
    s.starts_with(r"\\.\pipe\") || s.starts_with(r"\\?\pipe\")
}

/// Generic framed stream over any AsyncRead + AsyncWrite.
pub type FramedStream<S> = Framed<S, LinesCodec>;

pub fn make_codec() -> LinesCodec {
    LinesCodec::new_with_max_length(MAX_LINE_LEN)
}

/// Connects to the local IPC endpoint based on platform and path.
pub async fn connect_ipc(
    endpoint: &str,
) -> Result<FramedStream<Box<dyn TokioStreamTrait>>, A2gSdkError> {
    #[cfg(windows)]
    {
        if is_pipe_endpoint(endpoint) {
            use tokio::net::windows::named_pipe::ClientOptions;
            let client = ClientOptions::new().open(endpoint)?;
            let boxed: Box<dyn TokioStreamTrait> = Box::new(client);
            return Ok(Framed::new(boxed, make_codec()));
        }
        Err(A2gSdkError::Internal(format!(
            "Invalid Windows named pipe endpoint: {endpoint}"
        )))
    }

    #[cfg(unix)]
    {
        use tokio::net::UnixStream;
        let stream = UnixStream::connect(endpoint).await?;
        let boxed: Box<dyn TokioStreamTrait> = Box::new(stream);
        Ok(Framed::new(boxed, make_codec()))
    }
}

pub trait TokioStreamTrait: AsyncRead + AsyncWrite + Send + Sync + Unpin {}
impl<T: AsyncRead + AsyncWrite + Send + Sync + Unpin> TokioStreamTrait for T {}
