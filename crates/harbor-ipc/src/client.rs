use serde::de::DeserializeOwned;
use thiserror::Error;
use tokio::io::{AsyncRead, AsyncWrite, BufReader, ReadHalf, WriteHalf};

use crate::endpoint::{EndpointError, IpcEndpoint};
use crate::framing::{ReadFrameError, WriteFrameError, read_bounded_line, write_json_line};
use crate::protocol::{
    ControlCommand, IpcError, IpcRequest, IpcResponse, IpcResult, MAX_FRAME_BYTES, PROTOCOL_VERSION,
};

#[cfg(unix)]
type Transport = tokio::net::UnixStream;
#[cfg(windows)]
type Transport = tokio::net::windows::named_pipe::NamedPipeClient;

/// Errors returned by [`IpcClient`].
#[derive(Debug, Error)]
pub enum ClientError {
    /// No running Harbor desktop IPC server was found at the target endpoint.
    #[error("Harbor desktop IPC server is not running at {endpoint}")]
    NotRunning {
        endpoint: String,
        #[source]
        source: std::io::Error,
    },
    #[error(transparent)]
    Endpoint(#[from] EndpointError),
    #[error(transparent)]
    Remote(#[from] IpcError),
    #[error("IPC frame exceeded maximum size of {max_bytes} bytes")]
    FrameTooLarge { max_bytes: usize },
    #[error("IPC protocol error: {0}")]
    Protocol(String),
    #[error(transparent)]
    Serialization(#[from] serde_json::Error),
    #[error(transparent)]
    Io(#[from] std::io::Error),
}

/// Async NDJSON RPC client connecting `harbor-cli` to the Harbor desktop app.
pub struct IpcClient {
    endpoint: IpcEndpoint,
    reader: BufReader<ReadHalf<Transport>>,
    writer: WriteHalf<Transport>,
    line_buf: Vec<u8>,
    next_id: u64,
}

impl IpcClient {
    /// Connect to the given local IPC endpoint.
    ///
    /// Returns [`ClientError::NotRunning`] when no desktop server is listening so
    /// the CLI can prompt or handle `--launch`.
    pub async fn connect(endpoint: &IpcEndpoint) -> Result<Self, ClientError> {
        let stream = connect_transport(endpoint).await?;
        Ok(Self::from_stream(endpoint.clone(), stream))
    }

    fn from_stream(endpoint: IpcEndpoint, stream: Transport) -> Self
    where
        Transport: AsyncRead + AsyncWrite,
    {
        let (read_half, write_half) = tokio::io::split(stream);
        Self {
            endpoint,
            reader: BufReader::new(read_half),
            writer: write_half,
            line_buf: Vec::new(),
            next_id: 1,
        }
    }

    /// Return the connected endpoint.
    pub fn endpoint(&self) -> &IpcEndpoint {
        &self.endpoint
    }

    /// Send a control command and return the raw JSON payload on success.
    pub async fn request(
        &mut self,
        command: ControlCommand,
    ) -> Result<serde_json::Value, ClientError> {
        let id = format!("req-{}", self.next_id);
        self.next_id = self.next_id.wrapping_add(1);

        let request = IpcRequest::new(id.clone(), command);
        match write_json_line(&mut self.writer, &request, MAX_FRAME_BYTES).await {
            Ok(()) => {}
            Err(WriteFrameError::TooLarge { max_bytes }) => {
                return Err(ClientError::FrameTooLarge { max_bytes });
            }
            Err(WriteFrameError::Serialize(err)) => return Err(ClientError::Serialization(err)),
            Err(WriteFrameError::Io(err)) => return Err(ClientError::Io(err)),
        }

        let len =
            match read_bounded_line(&mut self.reader, &mut self.line_buf, MAX_FRAME_BYTES).await {
                Ok(0) => {
                    return Err(ClientError::Protocol(
                        "IPC server closed connection before responding".to_owned(),
                    ));
                }
                Ok(n) => n,
                Err(ReadFrameError::TooLarge { max_bytes }) => {
                    return Err(ClientError::FrameTooLarge { max_bytes });
                }
                Err(ReadFrameError::Io(err)) => return Err(ClientError::Io(err)),
            };

        let response: IpcResponse = serde_json::from_slice(&self.line_buf[..len])?;

        if response.version != PROTOCOL_VERSION {
            return Err(ClientError::Protocol(format!(
                "unsupported server protocol version {}; expected {PROTOCOL_VERSION}",
                response.version
            )));
        }

        if !response.id.is_empty() && response.id != id {
            return Err(ClientError::Protocol(format!(
                "mismatched response id: expected {id}, got {}",
                response.id
            )));
        }

        match response.result {
            IpcResult::Ok { data } => Ok(data),
            IpcResult::Err { error } => Err(ClientError::Remote(error)),
        }
    }

    /// Send a control command and deserialize the response payload into `T`.
    pub async fn request_typed<T>(&mut self, command: ControlCommand) -> Result<T, ClientError>
    where
        T: DeserializeOwned,
    {
        let value = self.request(command).await?;
        Ok(serde_json::from_value(value)?)
    }
}

#[cfg(unix)]
async fn connect_transport(endpoint: &IpcEndpoint) -> Result<Transport, ClientError> {
    let path = endpoint.as_path();
    tokio::net::UnixStream::connect(path)
        .await
        .map_err(|source| {
            if matches!(
                source.kind(),
                std::io::ErrorKind::NotFound | std::io::ErrorKind::ConnectionRefused
            ) {
                ClientError::NotRunning {
                    endpoint: endpoint.display_label(),
                    source,
                }
            } else {
                ClientError::Io(source)
            }
        })
}

#[cfg(windows)]
async fn connect_transport(endpoint: &IpcEndpoint) -> Result<Transport, ClientError> {
    use tokio::net::windows::named_pipe::ClientOptions;

    const ERROR_PIPE_BUSY: i32 = 231;
    let pipe_name = endpoint.as_pipe_name();

    for attempt in 0..5 {
        match ClientOptions::new().open(pipe_name) {
            Ok(client) => return Ok(client),
            Err(source) if source.raw_os_error() == Some(ERROR_PIPE_BUSY) && attempt < 4 => {
                tokio::time::sleep(std::time::Duration::from_millis(10)).await;
            }
            Err(source) if source.kind() == std::io::ErrorKind::NotFound => {
                return Err(ClientError::NotRunning {
                    endpoint: endpoint.display_label(),
                    source,
                });
            }
            Err(source) => return Err(ClientError::Io(source)),
        }
    }

    Err(ClientError::Io(std::io::Error::new(
        std::io::ErrorKind::TimedOut,
        format!("timed out waiting for busy named pipe {pipe_name}"),
    )))
}
