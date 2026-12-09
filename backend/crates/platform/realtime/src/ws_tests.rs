// SPDX-License-Identifier: LicenseRef-Proprietary
use std::sync::Arc;
use std::time::Duration;

use axum::Router;
use axum::extract::ws::WebSocketUpgrade;
use axum::routing::any;
use console_kernel_core::{BranchScope, OrgId, UserId};
use console_platform_authz::Principal;
use tokio::io::{AsyncReadExt, AsyncWriteExt, DuplexStream};
use tokio::sync::mpsc;
use tokio::time::{Instant, timeout};

use super::*;
use crate::{MAX_WS_INBOUND_FRAMES_PER_WINDOW, PgRealtimeHub, RealtimeHubConfig};

struct DuplexListener(mpsc::Receiver<DuplexStream>);

impl axum::serve::Listener for DuplexListener {
    type Io = DuplexStream;
    type Addr = ();

    async fn accept(&mut self) -> (Self::Io, Self::Addr) {
        match self.0.recv().await {
            Some(stream) => (stream, ()),
            None => std::future::pending().await,
        }
    }

    fn local_addr(&self) -> std::io::Result<Self::Addr> {
        Ok(())
    }
}

fn test_reader() -> ChangeReader {
    Principal::new(
        UserId::new(),
        OrgId::one(),
        std::collections::BTreeSet::new(),
        BranchScope::All,
    )
    .into()
}

fn spawn_ws_server(
    hub: Arc<PgRealtimeHub>,
) -> (mpsc::Sender<DuplexStream>, tokio::task::JoinHandle<()>) {
    let state = RealtimeRestState::new(hub, None)
        .with_intervals(Duration::from_secs(60), Duration::from_secs(60));
    let app = Router::new().route(
        "/ws",
        any(move |ws: WebSocketUpgrade| {
            let state = state.clone();
            async move {
                let reader = test_reader();
                let lease = state.hub.acquire_ws(&reader).expect("ws lease");
                let deadline = Instant::now() + Duration::from_secs(60);
                configure_upgrade(ws).on_upgrade(move |socket| async move {
                    websocket_session(
                        state,
                        reader,
                        String::new(),
                        deadline,
                        (false, StreamFrom::default(), lease),
                        socket,
                    )
                    .await;
                })
            }
        }),
    );
    let (tx, rx) = mpsc::channel(8);
    let server = tokio::spawn(async move {
        let _ = axum::serve(DuplexListener(rx), app).await;
    });
    (tx, server)
}

async fn connect_ws(tx: &mpsc::Sender<DuplexStream>) -> DuplexStream {
    let (mut client, server) = tokio::io::duplex(64 * 1024);
    tx.send(server).await.unwrap();
    client
        .write_all(
            b"GET /ws HTTP/1.1\r\nHost: localhost\r\nConnection: Upgrade\r\n\
              Upgrade: websocket\r\nSec-WebSocket-Version: 13\r\n\
              Sec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\n\
              Sec-WebSocket-Protocol: bearer\r\n\r\n",
        )
        .await
        .unwrap();
    let mut header = Vec::new();
    while !header.ends_with(b"\r\n\r\n") {
        header.push(client.read_u8().await.unwrap());
    }
    let header_text = String::from_utf8(header).unwrap();
    assert!(header_text.starts_with("HTTP/1.1 101"), "{header_text}");
    client
}

async fn write_client_frame(stream: &mut DuplexStream, fin: bool, opcode: u8, payload: &[u8]) {
    let mask = [0x12u8, 0x34, 0x56, 0x78];
    let first = if fin { 0x80 | opcode } else { opcode };
    let mut buf = Vec::with_capacity(payload.len() + 14);
    buf.push(first);
    let len = payload.len();
    if len <= 125 {
        buf.push(0x80 | u8::try_from(len).unwrap());
    } else if len <= usize::from(u16::MAX) {
        buf.push(0x80 | 126);
        buf.extend_from_slice(&u16::try_from(len).unwrap().to_be_bytes());
    } else {
        buf.push(0x80 | 127);
        buf.extend_from_slice(&u64::try_from(len).unwrap().to_be_bytes());
    }
    buf.extend_from_slice(&mask);
    for (idx, byte) in payload.iter().enumerate() {
        buf.push(byte ^ mask[idx % 4]);
    }
    stream.write_all(&buf).await.unwrap();
}

async fn read_server_frame(stream: &mut DuplexStream) -> Option<(u8, Vec<u8>)> {
    let first = stream.read_u8().await.ok()?;
    let second = stream.read_u8().await.ok()?;
    let size = match second & 0x7f {
        126 => u64::from(stream.read_u16().await.ok()?),
        127 => stream.read_u64().await.ok()?,
        n => u64::from(n),
    };
    let mut payload = vec![0u8; usize::try_from(size).unwrap()];
    stream.read_exact(&mut payload).await.ok()?;
    Some((first & 0x0f, payload))
}

async fn wait_for_zero_connections(hub: &PgRealtimeHub) {
    timeout(Duration::from_secs(2), async {
        while hub.connection_count().await != 0 {
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("connection should clean up");
}

#[test]
fn exported_ws_size_cap_constants_match_policy() {
    assert_eq!(MAX_WS_FRAME_BYTES, 4096);
    assert_eq!(MAX_WS_MESSAGE_BYTES, 4096);
    assert_eq!(MAX_WS_WRITE_BUFFER_BYTES, 64 * 1024);
    assert_eq!(crate::MAX_WS_FRAME_BYTES, 4096);
    assert_eq!(crate::MAX_WS_MESSAGE_BYTES, 4096);
    assert_eq!(crate::MAX_WS_WRITE_BUFFER_BYTES, 64 * 1024);
}

#[tokio::test]
async fn normal_ping_and_text_frames_are_allowed_and_close_cleanly() {
    let hub = Arc::new(PgRealtimeHub::for_tests(RealtimeHubConfig::default()));
    let (tx, server) = spawn_ws_server(Arc::clone(&hub));
    let mut stream = connect_ws(&tx).await;

    write_client_frame(&mut stream, true, 0x9, b"hi").await;
    let (opcode, payload) = timeout(Duration::from_secs(2), read_server_frame(&mut stream))
        .await
        .expect("pong timeout")
        .expect("server pong frame");
    assert_eq!(opcode, 0xA, "server replies to ping with pong");
    assert_eq!(payload, b"hi");

    for _ in 0..5 {
        write_client_frame(&mut stream, true, 0x1, b"ok").await;
    }
    write_client_frame(&mut stream, true, 0x9, b"still-open").await;
    let (opcode, payload) = timeout(Duration::from_secs(2), read_server_frame(&mut stream))
        .await
        .expect("second pong timeout")
        .expect("second server pong frame");
    assert_eq!(opcode, 0xA);
    assert_eq!(payload, b"still-open");

    write_client_frame(&mut stream, true, 0x8, &1000u16.to_be_bytes()).await;
    wait_for_zero_connections(&hub).await;
    server.abort();
}

#[tokio::test]
async fn abusive_inbound_frame_flood_triggers_policy_violation_close_1008() {
    let hub = Arc::new(PgRealtimeHub::for_tests(RealtimeHubConfig::default()));
    let (tx, server) = spawn_ws_server(Arc::clone(&hub));
    let mut stream = connect_ws(&tx).await;

    for _ in 0..=MAX_WS_INBOUND_FRAMES_PER_WINDOW {
        write_client_frame(&mut stream, true, 0x1, b"spam").await;
    }

    let (opcode, payload) = timeout(Duration::from_secs(1), read_server_frame(&mut stream))
        .await
        .expect("close frame on flood")
        .expect("expected close frame");
    assert_eq!(opcode, 0x8, "server must close on inbound frame flood");
    assert!(payload.len() >= 2, "close frame must carry status code");
    let code = u16::from_be_bytes([payload[0], payload[1]]);
    assert_eq!(code, 1008, "close code must be 1008 policy violation");

    wait_for_zero_connections(&hub).await;
    server.abort();
}

#[tokio::test]
async fn oversized_frame_and_fragmented_message_are_rejected() {
    let hub = Arc::new(PgRealtimeHub::for_tests(RealtimeHubConfig::default()));
    let (tx, server) = spawn_ws_server(Arc::clone(&hub));

    // Single frame exceeding MAX_WS_FRAME_BYTES (4096).
    let mut single = connect_ws(&tx).await;
    write_client_frame(&mut single, true, 0x1, &vec![b'a'; MAX_WS_FRAME_BYTES + 1]).await;
    let frame = timeout(Duration::from_secs(1), read_server_frame(&mut single))
        .await
        .expect("oversized single frame should close promptly");
    if let Some((opcode, payload)) = frame {
        assert_eq!(opcode, 0x8, "expected close frame for oversized frame");
        let code = u16::from_be_bytes([payload[0], payload[1]]);
        assert_eq!(code, 1009, "message too big");
    }
    drop(single);
    wait_for_zero_connections(&hub).await;

    // Two valid-sized fragments whose combined message exceeds MAX_WS_MESSAGE_BYTES (4096).
    let mut fragmented = connect_ws(&tx).await;
    write_client_frame(&mut fragmented, false, 0x1, &vec![b'b'; 2500]).await;
    write_client_frame(&mut fragmented, true, 0x0, &vec![b'c'; 2500]).await;
    let frame = timeout(Duration::from_secs(1), read_server_frame(&mut fragmented))
        .await
        .expect("oversized fragmented message should close promptly");
    if let Some((opcode, payload)) = frame {
        assert_eq!(opcode, 0x8, "expected close frame for oversized message");
        let code = u16::from_be_bytes([payload[0], payload[1]]);
        assert_eq!(code, 1009, "message too big");
    }
    drop(fragmented);
    wait_for_zero_connections(&hub).await;
    server.abort();
}
