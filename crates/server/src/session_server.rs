//! Loopback (`127.0.0.1`) owner-authenticated JSON-line session transport
//! bridging detached clients to [`helldive_protocol::bus::ClientBusHandle`].
//!
//! Enforces mutual HMAC-SHA256 verification via [`OwnerSessionGate`] before
//! forwarding any [`ClientEvent`] onto the bus. Line reads are bounded to
//! [`MAX_SESSION_LINE_BYTES`] to prevent unbounded allocations.

use std::io;

use helldive_protocol::bus::ClientBusHandle;
use helldive_protocol::session::ClientEvent;
use serde::{Deserialize, Serialize};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpStream;

use crate::OwnerSessionGate;
use crate::sanitize::bind_loopback_with_fallback;

/// Maximum JSON-line length accepted on a session connection (1 MiB).
pub const MAX_SESSION_LINE_BYTES: usize = 1024 * 1024;

#[derive(Debug, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum HandshakeFrame {
    OwnerHello { nonce: String, app_proof: String },
}

#[derive(Debug, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum HandshakeReply {
    OwnerOk { brain_proof: String },
    Error { message: String },
}

async fn read_bounded_line<R: AsyncBufReadExt + Unpin>(
    reader: &mut R,
    max_bytes: usize,
) -> io::Result<Option<String>> {
    let mut buf = Vec::new();
    loop {
        let chunk = reader.fill_buf().await?;
        if chunk.is_empty() {
            if buf.is_empty() {
                return Ok(None);
            }
            break;
        }
        if let Some(pos) = chunk.iter().position(|&b| b == b'\n') {
            if buf.len().saturating_add(pos) > max_bytes {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "session frame exceeded maximum size",
                ));
            }
            buf.extend_from_slice(&chunk[..pos]);
            reader.consume(pos + 1);
            break;
        }
        let len = chunk.len();
        if buf.len().saturating_add(len) > max_bytes {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "session frame exceeded maximum size",
            ));
        }
        buf.extend_from_slice(chunk);
        reader.consume(len);
    }
    let line = String::from_utf8(buf)
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "invalid UTF-8 session line"))?;
    Ok(Some(line.trim_end_matches('\r').to_owned()))
}

/// Handles one loopback session connection: performs mutual HMAC handshake
/// first, then forwards authenticated [`ClientEvent`] frames to `bus`.
pub async fn handle_session_connection(
    stream: TcpStream,
    token: &[u8],
    bus: &mut ClientBusHandle,
) -> io::Result<()> {
    let (read_half, mut write_half) = stream.into_split();
    let mut reader = BufReader::new(read_half);
    let mut gate = OwnerSessionGate::new(token.to_vec());

    let Some(first_line) = read_bounded_line(&mut reader, MAX_SESSION_LINE_BYTES).await? else {
        return Ok(());
    };

    let Ok(HandshakeFrame::OwnerHello { nonce, app_proof }) =
        serde_json::from_str::<HandshakeFrame>(&first_line)
    else {
        let err = serde_json::to_string(&HandshakeReply::Error {
            message: "expected owner_hello handshake before commands".to_owned(),
        })
        .unwrap_or_default();
        write_half.write_all(err.as_bytes()).await?;
        write_half.write_all(b"\n").await?;
        return Ok(());
    };

    let brain_proof = match gate.verify_handshake(&nonce, &app_proof) {
        Ok(proof) => proof,
        Err(msg) => {
            let err =
                serde_json::to_string(&HandshakeReply::Error { message: msg }).unwrap_or_default();
            write_half.write_all(err.as_bytes()).await?;
            write_half.write_all(b"\n").await?;
            return Ok(());
        }
    };

    let ok_line =
        serde_json::to_string(&HandshakeReply::OwnerOk { brain_proof }).unwrap_or_default();
    write_half.write_all(ok_line.as_bytes()).await?;
    write_half.write_all(b"\n").await?;

    while let Some(line) = read_bounded_line(&mut reader, MAX_SESSION_LINE_BYTES).await? {
        if line.is_empty() {
            continue;
        }
        if let Err(msg) = gate.require_verified() {
            let err =
                serde_json::to_string(&HandshakeReply::Error { message: msg }).unwrap_or_default();
            write_half.write_all(err.as_bytes()).await?;
            write_half.write_all(b"\n").await?;
            return Ok(());
        }
        match serde_json::from_str::<ClientEvent>(&line) {
            Ok(ev) => {
                if bus.send_event(ev).await.is_err() {
                    break;
                }
                write_half.write_all(b"{\"type\":\"ack\"}\n").await?;
            }
            Err(err) => {
                let msg = serde_json::to_string(&HandshakeReply::Error {
                    message: format!("invalid client event: {err}"),
                })
                .unwrap_or_default();
                write_half.write_all(msg.as_bytes()).await?;
                write_half.write_all(b"\n").await?;
            }
        }
    }

    Ok(())
}

/// Binds strictly to `127.0.0.1` (starting at `preferred_port`) and serves
/// authenticated owner-session connections sequentially into `bus`.
pub async fn serve_owner_session_loopback(
    preferred_port: u16,
    token: &[u8],
    bus: &mut ClientBusHandle,
) -> io::Result<()> {
    let listener = bind_loopback_with_fallback(preferred_port, 10).await?;
    loop {
        let (stream, _addr) = listener.accept().await?;
        let _ = handle_session_connection(stream, token, bus).await;
    }
}

#[cfg(test)]
mod tests {
    use std::net::Ipv4Addr;

    use helldive_protocol::bus::{BusMessage, InProcessBus};
    use helldive_protocol::session::ClientEvent;
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
    use tokio::net::{TcpListener, TcpStream};

    use super::handle_session_connection;
    use crate::auth::{owner_app_proof, owner_brain_proof};

    #[tokio::test]
    async fn session_server_rejects_unauthenticated_and_forwards_verified_event() {
        let token = b"0123456789abcdef0123456789abcdef".to_vec();
        let (mut client_bus, mut brain_bus) = InProcessBus::pair(4);
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
        let addr = listener.local_addr().unwrap();

        let tok_srv = token.clone();
        let server = tokio::spawn(async move {
            let (sock, _) = listener.accept().await.unwrap();
            handle_session_connection(sock, &tok_srv, &mut client_bus)
                .await
                .unwrap();
        });

        // Unauthenticated raw event must be rejected.
        let mut c1 = TcpStream::connect(addr).await.unwrap();
        c1.write_all(b"{\"type\":\"task.finish\"}\n").await.unwrap();
        let mut line = String::new();
        BufReader::new(&mut c1).read_line(&mut line).await.unwrap();
        assert!(line.contains("expected owner_hello"));
        server.await.unwrap();

        // Verified mutual HMAC handshake forwards ClientEvent into InProcessBus.
        let (mut client_bus2, mut brain_bus2) = InProcessBus::pair(4);
        let listener2 = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
        let addr2 = listener2.local_addr().unwrap();
        let tok_srv2 = token.clone();
        let server2 = tokio::spawn(async move {
            let (sock, _) = listener2.accept().await.unwrap();
            handle_session_connection(sock, &tok_srv2, &mut client_bus2)
                .await
                .unwrap();
        });

        let mut c2 = TcpStream::connect(addr2).await.unwrap();
        let (r2, mut w2) = c2.split();
        let mut br2 = BufReader::new(r2);
        let proof = owner_app_proof(&token, "n42");
        let hello =
            format!("{{\"type\":\"owner_hello\",\"nonce\":\"n42\",\"app_proof\":\"{proof}\"}}\n");
        w2.write_all(hello.as_bytes()).await.unwrap();
        let mut reply = String::new();
        br2.read_line(&mut reply).await.unwrap();
        assert!(reply.contains(&owner_brain_proof(&token, "n42")));

        let ev_json =
            serde_json::to_string(&ClientEvent::SessionCreate(Default::default())).unwrap();
        w2.write_all(format!("{ev_json}\n").as_bytes())
            .await
            .unwrap();
        reply.clear();
        br2.read_line(&mut reply).await.unwrap();
        assert!(reply.contains("\"ack\""));
        w2.shutdown().await.unwrap();
        server2.await.unwrap();

        assert!(matches!(
            brain_bus2.recv().await,
            Some(BusMessage::Event(ClientEvent::SessionCreate(_)))
        ));
        assert!(brain_bus.recv().await.is_none());
    }
}
