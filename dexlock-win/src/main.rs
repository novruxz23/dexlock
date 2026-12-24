//! DeXLock Windows Daemon (`dexlock-win`)
//!
//! Lightweight boot-time service optimized for legacy hardware
//! (Intel Core i5-4200M, 4 GB RAM, Intel HD Graphics 4600).
//! Uses a single-threaded Tokio runtime to stay well under 30 MB RAM and <1% CPU.

mod crypto;
mod ipc;
mod network;
mod service;

use anyhow::{Context, Result};
use log::{info, warn};
use serde::{Deserialize, Serialize};
use std::env;
use std::fs;
use std::path::Path;
use std::sync::Arc;
use tokio::sync::{broadcast, Mutex};

pub const DEFAULT_CONFIG_PATH: &str = r"C:\ProgramData\DeXLock\dexlock.toml";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppConfig {
    pub pc_id: String,
    pub tcp_port: u16,
    pub udp_discovery_port: u16,
    pub challenge_ttl_ms: u64,
    #[serde(default)]
    pub static_phone_ip: String,
    #[serde(default)]
    pub device_id: String,
    #[serde(default)]
    pub phone_pubkey_b64: String,
    pub fallback_argon2id_hash: String,
    #[serde(default = "default_pipe_name")]
    pub ipc_pipe_name: String,
}

fn default_pipe_name() -> String {
    r"\\.\pipe\dexlock_ipc".to_string()
}

impl AppConfig {
    pub fn load(path: &str) -> Result<Self> {
        let content = fs::read_to_string(path)
            .with_context(|| format!("Failed to read config file: {path}"))?;
        let cfg: Self = toml::from_str(&content)
            .with_context(|| format!("Failed to parse TOML config: {path}"))?;
        Ok(cfg)
    }

    pub fn save(&self, path: &str) -> Result<()> {
        if let Some(parent) = Path::new(path).parent() {
            fs::create_dir_all(parent)?;
        }
        let encoded = toml::to_string_pretty(self)?;
        fs::write(path, encoded)?;
        Ok(())
    }
}

/// Shared daemon state accessed by network listeners and the Named Pipe IPC server.
pub struct DaemonState {
    pub config: AppConfig,
    pub replay_cache: Mutex<crypto::ReplayCache>,
    pub active_challenge: Mutex<Option<crypto::PendingChallenge>>,
    /// Broadcasts UI state updates / unlock approvals to connected IPC clients
    /// (DeXLockProvider.dll in LogonUI.exe and LockScreenUI.exe).
    pub event_tx: broadcast::Sender<ipc::IpcEvent>,
}

fn main() -> Result<()> {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info")).init();

    let args: Vec<String> = env::args().collect();
    if args.iter().any(|a| a == "--gen-hash") {
        return run_gen_hash_cli();
    }

    if args.iter().any(|a| a == "--pair") {
        return run_pair_cli();
    }

    if args.iter().any(|a| a == "--service") {
        return service::run_as_windows_service();
    }

    // Console mode for development and debugging.
    info!("Starting dexlock-win in console mode (single-thread runtime)");
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    rt.block_on(run_daemon(DEFAULT_CONFIG_PATH))
}

/// Main async event loop shared by console mode and Windows Service mode.
pub async fn run_daemon(config_path: &str) -> Result<()> {
    let config = match AppConfig::load(config_path) {
        Ok(cfg) => cfg,
        Err(err) => {
            warn!("Config load failed ({err:#}); falling back to safe defaults until configured.");
            AppConfig {
                pc_id: hostname_or_default(),
                tcp_port: 49721,
                udp_discovery_port: 49722,
                challenge_ttl_ms: 15_000,
                static_phone_ip: String::new(),
                device_id: String::new(),
                phone_pubkey_b64: String::new(),
                fallback_argon2id_hash: String::new(),
                ipc_pipe_name: default_pipe_name(),
            }
        }
    };

    let (event_tx, _) = broadcast::channel(32);
    let state = Arc::new(DaemonState {
        config: config.clone(),
        replay_cache: Mutex::new(crypto::ReplayCache::new(60_000)),
        active_challenge: Mutex::new(None),
        event_tx,
    });

    info!(
        "DeXLock daemon ready for pc_id='{}' tcp={} udp={}",
        state.config.pc_id, state.config.tcp_port, state.config.udp_discovery_port
    );

    let net_state = Arc::clone(&state);
    let ipc_state = Arc::clone(&state);

    tokio::select! {
        res = network::run_network_loop(net_state) => {
            res.context("Network loop terminated unexpectedly")
        }
        res = ipc::run_ipc_server(ipc_state) => {
            res.context("IPC server terminated unexpectedly")
        }
    }
}

fn hostname_or_default() -> String {
    env::var("COMPUTERNAME").unwrap_or_else(|_| "DESKTOP-B4BUCAJ".to_string())
}

fn run_gen_hash_cli() -> Result<()> {
    use std::io::{self, Write};
    print!("Enter emergency recovery passphrase: ");
    io::stdout().flush()?;
    let mut input = String::new();
    io::stdin().read_line(&mut input)?;
    let trimmed = input.trim();
    let phc = crypto::hash_fallback_passphrase(trimmed)?;
    println!("\nAdd this to C:\\ProgramData\\DeXLock\\dexlock.toml:\n");
    println!("fallback_argon2id_hash = \"{phc}\"\n");
    Ok(())
}

fn run_pair_cli() -> Result<()> {
    let pc_id = hostname_or_default();
    let offer = crypto::create_pair_offer(&pc_id, 49721)?;
    let json = serde_json::to_string_pretty(&offer)?;
    println!("=== DeXLock One-Time Pairing Offer ===");
    println!("Encode this JSON as a QR code or enter fields in the Android app:\n");
    println!("{json}");
    Ok(())
}
