package com.soundgiraffe.app.data

import android.content.Context
import android.content.SharedPreferences
import android.net.Uri
import org.json.JSONArray
import org.json.JSONException
import org.json.JSONObject
import java.io.ByteArrayOutputStream
import java.io.IOException

data class BackupSummary(
    val tracks: Int,
    val playlists: Int,
    val radioStations: Int,
    val skins: Int,
    val hasLastFm: Boolean,
)

object BackupManager {
    const val FORMAT = "soundgiraffe-android-backup"
    const val VERSION = 1
    const val MAX_BACKUP_BYTES = 16 * 1024 * 1024

    private const val PREFS_NAME = "soundgiraffe"
    private const val RATING_PREFIX = "rating:"
    private const val PLAYS_PREFIX = "plays:"

    fun exportBackupJson(
        repository: LibraryRepository,
        context: Context,
        includeSecrets: Boolean = false,
    ): String {
        val root = JSONObject()
            .put("format", FORMAT)
            .put("version", VERSION)
            .put("created_ms", System.currentTimeMillis())
            .put("playlists", encodePlaylists(repository.playlists()))
            .put("radio", encodeRadio(repository.radioStations()))
            .put("skins", encodeSkins(repository.customSkins()))
            .put("lastfm", encodeLastFm(LastFmStore.load(context), includeSecrets))

        val ratings = JSONObject()
        val plays = JSONObject()
        for ((key, value) in prefs(context).all) {
            if (value !is Number) continue
            when {
                key.startsWith(RATING_PREFIX) && key.length > RATING_PREFIX.length -> {
                    ratings.put(
                        key.substring(RATING_PREFIX.length),
                        value.toInt().coerceIn(0, 5),
                    )
                }
                key.startsWith(PLAYS_PREFIX) && key.length > PLAYS_PREFIX.length -> {
                    plays.put(
                        key.substring(PLAYS_PREFIX.length),
                        value.toInt().coerceAtLeast(0),
                    )
                }
            }
        }
        root.put("ratings", ratings)
        root.put("plays", plays)
        return root.toString()
    }

    fun parseBackupJson(text: String): JSONObject {
        if (text.isBlank()) throw IllegalArgumentException("Backup is empty")
        if (text.length > MAX_BACKUP_BYTES) {
            throw IllegalArgumentException("Backup is larger than 16 MiB")
        }
        if (text.toByteArray(Charsets.UTF_8).size > MAX_BACKUP_BYTES) {
            throw IllegalArgumentException("Backup is larger than 16 MiB")
        }
        val root = try {
            JSONObject(text.removePrefix("\uFEFF"))
        } catch (e: JSONException) {
            throw IllegalArgumentException("Not a valid backup JSON file", e)
        }
        if (root.optString("format") != FORMAT) {
            throw IllegalArgumentException("Unsupported backup format")
        }
        val version = (root.opt("version") as? Number)?.toInt()
        if (version != VERSION) {
            throw IllegalArgumentException("Unsupported backup version")
        }
        return root
    }

    fun importBackupJson(
        repository: LibraryRepository,
        context: Context,
        text: String,
    ): BackupSummary {
        val root = parseBackupJson(text)

        val incomingPlaylists = parsePlaylists(root.optJSONArray("playlists"))
        if (incomingPlaylists.isNotEmpty()) {
            val merged = repository.playlists().toMutableList()
            for (playlist in incomingPlaylists) {
                val index = merged.indexOfFirst { existing ->
                    (playlist.id.isNotBlank() && existing.id == playlist.id) ||
                        (playlist.name.isNotBlank() && existing.name == playlist.name)
                }
                if (index >= 0) merged[index] = playlist else merged += playlist
            }
            repository.savePlaylists(merged)
        }

        val incomingRadio = parseRadio(root.optJSONArray("radio"))
        if (incomingRadio.isNotEmpty()) {
            val merged = repository.radioStations().toMutableList()
            for (station in incomingRadio) {
                val index = merged.indexOfFirst { existing ->
                    (station.id.isNotBlank() && existing.id == station.id) ||
                        (station.url.isNotBlank() && existing.url == station.url)
                }
                if (index >= 0) merged[index] = station else merged += station
            }
            repository.saveRadioStations(merged)
        }

        val incomingSkins = parseSkins(root.optJSONArray("skins"))
        if (incomingSkins.isNotEmpty()) {
            val merged = LinkedHashMap<String, SkinPalette>()
            repository.customSkins().forEach { merged[it.name] = it }
            incomingSkins.forEach { merged[it.name] = it }
            repository.saveCustomSkins(merged.values.toList())
        }

        var hasLastFm = false
        root.optJSONObject("lastfm")?.let { lastFm ->
            val current = LastFmStore.load(context)
            val merged = LastFmConfig(
                apiKey = readString(lastFm, "api_key", current.apiKey),
                apiSecret = readString(lastFm, "api_secret", current.apiSecret),
                sessionKey = readString(lastFm, "session_key", current.sessionKey),
                username = readString(lastFm, "username", current.username),
                enabled = readBoolean(lastFm, "enabled", current.enabled),
            )
            LastFmStore.save(context, merged)
            hasLastFm = merged.apiKey.isNotBlank() ||
                merged.apiSecret.isNotBlank() ||
                merged.sessionKey.isNotBlank() ||
                merged.username.isNotBlank() ||
                merged.enabled
        }

        val importedTrackIds = HashSet<String>()
        val prefs = prefs(context)
        val editor = prefs.edit()
        root.optJSONObject("ratings")?.let { ratings ->
            for (key in ratings.keys()) {
                val value = ratings.opt(key) as? Number ?: continue
                if (key.isBlank()) continue
                editor.putInt(RATING_PREFIX + key, value.toInt().coerceIn(0, 5))
                importedTrackIds += key
            }
        }
        root.optJSONObject("plays")?.let { plays ->
            for (key in plays.keys()) {
                val value = plays.opt(key) as? Number ?: continue
                if (key.isBlank()) continue
                editor.putInt(PLAYS_PREFIX + key, value.toInt().coerceAtLeast(0))
                importedTrackIds += key
            }
        }
        editor.apply()

        return BackupSummary(
            tracks = importedTrackIds.size,
            playlists = incomingPlaylists.size,
            radioStations = incomingRadio.size,
            skins = incomingSkins.size,
            hasLastFm = hasLastFm,
        )
    }

    fun writeBackupToUri(context: Context, uri: Uri, text: String) {
        val bytes = text.toByteArray(Charsets.UTF_8)
        if (bytes.size > MAX_BACKUP_BYTES) {
            throw IOException("Backup is larger than 16 MiB")
        }
        val output = context.contentResolver.openOutputStream(uri, "wt")
            ?: throw IOException("Could not open backup file for writing")
        output.use { it.write(bytes) }
    }

    fun readBackupFromUri(context: Context, uri: Uri): String {
        val input = context.contentResolver.openInputStream(uri)
            ?: throw IOException("Could not open backup file")
        val bytes = input.use { stream ->
            val output = ByteArrayOutputStream()
            val buffer = ByteArray(16 * 1024)
            var total = 0
            while (true) {
                val read = stream.read(buffer)
                if (read < 0) break
                total += read
                if (total > MAX_BACKUP_BYTES) {
                    throw IOException("Backup file is larger than 16 MiB")
                }
                output.write(buffer, 0, read)
            }
            output.toByteArray()
        }
        return String(bytes, Charsets.UTF_8).removePrefix("\uFEFF")
    }

    private fun encodePlaylists(playlists: List<Playlist>): JSONArray {
        val array = JSONArray()
        playlists.forEach { playlist ->
            val trackIds = JSONArray()
            playlist.trackIds.forEach { trackIds.put(it) }
            array.put(
                JSONObject()
                    .put("id", playlist.id)
                    .put("name", playlist.name)
                    .put("track_ids", trackIds)
                    .put("auto", playlist.auto),
            )
        }
        return array
    }

    private fun encodeRadio(stations: List<RadioStation>): JSONArray {
        val array = JSONArray()
        stations.forEach { station ->
            array.put(
                JSONObject()
                    .put("id", station.id)
                    .put("name", station.name)
                    .put("url", station.url)
                    .put("genre", station.genre)
                    .put("country", station.country)
                    .put("bitrate", station.bitrate),
            )
        }
        return array
    }

    private fun encodeSkins(skins: List<SkinPalette>): JSONArray {
        val array = JSONArray()
        skins.forEach { skin ->
            array.put(JSONObject(SkinPaletteCodec.toJson(skin)))
        }
        return array
    }

    private fun encodeLastFm(config: LastFmConfig, includeSecrets: Boolean): JSONObject {
        val obj = JSONObject()
        if (includeSecrets) {
            obj.put("api_key", config.apiKey)
            obj.put("api_secret", config.apiSecret)
            obj.put("session_key", config.sessionKey)
        }
        obj.put("username", config.username)
        obj.put("enabled", config.enabled)
        return obj
    }

    private fun parsePlaylists(array: JSONArray?): List<Playlist> {
        if (array == null) return emptyList()
        val out = ArrayList<Playlist>(array.length())
        for (i in 0 until array.length()) {
            val obj = array.optJSONObject(i) ?: continue
            val id = readString(obj, "id", "")
            val name = readString(obj, "name", "")
            if (id.isBlank() && name.isBlank()) continue
            val trackIds = obj.optJSONArray("track_ids")?.let { ids ->
                (0 until ids.length()).mapNotNull { index ->
                    (ids.opt(index) as? String)?.takeIf { it.isNotBlank() }
                }
            } ?: emptyList()
            out += Playlist(
                id = id,
                name = name,
                trackIds = trackIds,
                auto = readBoolean(obj, "auto", false),
            )
        }
        return out
    }

    private fun parseRadio(array: JSONArray?): List<RadioStation> {
        if (array == null) return emptyList()
        val out = ArrayList<RadioStation>(array.length())
        for (i in 0 until array.length()) {
            val obj = array.optJSONObject(i) ?: continue
            val id = readString(obj, "id", "")
            val name = readString(obj, "name", "")
            val url = readString(obj, "url", "")
            if (id.isBlank() && name.isBlank() && url.isBlank()) continue
            out += RadioStation(
                id = id,
                name = name,
                url = url,
                genre = readString(obj, "genre", ""),
                country = readString(obj, "country", ""),
                bitrate = (obj.opt("bitrate") as? Number)?.toInt()?.coerceAtLeast(0) ?: 0,
            )
        }
        return out
    }

    private fun parseSkins(array: JSONArray?): List<SkinPalette> {
        if (array == null) return emptyList()
        val out = ArrayList<SkinPalette>(array.length())
        for (i in 0 until array.length()) {
            val raw = when (val item = array.opt(i)) {
                is JSONObject -> item.toString()
                is String -> item
                else -> continue
            }
            SkinPaletteCodec.parse(raw)?.let { out += it }
        }
        return out
    }

    private fun readString(obj: JSONObject, key: String, fallback: String): String =
        if (!obj.has(key) || obj.isNull(key)) fallback else obj.optString(key, fallback)

    private fun readBoolean(obj: JSONObject, key: String, fallback: Boolean): Boolean =
        if (!obj.has(key) || obj.isNull(key)) fallback else obj.optBoolean(key, fallback)

    private fun prefs(context: Context): SharedPreferences =
        (context.applicationContext ?: context).getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE)
}
