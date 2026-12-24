package com.dexlock.app.protocol

import org.json.JSONObject

data class ChallengeMessage(
    val pcId: String,
    val nonceB64: String,
    val timestampMs: Long,
    val expiresInMs: Long
) {
    companion object {
        fun fromJson(raw: String): ChallengeMessage {
            val obj = JSONObject(raw)
            return ChallengeMessage(
                pcId = obj.getString("pc_id"),
                nonceB64 = obj.getString("nonce_b64"),
                timestampMs = obj.getLong("timestamp_ms"),
                expiresInMs = obj.optLong("expires_in_ms", 15_000L)
            )
        }
    }
}

object ProtocolBuilder {
    fun buildChallengeResponse(
        pcId: String,
        nonceB64: String,
        timestampMs: Long,
        deviceId: String,
        sigB64: String
    ): String {
        return JSONObject().apply {
            put("v", 1)
            put("type", "challenge_response")
            put("pc_id", pcId)
            put("nonce_b64", nonceB64)
            put("timestamp_ms", timestampMs)
            put("device_id", deviceId)
            put("sig_b64", sigB64)
        }.toString()
    }
}
