package com.soundgiraffe.app.data

import android.content.Context
import org.json.JSONArray
import org.json.JSONException
import org.json.JSONObject
import java.io.ByteArrayOutputStream
import java.io.IOException
import java.io.InputStream
import java.net.HttpURLConnection
import java.net.URL
import java.net.URLEncoder
import java.nio.charset.StandardCharsets
import java.security.MessageDigest

data class LastFmConfig(
    val apiKey: String = "",
    val apiSecret: String = "",
    val sessionKey: String = "",
    val username: String = "",
    val enabled: Boolean = false,
)

data class LastFmSession(
    val key: String,
    val username: String = "",
)

object LastFmClient {
    const val ENDPOINT = "https://ws.audioscrobbler.com/2.0/"

    private const val MAX_RESPONSE_BYTES = 512 * 1024
    private const val MIN_SCROBBLE_DURATION_MS = 30_000L
    private const val FOUR_MINUTES_MS = 240_000L
    private const val DEFAULT_TIMEOUT_MS = 12_000
    private const val REDACTED = "[redacted]"
    private val HEX_DIGITS = "0123456789abcdef".toCharArray()

    fun apiSignature(params: Map<String, String>, secret: String): String {
        val raw = buildString {
            for (key in params.keys.sorted()) {
                append(key)
                append(params.getValue(key))
            }
            append(secret)
        }
        return md5Hex(raw)
    }

    fun shouldScrobble(positionMs: Long, durationMs: Long): Boolean {
        if (durationMs < MIN_SCROBBLE_DURATION_MS) return false
        val halfDurationMs = durationMs / 2 + durationMs % 2
        return positionMs >= halfDurationMs || positionMs >= FOUR_MINUTES_MS
    }

    fun urlEncode(value: String): String =
        URLEncoder.encode(value, StandardCharsets.UTF_8.name())

    fun formEncode(params: Map<String, String>): String =
        params.keys.sorted().joinToString("&") { key ->
            "${urlEncode(key)}=${urlEncode(params.getValue(key))}"
        }

    fun redact(text: String, vararg secrets: String): String {
        var result = text
        for (secret in secrets) {
            if (secret.isEmpty()) continue
            result = result.replace(secret, REDACTED)
            val encoded = urlEncode(secret)
            if (encoded != secret) result = result.replace(encoded, REDACTED)
        }
        return result
    }

    fun redact(text: String, config: LastFmConfig): String =
        redact(text, config.apiSecret, config.sessionKey)

    fun signedRequest(
        method: String,
        params: Map<String, String>,
        config: LastFmConfig,
        timeoutMs: Int = DEFAULT_TIMEOUT_MS,
    ): JSONObject {
        if (config.apiKey.isEmpty() || config.apiSecret.isEmpty()) {
            throw IOException("Last.fm API key and secret are required")
        }
        val body = LinkedHashMap<String, String>()
        body.putAll(params)
        body.remove("api_sig")
        body["method"] = method
        body["api_key"] = config.apiKey
        body["format"] = "json"
        if (config.sessionKey.isNotEmpty()) {
            body["sk"] = config.sessionKey
        } else {
            body.remove("sk")
        }
        body["api_sig"] = apiSignature(body, config.apiSecret)
        return postForm(body, config, timeoutMs)
    }

    fun updateNowPlaying(
        artist: String,
        title: String,
        album: String,
        durationSec: Long,
        config: LastFmConfig,
    ): JSONObject {
        requireTrack(artist, title)
        val params = linkedMapOf(
            "artist" to artist,
            "track" to title,
        )
        if (album.isNotEmpty()) params["album"] = album
        if (durationSec != 0L) params["duration"] = durationSec.toString()
        return signedRequest("track.updateNowPlaying", params, config)
    }

    fun scrobble(
        artist: String,
        title: String,
        album: String,
        timestampSec: Long,
        durationSec: Long,
        config: LastFmConfig,
    ): JSONObject {
        requireTrack(artist, title)
        val params = linkedMapOf(
            "artist" to artist,
            "track" to title,
            "timestamp" to timestampSec.toString(),
        )
        if (album.isNotEmpty()) params["album"] = album
        if (durationSec != 0L) params["duration"] = durationSec.toString()
        return signedRequest("track.scrobble", params, config)
    }

    fun loveTrack(artist: String, title: String, config: LastFmConfig): JSONObject {
        requireTrack(artist, title)
        return signedRequest(
            "track.love",
            linkedMapOf("artist" to artist, "track" to title),
            config,
        )
    }

    fun unloveTrack(artist: String, title: String, config: LastFmConfig): JSONObject {
        requireTrack(artist, title)
        return signedRequest(
            "track.unlove",
            linkedMapOf("artist" to artist, "track" to title),
            config,
        )
    }

    fun trackInfo(artist: String, title: String, apiKey: String): JSONObject {
        requireTrack(artist, title)
        return unsignedRequest(
            "track.getInfo",
            linkedMapOf("artist" to artist, "track" to title),
            apiKey,
        )
    }

    fun similarTracks(artist: String, title: String, apiKey: String): JSONObject {
        requireTrack(artist, title)
        return unsignedRequest(
            "track.getSimilar",
            linkedMapOf("artist" to artist, "track" to title),
            apiKey,
        )
    }

    fun authGetToken(config: LastFmConfig): String {
        if (config.apiKey.isEmpty() || config.apiSecret.isEmpty()) {
            throw IOException("Last.fm API key and secret are required")
        }
        val json = signedRequest(
            "auth.getToken",
            emptyMap(),
            config.copy(sessionKey = ""),
        )
        val token = json.optString("token").trim()
        if (token.isEmpty()) throw IOException("Last.fm auth token missing from response")
        return token
    }

    fun buildAuthUrl(token: String, apiKey: String): String =
        "https://www.last.fm/api/auth/?api_key=${urlEncode(apiKey.trim())}" +
            "&token=${urlEncode(token.trim())}"

    fun authGetSession(token: String, config: LastFmConfig): JSONObject {
        if (config.apiKey.isEmpty() || config.apiSecret.isEmpty()) {
            throw IOException("Last.fm API key and secret are required")
        }
        if (token.isEmpty()) throw IOException("Last.fm auth token is required")
        val body = linkedMapOf(
            "method" to "auth.getSession",
            "api_key" to config.apiKey,
            "format" to "json",
            "token" to token,
        )
        body["api_sig"] = apiSignature(body, config.apiSecret)
        return postForm(body, config, DEFAULT_TIMEOUT_MS)
    }

    fun authGetMobileSession(
        username: String,
        password: String,
        config: LastFmConfig,
    ): JSONObject {
        if (config.apiKey.isEmpty() || config.apiSecret.isEmpty()) {
            throw IOException("Last.fm API key and secret are required")
        }
        if (username.trim().isEmpty() || password.isEmpty()) {
            throw IOException("Last.fm username and password are required")
        }
        val body = linkedMapOf(
            "method" to "auth.getMobileSession",
            "api_key" to config.apiKey,
            "format" to "json",
            "username" to username.trim(),
            "password" to password,
        )
        body["api_sig"] = apiSignature(body, config.apiSecret)
        return postForm(body, config, DEFAULT_TIMEOUT_MS)
    }

    fun extractSession(response: JSONObject): LastFmSession? {
        val session = response.optJSONObject("session") ?: return null
        val key = session.optString("key").trim()
        if (key.isEmpty()) return null
        return LastFmSession(
            key = key,
            username = session.optString("name").trim(),
        )
    }

    private fun unsignedRequest(
        method: String,
        params: Map<String, String>,
        apiKey: String,
    ): JSONObject {
        if (apiKey.isEmpty()) throw IOException("Last.fm API key is required")
        val body = LinkedHashMap<String, String>()
        body.putAll(params)
        body["method"] = method
        body["api_key"] = apiKey
        body["format"] = "json"
        return postForm(body, LastFmConfig(apiKey = apiKey), DEFAULT_TIMEOUT_MS)
    }

    private fun requireTrack(artist: String, title: String) {
        if (artist.trim().isEmpty() || title.trim().isEmpty()) {
            throw IOException("artist and track title are required")
        }
    }

    private fun postForm(
        params: Map<String, String>,
        config: LastFmConfig,
        timeoutMs: Int,
    ): JSONObject {
        val bodyBytes = formEncode(params).toByteArray(StandardCharsets.UTF_8)
        var connection: HttpURLConnection? = null
        try {
            val conn = URL(ENDPOINT).openConnection() as HttpURLConnection
            connection = conn
            conn.requestMethod = "POST"
            conn.connectTimeout = timeoutMs.coerceAtLeast(1)
            conn.readTimeout = timeoutMs.coerceAtLeast(1)
            conn.doOutput = true
            conn.doInput = true
            conn.useCaches = false
            conn.setRequestProperty("Content-Type", "application/x-www-form-urlencoded")
            conn.setRequestProperty("Accept", "application/json")
            conn.setRequestProperty("User-Agent", "SoundGiraffe")
            conn.outputStream.use { it.write(bodyBytes) }
            val code = conn.responseCode
            val stream = if (code in 200..299) conn.inputStream else conn.errorStream
            val text = readBounded(stream)
            return parseResponse(text, code, config)
        } catch (e: IOException) {
            throw ioError(e, config)
        } finally {
            connection?.disconnect()
        }
    }

    private fun parseResponse(text: String, httpCode: Int, config: LastFmConfig): JSONObject {
        val json = if (text.isBlank()) {
            null
        } else {
            try {
                JSONObject(text)
            } catch (e: JSONException) {
                null
            }
        }
        if (json == null) {
            if (httpCode !in 200..299) {
                throw IOException(redact("Last.fm HTTP $httpCode: invalid JSON", config))
            }
            throw IOException("Last.fm returned invalid JSON")
        }
        if (json.has("error") && !json.isNull("error")) {
            val code = json.opt("error")?.toString() ?: "unknown"
            val message = json.optString("message").ifBlank { "request failed" }
            throw IOException(redact("Last.fm error $code: $message", config))
        }
        if (httpCode !in 200..299) {
            val message = json.optString("message").trim()
            val detail = if (message.isEmpty()) "" else ": $message"
            throw IOException(redact("Last.fm HTTP $httpCode$detail", config))
        }
        return json
    }

    private fun readBounded(stream: InputStream?): String {
        if (stream == null) return ""
        stream.use { input ->
            val output = ByteArrayOutputStream()
            val buffer = ByteArray(8 * 1024)
            var total = 0
            while (true) {
                val read = input.read(buffer)
                if (read < 0) break
                total += read
                if (total > MAX_RESPONSE_BYTES) {
                    throw IOException("Last.fm response exceeds $MAX_RESPONSE_BYTES bytes")
                }
                output.write(buffer, 0, read)
            }
            return String(output.toByteArray(), StandardCharsets.UTF_8)
        }
    }

    private fun ioError(error: IOException, config: LastFmConfig): IOException {
        val message = redact(error.message ?: error.javaClass.simpleName, config)
        if (message.startsWith("Last.fm ")) return IOException(message, error)
        return IOException("Last.fm request failed: $message", error)
    }

    private fun md5Hex(text: String): String {
        val digest = MessageDigest.getInstance("MD5")
            .digest(text.toByteArray(StandardCharsets.UTF_8))
        val out = StringBuilder(digest.size * 2)
        for (byte in digest) {
            val value = byte.toInt() and 0xff
            out.append(HEX_DIGITS[value ushr 4])
            out.append(HEX_DIGITS[value and 0x0f])
        }
        return out.toString()
    }
}

data class ScrobbleEntry(
    val artist: String,
    val title: String,
    val album: String,
    val timestampSec: Long,
    val durationSec: Long,
)

object LastFmStore {
    private const val PREFS_NAME = "soundgiraffe"
    private const val KEY_API_KEY = "lastfm_api_key"
    private const val KEY_API_SECRET = "lastfm_api_secret"
    private const val KEY_SESSION_KEY = "lastfm_session_key"
    private const val KEY_USERNAME = "lastfm_username"
    private const val KEY_ENABLED = "lastfm_enabled"
    private const val KEY_PENDING = "lastfm_pending_scrobbles"
    private const val MAX_PENDING_SCROBBLES = 100
    private const val MAX_FLUSH_ATTEMPTS = 20

    @Synchronized
    fun load(context: Context): LastFmConfig {
        val prefs = prefs(context)
        return LastFmConfig(
            apiKey = prefs.getString(KEY_API_KEY, "") ?: "",
            apiSecret = prefs.getString(KEY_API_SECRET, "") ?: "",
            sessionKey = prefs.getString(KEY_SESSION_KEY, "") ?: "",
            username = prefs.getString(KEY_USERNAME, "") ?: "",
            enabled = prefs.getBoolean(KEY_ENABLED, false),
        )
    }

    @Synchronized
    fun save(context: Context, config: LastFmConfig) {
        prefs(context).edit()
            .putString(KEY_API_KEY, config.apiKey)
            .putString(KEY_API_SECRET, config.apiSecret)
            .putString(KEY_SESSION_KEY, config.sessionKey)
            .putString(KEY_USERNAME, config.username)
            .putBoolean(KEY_ENABLED, config.enabled)
            .apply()
    }

    @Synchronized
    fun pendingScrobbles(context: Context): List<ScrobbleEntry> =
        decodePending(prefs(context).getString(KEY_PENDING, null))

    @Synchronized
    fun queueScrobble(context: Context, entry: ScrobbleEntry) {
        val updated = capPending(pendingScrobbles(context) + entry)
        savePending(context, updated)
    }

    @Synchronized
    fun flushPending(context: Context, config: LastFmConfig): Int {
        val entries = pendingScrobbles(context)
        if (entries.isEmpty()) return 0
        var submitted = 0
        val remaining = ArrayList<ScrobbleEntry>(entries.size)
        entries.forEachIndexed { index, entry ->
            if (index < MAX_FLUSH_ATTEMPTS) {
                val ok = try {
                    LastFmClient.scrobble(
                        entry.artist,
                        entry.title,
                        entry.album,
                        entry.timestampSec,
                        entry.durationSec,
                        config,
                    )
                    true
                } catch (e: IOException) {
                    false
                }
                if (ok) {
                    submitted++
                    return@forEachIndexed
                }
            }
            remaining += entry
        }
        if (submitted > 0) savePending(context, remaining)
        return submitted
    }

    fun shouldScrobble(positionMs: Long, durationMs: Long): Boolean =
        LastFmClient.shouldScrobble(positionMs, durationMs)

    fun encodePending(entries: List<ScrobbleEntry>): String {
        val array = JSONArray()
        for (entry in entries) {
            array.put(
                JSONObject()
                    .put("artist", entry.artist)
                    .put("title", entry.title)
                    .put("album", entry.album)
                    .put("timestamp_sec", entry.timestampSec)
                    .put("duration_sec", entry.durationSec),
            )
        }
        return array.toString()
    }

    fun decodePending(raw: String?): List<ScrobbleEntry> {
        if (raw.isNullOrBlank()) return emptyList()
        val array = try {
            JSONArray(raw)
        } catch (e: JSONException) {
            return emptyList()
        }
        val entries = ArrayList<ScrobbleEntry>(array.length())
        for (i in 0 until array.length()) {
            val obj = array.optJSONObject(i) ?: continue
            entries += ScrobbleEntry(
                artist = obj.optString("artist", ""),
                title = obj.optString("title", ""),
                album = obj.optString("album", ""),
                timestampSec = obj.optLong("timestamp_sec", 0L),
                durationSec = obj.optLong("duration_sec", 0L),
            )
        }
        return entries
    }

    fun capPending(entries: List<ScrobbleEntry>): List<ScrobbleEntry> =
        if (entries.size <= MAX_PENDING_SCROBBLES) {
            entries.toList()
        } else {
            entries.takeLast(MAX_PENDING_SCROBBLES)
        }

    private fun savePending(context: Context, entries: List<ScrobbleEntry>) {
        prefs(context).edit()
            .putString(KEY_PENDING, encodePending(entries))
            .apply()
    }

    private fun prefs(context: Context) =
        (context.applicationContext ?: context).getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE)
}
