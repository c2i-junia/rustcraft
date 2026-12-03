//! A GET over a Unix socket, in HTTP/1.0: the server closes the connection after its answer, so
//! that the body is all that comes until then. Enough for Docker's API, and no more.

use std::{io, path::Path, time::Duration};

use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::UnixStream,
};

/// An answer: its status, its `Content-Type` and its body.
#[derive(Debug)]
pub struct Answer {
    pub status: u16,
    pub content_type: String,
    pub body: Vec<u8>,
}

/// GETs `path` (with its query) on the HTTP server of `socket`, within `timeout`. A body over
/// `limit` bytes is an error.
pub async fn get(socket: &Path, path: &str, limit: usize, timeout: Duration) -> io::Result<Answer> {
    tokio::time::timeout(timeout, get_now(socket, path, limit))
        .await
        .map_err(|_| io::Error::new(io::ErrorKind::TimedOut, "no answer in time"))?
}

async fn get_now(socket: &Path, path: &str, limit: usize) -> io::Result<Answer> {
    let mut stream = UnixStream::connect(socket).await?;
    stream
        .write_all(format!("GET {path} HTTP/1.0\r\nHost: localhost\r\n\r\n").as_bytes())
        .await?;
    let mut bytes = Vec::new();
    // the headers come on top of the body
    let most = limit as u64 + 64 * 1024;
    (&mut stream).take(most + 1).read_to_end(&mut bytes).await?;
    if bytes.len() as u64 > most {
        return Err(invalid("the answer is too long"));
    }
    parse(&bytes, limit)
}

fn invalid(what: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, what.to_owned())
}

/// Reads an answer: the status line, the headers, and the body, unchunked when it is chunked.
pub fn parse(bytes: &[u8], limit: usize) -> io::Result<Answer> {
    let end = bytes
        .windows(4)
        .position(|window| window == b"\r\n\r\n")
        .ok_or_else(|| invalid("the answer has no end of headers"))?;
    let head = std::str::from_utf8(&bytes[..end]).map_err(|_| invalid("headers not in UTF-8"))?;
    let mut lines = head.split("\r\n");
    let status = lines
        .next()
        .and_then(|line| line.split(' ').nth(1))
        .and_then(|code| code.parse().ok())
        .ok_or_else(|| invalid("no status"))?;
    let mut content_type = String::new();
    let mut chunked = false;
    for line in lines {
        let Some((name, value)) = line.split_once(':') else {
            continue;
        };
        let value = value.trim();
        if name.eq_ignore_ascii_case("content-type") {
            content_type = value.to_owned();
        } else if name.eq_ignore_ascii_case("transfer-encoding") {
            chunked = value.eq_ignore_ascii_case("chunked");
        }
    }
    let rest = &bytes[end + 4..];
    let body = if chunked {
        unchunk(rest)?
    } else {
        rest.to_vec()
    };
    if body.len() > limit {
        return Err(invalid("the answer is too long"));
    }
    Ok(Answer {
        status,
        content_type,
        body,
    })
}

/// The body of a chunked answer.
fn unchunk(mut rest: &[u8]) -> io::Result<Vec<u8>> {
    let mut body = Vec::new();
    loop {
        let line = rest
            .windows(2)
            .position(|window| window == b"\r\n")
            .ok_or_else(|| invalid("a chunk without its size"))?;
        let size = std::str::from_utf8(&rest[..line])
            .ok()
            .and_then(|size| usize::from_str_radix(size.split(';').next()?.trim(), 16).ok())
            .ok_or_else(|| invalid("a chunk of no size"))?;
        rest = &rest[line + 2..];
        if size == 0 {
            return Ok(body);
        }
        let chunk = rest
            .get(..size)
            .ok_or_else(|| invalid("a chunk cut short"))?;
        body.extend_from_slice(chunk);
        rest = rest.get(size + 2..).unwrap_or_default();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_answer_is_read_plain_or_chunked() {
        let plain = parse(
            b"HTTP/1.0 200 OK\r\nContent-Type: application/json\r\n\r\n{\"a\":1}",
            100,
        )
        .unwrap();
        assert_eq!(plain.status, 200);
        assert_eq!(plain.content_type, "application/json");
        assert_eq!(plain.body, b"{\"a\":1}");
        let chunked = parse(
            b"HTTP/1.1 404 Not Found\r\nTransfer-Encoding: chunked\r\n\r\n3\r\nabc\r\n2\r\nde\r\n0\r\n\r\n",
            100,
        )
        .unwrap();
        assert_eq!(chunked.status, 404);
        assert_eq!(chunked.body, b"abcde");
        assert!(parse(b"HTTP/1.0 200 OK\r\n\r\n0123456789", 5).is_err());
        assert!(parse(b"garbage", 5).is_err());
    }
}
