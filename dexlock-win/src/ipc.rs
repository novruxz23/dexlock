//! Named Pipe IPC bridge between `dexlock-win` daemon and:
//! 1. `DeXLockProvider.dll` running inside `LogonUI.exe` / `Winlogon`
//! 2. `LockScreenUI.exe` (minimalist breathing lock icon + fallback input)
//!
//! Uses newline-delimited JSON over `\\.\pipe\dexlock_ipc`.

use crate::crypto;
use crate::DaemonState;
use anyhow::Result;
use log::{info, warn};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum IpcEvent {
    #[serde(rename = "status")]
    Status { state: String, message: String },
    #[serde(rename = "unlock_approved")]
    UnlockApproved { source: String },
    #[serde(rename = "fallback_result")]
    FallbackResult { ok: bool, error_code: u16 },
}

#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "type")]
pub enum IpcRequest {
    #[serde(rename = "fallback_unlock")]
    FallbackUnlock { passphrase: String },
    #[serde(rename = "ping")]
    Ping,
}

#[cfg(windows)]
pub async fn run_ipc_server(state: Arc<DaemonState>) -> Result<()> {
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
    use tokio::net::windows::named_pipe::ServerOptions;

    let pipe_name = state.config.ipc_pipe_name.clone();
    info!("Starting Named Pipe IPC server at {pipe_name}");

    loop {
        let server = ServerOptions::new()
            .first_pipe_instance(false)
            .create(&pipe_name)?;

        server.connect().await?;
        let client_state = Arc::clone(&state);

        tokio::spawn(async move {
            let mut rx = client_state.event_tx.subscribe();
            let (read_half, mut write_half) = tokio::io::split(server);
            let mut reader = BufReader::new(read_half);
            let mut line = String::new();

            loop {
                tokio::select! {
                    Ok(evt) = rx.recv() => {
                        if let Ok(mut json) = serde_json::to_string(&evt) {
                            json.push('\n');
                            if write_half.write_all(json.as_bytes()).await.is_err() {
                                break;
                            }
                        }
                    }
                    read_res = reader.read_line(&mut line) => {
                        match read_res {
                            Ok(0) | Err(_) => break,
                            Ok(_) => {
                                if let Ok(req) = serde_json::from_str::<IpcRequest>(line.trim()) {
                                    match req {
                                        IpcRequest::FallbackUnlock { passphrase } => {
                                            let ok = crypto::verify_fallback_passphrase(
                                                &passphrase,
                                                &client_state.config.fallback_argon2id_hash,
                                            );
                                            let resp = IpcEvent::FallbackResult {
                                                ok,
                                                error_code: if ok { 0 } else { 4001 },
                                            };
                                            if let Ok(mut json) = serde_json::to_string(&resp) {
                                                json.push('\n');
                                                let _ = write_half.write_all(json.as_bytes()).await;
                                            }
                                            if ok {
                                                let _ = client_state.event_tx.send(
                                                    IpcEvent::UnlockApproved {
                                                        source: "fallback_argon2id".to_string(),
                                                    },
                                                );
                                            }
                                        }
                                        IpcRequest::Ping => {
                                            let pong = "{\"type\":\"status\",\"state\":\"waiting\",\"message\":\"ok\"}\n";
                                            let _ = write_half.write_all(pong.as_bytes()).await;
                                        }
                                    }
                                } else {
                                    warn!("Ignoring malformed IPC line");
                                }
                                line.clear();
                            }
                        }
                    }
                }
            }
        });
    }
}

#[cfg(not(windows))]
pub async fn run_ipc_server(_state: Arc<DaemonState>) -> Result<()> {
    info!("Named Pipe IPC is Windows-only; keeping idle placeholder loop active.");
    std::future::pending::<()>().await;
    Ok(())
}
