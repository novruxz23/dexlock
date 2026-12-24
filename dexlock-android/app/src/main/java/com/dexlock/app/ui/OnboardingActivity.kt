package com.dexlock.app.ui

import android.Manifest
import android.annotation.SuppressLint
import android.content.Intent
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.os.PowerManager
import android.provider.Settings
import android.widget.Button
import android.widget.LinearLayout
import android.widget.TextView
import androidx.appcompat.app.AppCompatActivity
import androidx.core.app.ActivityCompat
import androidx.core.content.ContextCompat
import com.dexlock.app.crypto.KeystoreManager
import com.dexlock.app.service.UnlockListenerService

/**
 * One-time guided onboarding activity that requests all required permissions cleanly,
 * generates the Android Keystore signing key, and starts UnlockListenerService.
 */
class OnboardingActivity : AppCompatActivity() {

    @SuppressLint("BatteryLife")
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)

        val container = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(64, 96, 64, 64)
            setBackgroundColor(0xFF0B0E14.toInt())
        }

        val title = TextView(this).apply {
            text = "DeXLock Setup"
            textSize = 24f
            setTextColor(0xFFF8FAFC.toInt())
        }
        val info = TextView(this).apply {
            text = "Grant overlay, battery optimization, and notification permissions once so DeXLock can unlock your PC silently in the background."
            textSize = 14f
            setTextColor(0xFF94A3B8.toInt())
            setPadding(0, 24, 0, 48)
        }
        val btnPermissions = Button(this).apply {
            text = "1. Grant Permissions & Start Service"
            setOnClickListener {
                if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
                    ActivityCompat.requestPermissions(
                        this@OnboardingActivity,
                        arrayOf(Manifest.permission.POST_NOTIFICATIONS),
                        101
                    )
                }
                if (!Settings.canDrawOverlays(this@OnboardingActivity)) {
                    startActivity(
                        Intent(
                            Settings.ACTION_MANAGE_OVERLAY_PERMISSION,
                            Uri.parse("package:$packageName")
                        )
                    )
                }
                val pm = getSystemService(PowerManager::class.java)
                if (!pm.isIgnoringBatteryOptimizations(packageName)) {
                    startActivity(
                        Intent(
                            Settings.ACTION_REQUEST_IGNORE_BATTERY_OPTIMIZATIONS,
                            Uri.parse("package:$packageName")
                        )
                    )
                }
                try {
                    KeystoreManager.ensureKeyExists()
                } catch (_: Exception) {
                }
                ContextCompat.startForegroundService(
                    this@OnboardingActivity,
                    Intent(this@OnboardingActivity, UnlockListenerService::class.java)
                )
            }
        }

        container.addView(title)
        container.addView(info)
        container.addView(btnPermissions)
        setContentView(container)
    }
}
