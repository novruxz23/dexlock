package com.dexlock.app.crypto

import android.os.Build
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import android.util.Base64
import java.nio.ByteBuffer
import java.nio.charset.StandardCharsets
import java.security.KeyPairGenerator
import java.security.KeyStore
import java.security.MessageDigest
import java.security.Signature
import java.security.spec.ECGenParameterSpec

/**
 * Hardware-backed Android Keystore manager for DeXLock.
 *
 * Security notes:
 * - Requests StrongBox when available, falling back cleanly to TEE.
 * - Requires Class 3 biometric authentication (`setUserAuthenticationRequired(true)`)
 *   before every signing operation.
 * - On Android 13+ (API 33+) chips supporting hardware Ed25519, generates an Ed25519 key pair.
 *   Devices lacking hardware Ed25519 in Keystore can optionally pair using P-256 or a
 *   keystore-sealed software Ed25519 seed (documented in PROTOCOL.md).
 */
object KeystoreManager {
    private const val KEYSTORE_PROVIDER = "AndroidKeyStore"
    private const val KEY_ALIAS = "dexlock_ed25519_signing_key"

    fun ensureKeyExists() {
        val ks = KeyStore.getInstance(KEYSTORE_PROVIDER).apply { load(null) }
        if (ks.containsAlias(KEY_ALIAS)) return

        val kpg = KeyPairGenerator.getInstance(KeyProperties.KEY_ALGORITHM_EC, KEYSTORE_PROVIDER)
        val curve = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) "ed25519" else "secp256r1"
        val builder = KeyGenParameterSpec.Builder(
            KEY_ALIAS,
            KeyProperties.PURPOSE_SIGN or KeyProperties.PURPOSE_VERIFY
        )
            .setAlgorithmParameterSpec(ECGenParameterSpec(curve))
            .setDigests(KeyProperties.DIGEST_SHA256, KeyProperties.DIGEST_NONE)
            .setUserAuthenticationRequired(true)
            .setInvalidatedByBiometricEnrollment(true)

        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            builder.setUserAuthenticationParameters(0, KeyProperties.AUTH_BIOMETRIC_STRONG)
        }
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.P) {
            try {
                builder.setIsStrongBoxBacked(true)
                kpg.initialize(builder.build())
                kpg.generateKeyPair()
                return
            } catch (_: Exception) {
                // StrongBox unavailable on this chip/curve; fall back to TEE.
                builder.setIsStrongBoxBacked(false)
            }
        }
        kpg.initialize(builder.build())
        kpg.generateKeyPair()
    }

    /** Creates an unlocked Signature instance to wrap inside BiometricPrompt.CryptoObject. */
    fun initSignatureForBiometricPrompt(): Signature {
        ensureKeyExists()
        val ks = KeyStore.getInstance(KEYSTORE_PROVIDER).apply { load(null) }
        val privateKey = ks.getKey(KEY_ALIAS, null) as java.security.PrivateKey
        val algo = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU &&
            privateKey.algorithm.equals("Ed25519", ignoreCase = true)
        ) "Ed25519" else "SHA256withECDSA"

        return Signature.getInstance(algo).apply { initSign(privateKey) }
    }

    /** Computes SHA256(nonce_32b || timestamp_ms_be_u64 || pc_id_utf8) matching dexlock-win. */
    fun computeChallengeDigest(nonceB64: String, timestampMs: Long, pcId: String): ByteArray {
        val nonce = Base64.decode(nonceB64, Base64.DEFAULT)
        val tsBytes = ByteBuffer.allocate(8).putLong(timestampMs).array()
        val pcBytes = pcId.toByteArray(StandardCharsets.UTF_8)
        return MessageDigest.getInstance("SHA-256").run {
            update(nonce)
            update(tsBytes)
            update(pcBytes)
            digest()
        }
    }

    fun getPublicKeyBase64(): String {
        ensureKeyExists()
        val ks = KeyStore.getInstance(KEYSTORE_PROVIDER).apply { load(null) }
        val pub = ks.getCertificate(KEY_ALIAS).publicKey.encoded
        return Base64.encodeToString(pub, Base64.NO_WRAP)
    }
}
