//! Network discovery and resilient length-prefixed socket transport.
//!
//! Supports:
//! - LAN Wi-Fi / Hotspot UDP broadcast discovery
//! - USB Tethering subnet probing (e.g. 192.168.42.x, 192.168.43.x)
//! - Static fallback IP
//! - Non-blocking timeouts so disconnects never freeze the Windows lock screen.

use crate::crypto::{self, ChallengeResponsePacket};
use crate::ipc::IpcEvent;
use crate::DaemonState;
use anyhow::{bail, Result};
use log::{debug, info, warn};
use serde::Serialize;
use std::net::{SocketAddr, UdpSocket as StdUdpSocket};
use std::sync::Arc;
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream, UdpSocket};
use tokio::time::timeout;

const MAX_FRAME_LEN: usize = 65_536;
const IO_TIMEOUT: Duration = Duration::from_secs(16);

#[derive(Debug, Serialize)]
struct UnlockResultPacket<'a> {
    v: u8,
    #[serde(rename = "type")]
    msg_type: &'a str,
    status: &'a str,
    error_code: u16,
    message: &'a str,
}

#[derive(Debug, Serialize)]
struct DiscoveryBeacon<'a> {
    v: u8,
    #[serde(rename = "type")]
    msg_type: &'a str,
    pc_id: &'a str,
    tcp_port: u16,
}

pub async fn run_network_loop(state: Arc<DaemonState>) -> Result<()> {
    let listener_state = Arc::clone(&state);
    let beacon_state = Arc::clone(&state);

    tokio::select! {
        r = run_tcp_listener(listener_state) => r,
        r = run_udp_beacon_responder(beacon_state) => r,
    }
}

/// Listen for incoming Android connections (reverse connect after UDP beacon or direct connect).
async fn run_tcp_listener(state: Arc<DaemonState>) -> Result<()> {
    let bind_addr = format!("0.0.0.0:{}", state.config.tcp_port);
    let listener = TcpListener::bind(&bind_addr).await?;
    info!("TCP challenge listener bound on {bind_addr}");

    loop {
        match listener.accept().await {
            Ok((stream, peer)) => {
                info!("Incoming Android peer connection from {peer}");
                let s = Arc::clone(&state);
                tokio::spawn(async move {
                    if let Err(err) = handle_peer_session(s, stream, peer).await {
                        warn!("Peer session {peer} ended: {err:#}");
                    }
                });
            }
            Err(err) => {
                warn!("TCP accept error (retrying): {err}");
                tokio::time::sleep(Duration::from_millis(250)).await;
            }
        }
    }
}

/// Broadcasts lightweight UDP discovery beacons on LAN + USB tethering subnets
/// so the paired phone locates this PC without manual IP entry.
async fn run_udp_beacon_responder(state: Arc<DaemonState>) -> Result<()> {
    let bind_addr = format!("0.0.0.0:{}", state.config.udp_discovery_port);
    let socket = UdpSocket::bind(&bind_addr).await?;
    socket.set_broadcast(true)?;
    info!("UDP discovery socket bound on {bind_addr}");

    let beacon = serde_json::to_vec(&DiscoveryBeacon {
        v: 1,
        msg_type: "pc_beacon",
        pc_id: &state.config.pc_id,
        tcp_port: state.config.tcp_port,
    })?;

    let mut buf = [0u8; 512];
    let mut tick = tokio::time::interval(Duration::from_secs(3));

    loop {
        tokio::select! {
            _ = tick.tick() => {
                let targets = [
                    format!("255.255.255.255:{}", state.config.udp_discovery_port),
                    // Common Android USB Tethering & Wi-Fi Hotspot broadcast subnets
                    format!("192.168.42.255:{}", state.config.udp_discovery_port),
                    format!("192.168.43.255:{}", state.config.udp_discovery_port),
                ];
                for target in targets {
                    let _ = socket.send_to(&beacon, &target).await;
                }
                if !state.config.static_phone_ip.is_empty() {
                    let static_target = format!("{}:{}", state.config.static_phone_ip, state.config.udp_discovery_port);
                    let _ = socket.send_to(&beacon, &static_target).await;
                }
            }
            recv = socket.recv_from(&mut buf) => {
                if let Ok((n, from)) = recv {
                    debug!("UDP discovery probe ({n}B) from {from}");
                    let _ = socket.send_to(&beacon, from).await;
                }
            }
        }
    }
}

/// Executes a full challenge-response handshake over a single TCP stream.
async fn handle_peer_session(state: Arc<DaemonState>, mut stream: TcpStream, peer: SocketAddr) -> Result<()> {
    let _ = stream.set_nodelay(true);

    // 1. Issue a fresh 32-byte nonce challenge
    let (pending, challenge_pkt) =
        crypto::generate_challenge(&state.config.pc_id, state.config.challenge_ttl_ms);
    {
        let mut active = state.active_challenge.lock().await;
        *active = Some(pending.clone());
    }
    let _ = state.event_tx.send(IpcEvent::Status {
        state: "verifying".to_string(),
        message: format!("Challenge sent to {peer}"),
    });

    let payload = serde_json::to_vec(&challenge_pkt)?;
    write_frame(&mut stream, &payload).await?;

    // 2. Read signed response with strict timeout (never stall LogonUI)
    let raw_resp = match timeout(IO_TIMEOUT, read_frame(&mut stream)).await {
        Ok(Ok(bytes)) => bytes,
        Ok(Err(err)) => return Err(err),
        Err(_) => bail!("Challenge response timed out after {}s", IO_TIMEOUT.as_secs()),
    };

    let resp: ChallengeResponsePacket = serde_json::from_slice(&raw_resp)?;

    // 3. Verify Ed25519 signature, timestamp freshness, and nonce uniqueness
    let verification = {
        let mut cache = state.replay_cache.lock().await;
        crypto::verify_challenge_response(
            &resp,
            &pending,
            &state.config.phone_pubkey_b64,
            &mut cache,
        )
    };

    match verification {
        Ok(()) => {
            info!("Biometric signature verified from device '{}'", resp.device_id);
            let ok_pkt = serde_json::to_vec(&UnlockResultPacket {
                v: 1,
                msg_type: "unlock_result",
                status: "OK",
                error_code: 0,
                message: "Session unlocked",
            })?;
            let _ = write_frame(&mut stream, &ok_pkt).await;

            // Notify Credential Provider DLL & Lock Screen UI to unlock immediately
            let _ = state.event_tx.send(IpcEvent::UnlockApproved {
                source: format!("biometric:{}", resp.device_id),
            });
            Ok(())
        }
        Err(err) => {
            warn!("Rejected challenge response from {peer}: {err:#}");
            let err_pkt = serde_json::to_vec(&UnlockResultPacket {
                v: 1,
                msg_type: "unlock_result",
                status: "ERR",
                error_code: 2004,
                message: "Signature verification failed",
            })?;
            let _ = write_frame(&mut stream, &err_pkt).await;
            let _ = state.event_tx.send(IpcEvent::Status {
                state: "waiting".to_string(),
                message: "Verification failed — retrying".to_string(),
            });
            Err(err)
        }
    }
}

async fn write_frame(stream: &mut TcpStream, data: &[u8]) -> Result<()> {
    if data.len() > MAX_FRAME_LEN {
        bail!("Frame too large: {}", data.len());
    }
    let len = (data.len() as u32).to_be_bytes();
    stream.write_all(&len).await?;
    stream.write_all(data).await?;
    stream.flush().await?;
    Ok(())
}

async fn read_frame(stream: &mut TcpStream) -> Result<Vec<u8>> {
    let mut len_buf = [0u8; 4];
    stream.read_exact(&mut len_buf).await?;
    let len = u32::from_be_bytes(len_buf) as usize;
    if len == 0 || len > MAX_FRAME_LEN {
        bail!("ERR_MALFORMED_FRAME: invalid length {len}");
    }
    let mut buf = vec![0u8; len];
    stream.read_exact(&mut buf).await?;
    Ok(buf)
}

#[allow(dead_code)]
fn _detect_local_ip() -> Option<String> {
    let sock = StdUdpSocket::bind("0.0.0.0:0").ok()?;
    sock.connect("192.168.1.1:80").ok()?;
    sock.local_addr().ok().map(|a| a.ip().to_string())
}
