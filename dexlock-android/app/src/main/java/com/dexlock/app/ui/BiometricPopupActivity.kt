package com.dexlock.app.ui

import android.os.Build
import android.os.Bundle
import android.util.Base64
import android.view.View
import android.widget.ImageView
import android.widget.TextView
import androidx.appcompat.app.AppCompatActivity
import androidx.biometric.BiometricManager
import androidx.biometric.BiometricPrompt
import androidx.core.content.ContextCompat
import com.dexlock.app.R
import com.dexlock.app.crypto.KeystoreManager
import com.dexlock.app.protocol.ProtocolBuilder
import com.dexlock.app.service.UnlockListenerService

/**
 * Transparent overlay activity resembling a native Bluetooth device pairing card.
 * Slides up a Material 3 bottom sheet, displays the PC hostname (e.g. DESKTOP-B4BUCAJ),
 * triggers Class 3 Strong BiometricPrompt (Face/Fingerprint), signs the SHA-256
 * challenge digest inside Android Keystore, and smoothly dismisses itself.
 */
class BiometricPopupActivity : AppCompatActivity() {

    companion object {
        const val EXTRA_PC_ID = "extra_pc_id"
        const val EXTRA_NONCE = "extra_nonce"
        const val EXTRA_TIMESTAMP = "extra_timestamp"
    }

    private lateinit var pcId: String
    private lateinit var nonceB64: String
    private var timestampMs: Long = 0L

    private lateinit var sheetCard: View
    private lateinit var statusLabel: TextView
    private lateinit var iconView: ImageView

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        setContentView(R.layout.bottom_sheet_unlock)

        pcId = intent.getStringExtra(EXTRA_PC_ID) ?: "DESKTOP-B4BUCAJ"
        nonceB64 = intent.getStringExtra(EXTRA_NONCE) ?: return finish()
        timestampMs = intent.getLongExtra(EXTRA_TIMESTAMP, 0L)

        sheetCard = findViewById(R.id.sheetCard)
        statusLabel = findViewById(R.id.txtStatus)
        iconView = findViewById(R.id.imgLockIcon)
        findViewById<TextView>(R.id.txtPcName).text = pcId

        findViewById<View>(R.id.btnCancel).setOnClickListener { dismissSmoothly() }
        findViewById<View>(R.id.btnAuthenticate).setOnClickListener { launchBiometricPrompt() }

        // Smooth Bluetooth-pairing-style slide-up entrance
        sheetCard.translationY = 400f
        sheetCard.alpha = 0f
        sheetCard.animate()
            .translationY(0f)
            .alpha(1f)
            .setDuration(260)
            .withEndAction { launchBiometricPrompt() }
            .start()
    }

    private fun launchBiometricPrompt() {
        val executor = ContextCompat.getMainExecutor(this)
        val cryptoObject = try {
            BiometricPrompt.CryptoObject(KeystoreManager.initSignatureForBiometricPrompt())
        } catch (_: Exception) {
            statusLabel.text = getString(R.string.status_keystore_error)
            return
        }

        val promptInfo = BiometricPrompt.PromptInfo.Builder()
            .setTitle(pcId)
            .setSubtitle(getString(R.string.popup_subtitle))
            .setAllowedAuthenticators(BiometricManager.Authenticators.BIOMETRIC_STRONG)
            .setNegativeButtonText(getString(R.string.action_cancel))
            .build()

        val prompt = BiometricPrompt(
            this,
            executor,
            object : BiometricPrompt.AuthenticationCallback() {
                override fun onAuthenticationSucceeded(result: BiometricPrompt.AuthenticationResult) {
                    val signature = result.cryptoObject?.signature ?: return dismissSmoothly()
                    val digest = KeystoreManager.computeChallengeDigest(nonceB64, timestampMs, pcId)
                    signature.update(digest)
                    val sigB64 = Base64.encodeToString(signature.sign(), Base64.NO_WRAP)

                    val payload = ProtocolBuilder.buildChallengeResponse(
                        pcId = pcId,
                        nonceB64 = nonceB64,
                        timestampMs = timestampMs,
                        deviceId = "android-${Build.MODEL.replace(' ', '-').lowercase()}",
                        sigB64 = sigB64
                    )
                    UnlockListenerService.sendResponseFrame(payload)

                    statusLabel.text = getString(R.string.status_unlocked)
                    iconView.setImageResource(android.R.drawable.checkbox_on_background)
                    sheetCard.postDelayed({ dismissSmoothly() }, 450L)
                }

                override fun onAuthenticationError(errorCode: Int, errString: CharSequence) {
                    statusLabel.text = errString
                }
            }
        )
        prompt.authenticate(promptInfo, cryptoObject)
    }

    private fun dismissSmoothly() {
        sheetCard.animate()
            .translationY(420f)
            .alpha(0f)
            .setDuration(200)
            .withEndAction {
                finish()
                overridePendingTransition(0, 0)
            }
            .start()
    }
}
