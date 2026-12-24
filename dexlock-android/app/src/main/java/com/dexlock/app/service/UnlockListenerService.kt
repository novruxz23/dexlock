package com.dexlock.app.service

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Intent
import android.content.pm.ServiceInfo
import android.os.Build
import android.os.IBinder
import androidx.core.app.NotificationCompat
import com.dexlock.app.R
import com.dexlock.app.protocol.ChallengeMessage
import com.dexlock.app.ui.BiometricPopupActivity
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.delay
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import org.json.JSONObject
import java.io.DataInputStream
import java.io.DataOutputStream
import java.net.DatagramPacket
import java.net.DatagramSocket
import java.net.Socket

/**
 * Persistent low-battery Foreground Service that listens for DeXLock PC beacons
 * over LAN Wi-Fi, Hotspot, or USB Tethering. When a challenge arrives, it launches
 * [BiometricPopupActivity] silently via transparent overlay / FullScreenIntent
 * without forcing the user to open the main app.
 */
class UnlockListenerService : Service() {

    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.IO)

    companion object {
        private const val CHANNEL_ID = "dexlock_listener"
        private const val ALERT_CHANNEL_ID = "dexlock_unlock_popup"
        private const val NOTIF_ID = 49721
        private const val UDP_PORT = 49722

        @Volatile
        var activeOutput: DataOutputStream? = null
        @Volatile
        var activeSocket: Socket? = null

        fun sendResponseFrame(jsonPayload: String) {
            Thread {
                try {
                    val bytes = jsonPayload.toByteArray(Charsets.UTF_8)
                    val out = activeOutput ?: return@Thread
                    synchronized(out) {
                        out.writeInt(bytes.size)
                        out.write(bytes)
                        out.flush()
                    }
                } catch (_: Exception) {
                    // Daemon handles timeout/reconnect cleanly.
                }
            }.start()
        }
    }

    override fun onCreate() {
        super.onCreate()
        createChannels()
        val notif = buildForegroundNotification()
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
            startForeground(NOTIF_ID, notif, ServiceInfo.FOREGROUND_SERVICE_TYPE_CONNECTED_DEVICE)
        } else {
            startForeground(NOTIF_ID, notif)
        }
        startUdpDiscoveryListener()
    }

    private fun startUdpDiscoveryListener() {
        scope.launch {
            while (isActive) {
                try {
                    DatagramSocket(UDP_PORT).use { socket ->
                        socket.broadcast = true
                        val buf = ByteArray(512)
                        while (isActive) {
                            val packet = DatagramPacket(buf, buf.size)
                            socket.receive(packet)
                            val raw = String(packet.data, 0, packet.length, Charsets.UTF_8)
                            val obj = JSONObject(raw)
                            if (obj.optString("type") == "pc_beacon") {
                                val pcIp = packet.address.hostAddress ?: continue
                                val tcpPort = obj.optInt("tcp_port", 49721)
                                connectAndAwaitChallenge(pcIp, tcpPort)
                            }
                        }
                    }
                } catch (_: Exception) {
                    // Wi-Fi changed or interface reset; retry softly without draining battery.
                    delay(2_000L)
                }
            }
        }
    }

    private fun connectAndAwaitChallenge(pcIp: String, tcpPort: Int) {
        try {
            activeSocket?.close()
            val socket = Socket(pcIp, tcpPort).apply {
                tcpNoDelay = true
                soTimeout = 16_000
            }
            activeSocket = socket
            val input = DataInputStream(socket.getInputStream())
            val output = DataOutputStream(socket.getOutputStream())
            activeOutput = output

            val frameLen = input.readInt()
            if (frameLen in 1..65_536) {
                val frame = ByteArray(frameLen)
                input.readFully(frame)
                val challenge = ChallengeMessage.fromJson(String(frame, Charsets.UTF_8))
                launchBiometricPopup(challenge)
            }
        } catch (_: Exception) {
            // Silently ignore dropped packets or transient disconnects.
        }
    }

    private fun launchBiometricPopup(challenge: ChallengeMessage) {
        val intent = Intent(this, BiometricPopupActivity::class.java).apply {
            flags = Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_SINGLE_TOP
            putExtra(BiometricPopupActivity.EXTRA_PC_ID, challenge.pcId)
            putExtra(BiometricPopupActivity.EXTRA_NONCE, challenge.nonceB64)
            putExtra(BiometricPopupActivity.EXTRA_TIMESTAMP, challenge.timestampMs)
        }

        val fullScreenPi = PendingIntent.getActivity(
            this,
            0,
            intent,
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE
        )

        val alertNotif = NotificationCompat.Builder(this, ALERT_CHANNEL_ID)
            .setSmallIcon(android.R.drawable.ic_lock_lock)
            .setContentTitle(challenge.pcId)
            .setContentText(getString(R.string.popup_subtitle))
            .setPriority(NotificationCompat.PRIORITY_HIGH)
            .setCategory(NotificationCompat.CATEGORY_CALL)
            .setFullScreenIntent(fullScreenPi, true)
            .setAutoCancel(true)
            .build()

        val nm = getSystemService(NotificationManager::class.java)
        nm.notify(NOTIF_ID + 1, alertNotif)
        startActivity(intent)
    }

    private fun createChannels() {
        val nm = getSystemService(NotificationManager::class.java)
        nm.createNotificationChannel(
            NotificationChannel(CHANNEL_ID, "DeXLock Background Service", NotificationManager.IMPORTANCE_LOW)
        )
        nm.createNotificationChannel(
            NotificationChannel(ALERT_CHANNEL_ID, "DeXLock Unlock Requests", NotificationManager.IMPORTANCE_HIGH)
        )
    }

    private fun buildForegroundNotification(): Notification {
        return NotificationCompat.Builder(this, CHANNEL_ID)
            .setSmallIcon(android.R.drawable.ic_lock_lock)
            .setContentTitle(getString(R.string.app_name))
            .setContentText(getString(R.string.service_status_listening))
            .setOngoing(true)
            .build()
    }

    override fun onDestroy() {
        activeSocket?.close()
        scope.cancel()
        super.onDestroy()
    }

    override fun onBind(intent: Intent?): IBinder? = null
}
