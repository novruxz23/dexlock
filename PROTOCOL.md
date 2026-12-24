# DeXLock Wire & Cryptographic Protocol Specification (v1.0)

DeXLock uses a zero-trust, replay-proof mutual authentication protocol over a local transport (LAN Wi-Fi, Mobile Hotspot, or USB Tethering subnet).

## 1. Transport & Discovery

| Parameter | Default Value | Notes |
| --- | --- | --- |
| Primary TCP Port | `49721` | Encrypted channel (TLS 1.3 or Noise `IK` PSK-free mutual auth) |
| UDP Discovery Port | `49722` | Local broadcast + USB tethering subnet probe (`192.168.42.0/24`, `192.168.43.0/24`) |
| mDNS Service Type | `_dexlock._tcp.local.` | Zero-config peer discovery |
| Frame Encoding | 4-byte Big-Endian `uint32` length prefix + UTF-8 JSON | Max frame size: `65,536` bytes |
| Challenge TTL | `15` seconds | Checked against UTC Unix epoch milliseconds on PC |
| PC Identifier | Hostname (e.g. `DESKTOP-B4BUCAJ`) | Bound inside every signature payload |

## 2. Out-of-Band Pairing Flow

1. User runs `dexlock-win --pair` on the PC.
2. PC generates an Ed25519 key pair (stored protected via Windows DPAPI, Local Machine scope) and a one-time 6-digit pairing PIN + QR payload:

```json
{
  "v": 1,
  "type": "pair_offer",
  "pc_id": "DESKTOP-B4BUCAJ",
  "pc_pubkey_b64": "<32-byte raw Ed25519 public key>",
  "lan_hints": ["192.168.1.42", "192.168.42.129"],
  "tcp_port": 49721,
  "pair_token_b64": "<16-byte CSPRNG one-time token>",
  "expires_at_ms": 1766590500000
}
```

3. Android scans the QR code (or enters IP + PIN), generates an Ed25519 key pair inside Android Keystore (`StrongBox` / `TEE`, `setUserAuthenticationRequired(true)`), and sends:

```json
{
  "v": 1,
  "type": "pair_accept",
  "device_id": "android-pixel-9",
  "device_name": "My Android Phone",
  "phone_pubkey_b64": "<32-byte raw Ed25519 public key>",
  "pair_token_b64": "<echoed one-time token>",
  "sig_b64": "<Ed25519 signature over SHA256(pair_token || pc_pubkey || device_id)>"
}
```

4. PC verifies `pair_token`, validates `sig_b64`, stores `phone_pubkey_b64` in its config store, and replies with `pair_ack`.

## 3. Unlock Handshake (Replay-Attack Proof)

```
PC (dexlock-win)                              Android (dexlock-android)
     |                                                   |
     |--- 1. UDP beacon / TCP connect (port 49721) ----->|
     |--- 2. challenge {nonce, timestamp_ms, pc_id} ---->|
     |                                                   |  Wake overlay / FullScreenIntent
     |                                                   |  Show Bluetooth-style Bottom Sheet
     |                                                   |  User passes BiometricPrompt (Class 3)
     |                                                   |  Digest = SHA256(nonce || timestamp_ms_be || pc_id_utf8)
     |                                                   |  Sig    = Ed25519_Sign(Digest)
     |<-- 3. challenge_response {nonce, sig_b64} --------|
     |                                                   |
     |  Verify timestamp freshness (<= 15s)              |
     |  Verify nonce not seen in replay cache            |
     |  Verify Ed25519 sig against stored phone_pubkey   |
     |  Mark nonce used (TTL 60s)                        |
     |  Supply DPAPI-decrypted creds via Named Pipe      |
     |--- 4. unlock_result {status: "OK"} -------------->|
```

### Signed Message Digest Construction
Exact byte concatenation before SHA-256:
```
message = nonce_bytes (32 bytes)
       || timestamp_ms_utf8_or_be_u64 (8 bytes, Big-Endian unsigned 64-bit integer)
       || pc_id_utf8 (variable length UTF-8 bytes)
digest  = SHA-256(message)
```

### Packet Schemas

#### `challenge` (PC -> Android)
```json
{
  "v": 1,
  "type": "challenge",
  "pc_id": "DESKTOP-B4BUCAJ",
  "nonce_b64": "<32-byte CSPRNG random bytes, Base64>",
  "timestamp_ms": 1766590495123,
  "expires_in_ms": 15000
}
```

#### `challenge_response` (Android -> PC)
```json
{
  "v": 1,
  "type": "challenge_response",
  "pc_id": "DESKTOP-B4BUCAJ",
  "nonce_b64": "<echoed 32-byte nonce>",
  "timestamp_ms": 1766590495123,
  "device_id": "android-pixel-9",
  "sig_b64": "<64-byte Ed25519 signature over SHA256(nonce || ts_be_u64 || pc_id)>"
}
```

#### `unlock_result` (PC -> Android)
```json
{
  "v": 1,
  "type": "unlock_result",
  "status": "OK",
  "error_code": 0,
  "message": "Session unlocked"
}
```

#### `fallback_unlock` (Lock Screen UI -> Daemon via Named Pipe)
```json
{
  "v": 1,
  "type": "fallback_unlock",
  "passphrase": "<user input>"
}
```

## 4. Standard Error Codes

| Code | Name | Meaning |
| --- | --- | --- |
| `0` | `ERR_OK` | Success |
| `1001` | `ERR_BAD_VERSION` | Unsupported protocol version |
| `1002` | `ERR_MALFORMED_FRAME` | Invalid JSON or frame exceeds max size |
| `2001` | `ERR_CHALLENGE_EXPIRED` | `|now_ms - timestamp_ms| > 15000` |
| `2002` | `ERR_NONCE_REPLAY` | Nonce already consumed in replay cache |
| `2003` | `ERR_PC_ID_MISMATCH` | Response `pc_id` does not match local host |
| `2004` | `ERR_INVALID_SIGNATURE` | Ed25519 signature verification failed |
| `2005` | `ERR_UNKNOWN_DEVICE` | Device is not paired |
| `3001` | `ERR_USER_CANCELLED` | User dismissed biometric prompt on Android |
| `3002` | `ERR_BIOMETRIC_FAILED` | Biometric auth failed or locked out |
| `4001` | `ERR_FALLBACK_INVALID` | Argon2id fallback passphrase mismatch |
| `5001` | `ERR_IPC_TIMEOUT` | Named Pipe IPC timed out |
| `5002` | `ERR_DPAPI_UNAVAILABLE` | Stored Windows credential could not be decrypted |

## 5. Emergency Recovery Fallback

- The emergency passphrase is **never** stored in plaintext inside binaries or configs.
- Only its salted **Argon2id** PHC hash string (e.g. `$argon2id$v=19$m=65536,t=3,p=1$...`) is stored in `C:\ProgramData\DeXLock\dexlock.toml`.
- On the Windows lock screen, clicking **"Telefonum yanımda değil"** slides open the password input field and verifies the entered passphrase locally against the Argon2id hash via the daemon IPC pipe.
