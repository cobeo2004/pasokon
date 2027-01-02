//! The minimal HTTP/1.1 and gRPC-Web framing the fake desktop answers.

use std::path::Path;
use std::sync::Arc;

use serde_json::Value;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::tcp::{OwnedReadHalf, OwnedWriteHalf};
use tokio::net::{TcpListener, TcpStream};

use super::{HoldWhen, Inner};

pub(super) async fn serve(listener: TcpListener, inner: Arc<Inner>) {
    loop {
        let Ok((stream, _)) = listener.accept().await else {
            return;
        };
        let inner = Arc::clone(&inner);
        tokio::spawn(async move {
            let _ = connection(stream, inner).await;
        });
    }
}

async fn connection(stream: TcpStream, inner: Arc<Inner>) -> std::io::Result<()> {
    let (read_half, write_half) = stream.into_split();
    let Some((path, payload)) = read_request(read_half).await? else {
        return Ok(());
    };
    dispatch(&path, &payload, inner, write_half).await
}

async fn read_request(read_half: OwnedReadHalf) -> std::io::Result<Option<(String, Vec<u8>)>> {
    let mut reader = BufReader::new(read_half);
    let mut line = String::new();
    if reader.read_line(&mut line).await? == 0 {
        return Ok(None);
    }
    let path = line.split_whitespace().nth(1).unwrap_or("").to_string();
    let mut length = 0usize;
    let mut chunked = false;
    loop {
        line.clear();
        if reader.read_line(&mut line).await? == 0 {
            break;
        }
        let trimmed = line.trim_end();
        if trimmed.is_empty() {
            break;
        }
        if let Some((name, value)) = trimmed.split_once(':') {
            let name = name.trim().to_ascii_lowercase();
            let value = value.trim();
            if name == "content-length" {
                length = value.parse().unwrap_or(0);
            }
            if name == "transfer-encoding" && value.to_ascii_lowercase().contains("chunked") {
                chunked = true;
            }
        }
    }
    let mut body = Vec::new();
    if chunked {
        loop {
            line.clear();
            if reader.read_line(&mut line).await? == 0 {
                break;
            }
            let size = usize::from_str_radix(line.trim(), 16).unwrap_or(0);
            if size == 0 {
                break;
            }
            let mut chunk = vec![0u8; size];
            reader.read_exact(&mut chunk).await?;
            body.extend_from_slice(&chunk);
            let mut crlf = [0u8; 2];
            let _ = reader.read_exact(&mut crlf).await;
        }
    } else if length > 0 {
        body.resize(length, 0);
        reader.read_exact(&mut body).await?;
    }
    let frame = unframe(&body);
    Ok(Some((path, frame.to_vec())))
}

fn unframe(body: &[u8]) -> &[u8] {
    if body.len() < 5 || body[0] != 0 {
        return &[];
    }
    let len = u32::from_be_bytes([body[1], body[2], body[3], body[4]]) as usize;
    let end = (5 + len).min(body.len());
    &body[5..end]
}

async fn dispatch(
    path: &str,
    payload: &[u8],
    inner: Arc<Inner>,
    mut write: OwnedWriteHalf,
) -> std::io::Result<()> {
    if path.ends_with("/GetCapabilities") {
        return unary(&mut write, vec![Vec::new()], 0).await;
    }
    if path.ends_with("/StartProcess") {
        return super::process::start(inner, write, payload).await;
    }
    if path.ends_with("/ConnectProcess") {
        return super::managed::connect(inner, write, payload).await;
    }
    if path.ends_with("/ListProcesses") {
        let Some(answer) = super::managed::list_after_wait(&inner, payload).await else {
            return unary(&mut write, Vec::new(), 14).await;
        };
        return unary(&mut write, vec![answer], 0).await;
    }
    if path.ends_with("/Stat") {
        let answer = super::fs::stat(&inner, payload);
        return unary(&mut write, vec![answer], 0).await;
    }
    if path.ends_with("/SendInput") {
        super::process::send_input(&inner, payload);
        return unary(&mut write, vec![Vec::new()], 0).await;
    }
    if path.ends_with("/CloseStdin") {
        super::process::close_stdin(&inner, payload);
        return unary(&mut write, vec![Vec::new()], 0).await;
    }
    if path.ends_with("/SignalProcess") {
        if !super::managed::signal(&inner, payload) {
            super::process::signal_process(&inner, payload);
        }
        return unary(&mut write, vec![Vec::new()], 0).await;
    }
    if path.ends_with("/BeginUpload") {
        let answer = super::upload::begin(&inner, payload).await;
        return unary(&mut write, vec![answer], 0).await;
    }
    if path.ends_with("/UploadChunk") {
        let answer = super::upload::chunk(&inner, payload);
        return unary(&mut write, vec![answer], 0).await;
    }
    if path.ends_with("/CommitUpload") {
        let answer = super::upload::commit(&inner, payload);
        return unary(&mut write, vec![answer], 0).await;
    }
    if path.ends_with("/AbortUpload") {
        super::upload::abort(&inner, payload);
        return unary(&mut write, vec![Vec::new()], 0).await;
    }
    unary(&mut write, Vec::new(), 12).await
}

fn frame(out: &mut Vec<u8>, kind: u8, data: &[u8]) {
    out.push(kind);
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    out.extend_from_slice(data);
}

pub(super) async fn unary(
    write: &mut OwnedWriteHalf,
    messages: Vec<Vec<u8>>,
    status: i32,
) -> std::io::Result<()> {
    let mut frames = Vec::new();
    for message in messages {
        frame(&mut frames, 0, &message);
    }
    let trailers = format!("grpc-status: {status}\r\n");
    frame(&mut frames, 0x80, trailers.as_bytes());
    let head = format!(
        "HTTP/1.1 200 OK\r\ncontent-type: application/grpc-web+proto\r\ncontent-length: {}\r\nconnection: close\r\n\r\n",
        frames.len()
    );
    write.write_all(head.as_bytes()).await?;
    write.write_all(&frames).await?;
    write.flush().await
}

pub(super) async fn stream_headers(write: &mut OwnedWriteHalf) -> std::io::Result<()> {
    let head = "HTTP/1.1 200 OK\r\ncontent-type: application/grpc-web+proto\r\ntransfer-encoding: chunked\r\nconnection: close\r\n\r\n";
    write.write_all(head.as_bytes()).await?;
    write.flush().await
}

pub(super) async fn stream_message(
    write: &mut OwnedWriteHalf,
    message: &[u8],
) -> std::io::Result<()> {
    let mut frames = Vec::new();
    frame(&mut frames, 0, message);
    let head = format!("{:x}\r\n", frames.len());
    write.write_all(head.as_bytes()).await?;
    write.write_all(&frames).await?;
    write.write_all(b"\r\n").await?;
    write.flush().await
}

pub(super) async fn stream_end(write: &mut OwnedWriteHalf) -> std::io::Result<()> {
    let mut frames = Vec::new();
    frame(&mut frames, 0x80, b"grpc-status: 0\r\n");
    let head = format!("{:x}\r\n", frames.len());
    write.write_all(head.as_bytes()).await?;
    write.write_all(&frames).await?;
    write.write_all(b"\r\n0\r\n\r\n").await?;
    write.flush().await
}

pub(super) enum Val<'a> {
    Var(u64),
    Bytes(&'a [u8]),
}

pub(super) fn parse_fields(mut data: &[u8]) -> Vec<(u32, Val<'_>)> {
    let mut out = Vec::new();
    while !data.is_empty() {
        let Some((key, rest)) = varint(data) else {
            break;
        };
        data = rest;
        let field = (key >> 3) as u32;
        match key & 7 {
            0 => {
                let Some((value, rest)) = varint(data) else {
                    break;
                };
                out.push((field, Val::Var(value)));
                data = rest;
            }
            2 => {
                let Some((len, rest)) = varint(data) else {
                    break;
                };
                let len = len as usize;
                if rest.len() < len {
                    break;
                }
                out.push((field, Val::Bytes(&rest[..len])));
                data = &rest[len..];
            }
            1 => {
                if data.len() < 8 {
                    break;
                }
                data = &data[8..];
            }
            5 => {
                if data.len() < 4 {
                    break;
                }
                data = &data[4..];
            }
            _ => break,
        }
    }
    out
}

fn varint(data: &[u8]) -> Option<(u64, &[u8])> {
    let mut value = 0u64;
    let mut shift = 0u32;
    for (index, byte) in data.iter().enumerate() {
        value |= u64::from(byte & 0x7f) << shift;
        if byte & 0x80 == 0 {
            return Some((value, &data[index + 1..]));
        }
        shift += 7;
        if shift >= 64 {
            return None;
        }
    }
    None
}

pub(super) fn value_varint<'a>(fields: &[(u32, Val<'a>)], field: u32) -> Option<u64> {
    fields.iter().find_map(|(number, value)| match value {
        Val::Var(var) if *number == field => Some(*var),
        _ => None,
    })
}

pub(super) fn value_bytes<'a>(fields: &[(u32, Val<'a>)], field: u32) -> Option<&'a [u8]> {
    fields.iter().find_map(|(number, value)| match value {
        Val::Bytes(bytes) if *number == field => Some(*bytes),
        _ => None,
    })
}

pub(super) fn value_str(fields: &[(u32, Val<'_>)], field: u32) -> Option<String> {
    let bytes = value_bytes(fields, field)?;
    std::str::from_utf8(bytes).ok().map(str::to_string)
}

pub(super) fn all_strings(fields: &[(u32, Val<'_>)], field: u32) -> Vec<String> {
    fields
        .iter()
        .filter_map(|(number, value)| match value {
            Val::Bytes(bytes) if *number == field => {
                std::str::from_utf8(bytes).ok().map(str::to_string)
            }
            _ => None,
        })
        .collect()
}

pub(super) fn wait_hold(inner: &Inner, when: &HoldWhen) -> Option<super::ActiveHold> {
    inner.take_hold(when)
}

pub(super) fn map_path(root: &Path, desktop: &str) -> Option<std::path::PathBuf> {
    if desktop == "/workspace" {
        return Some(root.to_path_buf());
    }
    let rest = desktop.strip_prefix("/workspace/")?;
    if rest.is_empty() || rest.split('/').any(|part| part == ".." || part == ".") {
        return None;
    }
    Some(root.join(rest))
}

pub(super) fn answer_bytes(answer: &Value) -> Vec<u8> {
    serde_json::to_vec(answer).unwrap_or_default()
}
