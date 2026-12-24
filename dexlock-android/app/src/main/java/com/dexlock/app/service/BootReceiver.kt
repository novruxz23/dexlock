package com.dexlock.app.service

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import androidx.core.content.ContextCompat

/** Automatically restarts UnlockListenerService on boot or app update. */
class BootReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        when (intent.action) {
            Intent.ACTION_BOOT_COMPLETED,
            Intent.ACTION_MY_PACKAGE_REPLACED -> {
                val svcIntent = Intent(context, UnlockListenerService::class.java)
                ContextCompat.startForegroundService(context, svcIntent)
            }
        }
    }
}
