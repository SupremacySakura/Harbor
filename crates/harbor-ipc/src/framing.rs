use serde::Serialize;
use tokio::io::{AsyncBufRead, AsyncBufReadExt, AsyncWrite, AsyncWriteExt};

pub(crate) enum ReadFrameError {
    TooLarge { max_bytes: usize },
    Io(std::io::Error),
}

pub(crate) enum WriteFrameError {
    TooLarge { max_bytes: usize },
    Serialize(serde_json::Error),
    Io(std::io::Error),
}

/// Read a single newline-delimited frame without allocating beyond `max_bytes`.
///
/// Returns `Ok(0)` on clean EOF with no buffered bytes.
pub(crate) async fn read_bounded_line<R>(
    reader: &mut R,
    buf: &mut Vec<u8>,
    max_bytes: usize,
) -> Result<usize, ReadFrameError>
where
    R: AsyncBufRead + Unpin,
{
    buf.clear();

    loop {
        let available = reader.fill_buf().await.map_err(ReadFrameError::Io)?;
        if available.is_empty() {
            return Ok(buf.len());
        }

        if let Some(newline_idx) = available.iter().position(|byte| *byte == b'\n') {
            let take = newline_idx + 1;
            if buf.len().saturating_add(take) > max_bytes {
                return Err(ReadFrameError::TooLarge { max_bytes });
            }
            buf.extend_from_slice(&available[..take]);
            reader.consume(take);
            return Ok(buf.len());
        }

        if buf.len().saturating_add(available.len()) > max_bytes {
            return Err(ReadFrameError::TooLarge { max_bytes });
        }

        let len = available.len();
        buf.extend_from_slice(available);
        reader.consume(len);
    }
}

/// Serialize `value` as a single NDJSON line and write it if within `max_bytes`.
pub(crate) async fn write_json_line<W, T>(
    writer: &mut W,
    value: &T,
    max_bytes: usize,
) -> Result<(), WriteFrameError>
where
    W: AsyncWrite + Unpin,
    T: Serialize,
{
    let mut encoded = serde_json::to_vec(value).map_err(WriteFrameError::Serialize)?;
    if encoded.len().saturating_add(1) > max_bytes {
        return Err(WriteFrameError::TooLarge { max_bytes });
    }
    encoded.push(b'\n');
    writer
        .write_all(&encoded)
        .await
        .map_err(WriteFrameError::Io)?;
    writer.flush().await.map_err(WriteFrameError::Io)?;
    Ok(())
}
