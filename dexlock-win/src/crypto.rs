//! Cryptographic primitives for DeXLock:
//! - CSPRNG 32-byte nonce generation + UTC timestamp challenge creation
//! - Replay cache with TTL pruning
//! - Ed25519 signature verification over SHA256(nonce || timestamp_ms_be || pc_id)
//! - Salted Argon2id verification for the emergency recovery passphrase
//! - Windows DPAPI (Local Machine scope) credential sealing/unsealing

use anyhow::{bail, Context, Result};
use argon2::{
    password_hash::{PasswordHash, PasswordHasher, PasswordVerifier, SaltString},
    Argon2,
};
use base64::{engine::general_purpose::STANDARD as B64, Engine as _};
use ed25519_dalek::{Signature, SigningKey, Verifier, VerifyingKey};
use rand::rngs::OsRng;
use rand::RngCore;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::time::{SystemTime, UNIX_EPOCH};

pub const CHALLENGE_BYTES: usize = 32;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PairOffer {
    pub v: u8,
    #[serde(rename = "type")]
    pub msg_type: String,
    pub pc_id: String,
    pub pc_pubkey_b64: String,
    pub tcp_port: u16,
    pub pair_token_b64: String,
    pub expires_at_ms: u64,
}

#[derive(Debug, Clone)]
pub struct PendingChallenge {
    pub nonce: [u8; CHALLENGE_BYTES],
    pub nonce_b64: String,
    pub timestamp_ms: u64,
    pub expires_at_ms: u64,
    pub pc_id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChallengePacket {
    pub v: u8,
    #[serde(rename = "type")]
    pub msg_type: String,
    pub pc_id: String,
    pub nonce_b64: String,
    pub timestamp_ms: u64,
    pub expires_in_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChallengeResponsePacket {
    pub v: u8,
    #[serde(rename = "type")]
    pub msg_type: String,
    pub pc_id: String,
    pub nonce_b64: String,
    pub timestamp_ms: u64,
    pub device_id: String,
    pub sig_b64: String,
}

pub fn now_unix_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

/// Generate a fresh pairing offer containing a new Ed25519 PC identity key and one-time token.
pub fn create_pair_offer(pc_id: &str, tcp_port: u16) -> Result<PairOffer> {
    let signing_key = SigningKey::generate(&mut OsRng);
    let pub_bytes = signing_key.verifying_key().to_bytes();
    let mut token = [0u8; 16];
    OsRng.fill_bytes(&mut token);

    Ok(PairOffer {
        v: 1,
        msg_type: "pair_offer".to_string(),
        pc_id: pc_id.to_string(),
        pc_pubkey_b64: B64.encode(pub_bytes),
        tcp_port,
        pair_token_b64: B64.encode(token),
        expires_at_ms: now_unix_ms() + 120_000,
    })
}

/// Create a cryptographically random 32-byte unlock challenge.
pub fn generate_challenge(pc_id: &str, ttl_ms: u64) -> (PendingChallenge, ChallengePacket) {
    let mut nonce = [0u8; CHALLENGE_BYTES];
    OsRng.fill_bytes(&mut nonce);
    let nonce_b64 = B64.encode(nonce);
    let ts = now_unix_ms();

    let pending = PendingChallenge {
        nonce,
        nonce_b64: nonce_b64.clone(),
        timestamp_ms: ts,
        expires_at_ms: ts + ttl_ms,
        pc_id: pc_id.to_string(),
    };
    let packet = ChallengePacket {
        v: 1,
        msg_type: "challenge".to_string(),
        pc_id: pc_id.to_string(),
        nonce_b64,
        timestamp_ms: ts,
        expires_in_ms: ttl_ms,
    };
    (pending, packet)
}

/// Compute `SHA256(nonce (32B) || timestamp_ms (8B BE) || pc_id (UTF-8))`.
pub fn compute_challenge_digest(nonce: &[u8], timestamp_ms: u64, pc_id: &str) -> [u8; 32] {
    let mut hasher = Sha256::new();
    hasher.update(nonce);
    hasher.update(timestamp_ms.to_be_bytes());
    hasher.update(pc_id.as_bytes());
    hasher.finalize().into()
}

/// Tracks consumed nonces to guarantee single-use unlock responses.
pub struct ReplayCache {
    ttl_ms: u64,
    seen: HashMap<String, u64>,
}

impl ReplayCache {
    pub fn new(ttl_ms: u64) -> Self {
        Self {
            ttl_ms,
            seen: HashMap::new(),
        }
    }

    /// Returns `true` if the nonce is fresh and records it; `false` if already seen.
    pub fn check_and_insert(&mut self, nonce_b64: &str, now_ms: u64) -> bool {
        self.prune(now_ms);
        if self.seen.contains_key(nonce_b64) {
            return false;
        }
        self.seen.insert(nonce_b64.to_string(), now_ms + self.ttl_ms);
        true
    }

    fn prune(&mut self, now_ms: u64) {
        self.seen.retain(|_, exp| *exp > now_ms);
    }
}

/// Verify an incoming `challenge_response` against the active challenge, replay cache,
/// and stored Android Ed25519 public key.
pub fn verify_challenge_response(
    resp: &ChallengeResponsePacket,
    pending: &PendingChallenge,
    stored_phone_pubkey_b64: &str,
    replay_cache: &mut ReplayCache,
) -> Result<()> {
    let now = now_unix_ms();

    if resp.v != 1 {
        bail!("ERR_BAD_VERSION: unsupported protocol version {}", resp.v);
    }
    if resp.pc_id != pending.pc_id {
        bail!("ERR_PC_ID_MISMATCH: expected {}, got {}", pending.pc_id, resp.pc_id);
    }
    if resp.nonce_b64 != pending.nonce_b64 {
        bail!("ERR_INVALID_SIGNATURE: nonce mismatch");
    }
    if now > pending.expires_at_ms || now.abs_diff(pending.timestamp_ms) > 15_000 {
        bail!("ERR_CHALLENGE_EXPIRED: challenge timestamp outside 15s window");
    }

    let pub_bytes = B64
        .decode(stored_phone_pubkey_b64.trim())
        .context("Invalid stored phone_pubkey_b64")?;
    let pub_arr: [u8; 32] = pub_bytes
        .try_into()
        .map_err(|_| anyhow::anyhow!("Ed25519 public key must be 32 bytes"))?;
    let verifying_key = VerifyingKey::from_bytes(&pub_arr)
        .context("ERR_UNKNOWN_DEVICE: malformed Ed25519 public key")?;

    let sig_bytes = B64
        .decode(resp.sig_b64.trim())
        .context("ERR_INVALID_SIGNATURE: invalid base64 signature")?;
    let sig_arr: [u8; 64] = sig_bytes
        .try_into()
        .map_err(|_| anyhow::anyhow!("ERR_INVALID_SIGNATURE: signature must be 64 bytes"))?;
    let signature = Signature::from_bytes(&sig_arr);

    let digest = compute_challenge_digest(&pending.nonce, pending.timestamp_ms, &pending.pc_id);
    verifying_key
        .verify(&digest, &signature)
        .context("ERR_INVALID_SIGNATURE: Ed25519 verification failed")?;

    if !replay_cache.check_and_insert(&resp.nonce_b64, now) {
        bail!("ERR_NONCE_REPLAY: nonce was already consumed");
    }

    Ok(())
}

/// Generate a salted Argon2id PHC hash string (e.g. for emergency recovery passphrase).
pub fn hash_fallback_passphrase(passphrase: &str) -> Result<String> {
    if passphrase.len() < 8 {
        bail!("Emergency passphrase must be at least 8 characters long.");
    }
    let salt = SaltString::generate(&mut OsRng);
    let argon2 = Argon2::default();
    let hash = argon2
        .hash_password(passphrase.as_bytes(), &salt)
        .map_err(|e| anyhow::anyhow!("Argon2id hashing failed: {e}"))?
        .to_string();
    Ok(hash)
}

/// Constant-time verification of the user-entered fallback passphrase against the stored
/// salted Argon2id PHC hash. The plaintext passphrase is never hardcoded anywhere.
pub fn verify_fallback_passphrase(passphrase: &str, stored_phc_hash: &str) -> bool {
    if stored_phc_hash.is_empty() || stored_phc_hash.contains("REPLACE_WITH_REAL") {
        return false;
    }
    let Ok(parsed) = PasswordHash::new(stored_phc_hash.trim()) else {
        return false;
    };
    Argon2::default()
        .verify_password(passphrase.as_bytes(), &parsed)
        .is_ok()
}

/// Protect a secret byte blob with Windows DPAPI (Local Machine scope).
#[cfg(windows)]
pub fn dpapi_protect_machine(plaintext: &[u8]) -> Result<Vec<u8>> {
    use windows_sys::Win32::Foundation::LocalFree;
    use windows_sys::Win32::Security::Cryptography::{
        CryptProtectData, CRYPTPROTECT_LOCAL_MACHINE, CRYPT_INTEGER_BLOB,
    };

    let mut in_blob = CRYPT_INTEGER_BLOB {
        cbData: plaintext.len() as u32,
        pbData: plaintext.as_ptr() as *mut u8,
    };
    let mut out_blob = CRYPT_INTEGER_BLOB {
        cbData: 0,
        pbData: std::ptr::null_mut(),
    };

    let ok = unsafe {
        CryptProtectData(
            &mut in_blob,
            std::ptr::null(),
            std::ptr::null(),
            std::ptr::null(),
            std::ptr::null(),
            CRYPTPROTECT_LOCAL_MACHINE,
            &mut out_blob,
        )
    };
    if ok == 0 {
        bail!("ERR_DPAPI_UNAVAILABLE: CryptProtectData failed");
    }
    let result = unsafe { std::slice::from_raw_parts(out_blob.pbData, out_blob.cbData as usize).to_vec() };
    unsafe { LocalFree(out_blob.pbData as _) };
    Ok(result)
}

#[cfg(not(windows))]
pub fn dpapi_protect_machine(_plaintext: &[u8]) -> Result<Vec<u8>> {
    bail!("DPAPI is only available on Windows hosts")
}
