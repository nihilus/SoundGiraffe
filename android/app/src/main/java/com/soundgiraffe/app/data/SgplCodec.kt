package com.soundgiraffe.app.data

import org.json.JSONArray
import org.json.JSONObject
import java.util.Collections
import java.util.Locale

data class SgplMixing(
    val crossfadeSecs: Int = 0,
    val normalization: Boolean = false,
    val eqPreset: String = "Flat",
    val masterGainDb: Float = 0f,
    val repeatMode: String = "all",
)

data class SgplEntry(
    val trackId: String,
    val path: String,
    val title: String,
    val artist: String,
    val durationMs: Long,
    val rating: Int,
    val startMs: Long = 0,
    val endMs: Long = 0,
    val gainDb: Float = 0f,
    val eqPreset: String = "",
    val notes: String = "",
    val mood: String = "",
    val tags: List<String> = emptyList(),
    val custom: Map<String, String> = emptyMap(),
)

data class SgplRule(val field: String, val op: String, val value: String)

data class SgplRuleSet(
    val match: String = "AND",
    val rules: List<SgplRule>,
    val limit: Int = 0,
    val shuffle: Boolean = false,
)

data class SgplPlaylist(
    val format: String,
    val version: Int,
    val name: String,
    val description: String,
    val mixing: SgplMixing,
    val rules: SgplRuleSet?,
    val entries: List<SgplEntry>,
    val includes: List<String>,
    val tags: List<String>,
)

/** Advanced `.sgpl` playlist JSON codec, compatible with the desktop format. */
object SgplCodec {
    const val FORMAT = "soundgiraffe-playlist"
    const val VERSION = 1

    private const val SHUFFLE_MULTIPLIER = 6364136223846793005L
    private const val SHUFFLE_INCREMENT = 1442695040888963407L

    fun toJson(p: SgplPlaylist): String {
        val root = JSONObject()
            .put("format", p.format)
            .put("version", p.version)
            .put("name", p.name)
            .put("description", p.description)
            .put("mixing", mixingJson(p.mixing))
            .put("rules", p.rules?.let { ruleSetJson(it) })
            .put("entries", entriesJson(p.entries))
            .put("includes", stringArray(p.includes))
            .put("tags", stringArray(p.tags))
        return root.toString(2)
    }

    fun fromJson(text: String): SgplPlaylist {
        val root = JSONObject(text)
        val version = intValue(root, "version", -1)
        if (version != VERSION) {
            throw IllegalArgumentException("Unsupported .sgpl version $version; expected $VERSION")
        }
        val format = stringValue(root, "format", "")
        if (!format.equals(FORMAT, ignoreCase = true) &&
            !format.equals("sgpl", ignoreCase = true) &&
            !format.equals("SoundGiraffe Playlist", ignoreCase = true)
        ) {
            throw IllegalArgumentException("Unsupported .sgpl format '$format'; expected '$FORMAT'")
        }

        val mixingObj = objectValue(root, "mixing")
        val mixing = if (mixingObj == null) {
            SgplMixing()
        } else {
            SgplMixing(
                crossfadeSecs = intValue(mixingObj, "crossfade_secs", 0),
                normalization = boolValue(mixingObj, "normalization", false),
                eqPreset = stringValue(mixingObj, "eq_preset", "Flat"),
                masterGainDb = floatValue(mixingObj, "master_gain_db", 0f),
                repeatMode = stringValue(mixingObj, "repeat_mode", "all"),
            )
        }

        val rules = objectValue(root, "rules")?.let { obj ->
            val ruleArray = arrayValue(obj, "rules")
            SgplRuleSet(
                match = stringValue(obj, "match", "AND").ifEmpty { "AND" },
                rules = (0 until ruleArray.length()).mapNotNull { i ->
                    val ruleObj = ruleArray.optJSONObject(i) ?: return@mapNotNull null
                    SgplRule(
                        field = stringValue(ruleObj, "field"),
                        op = stringValue(ruleObj, "op"),
                        value = stringValue(ruleObj, "value"),
                    )
                },
                limit = intValue(obj, "limit", 0),
                shuffle = boolValue(obj, "shuffle", false),
            )
        }

        val entriesArray = arrayValue(root, "entries")
        val entries = (0 until entriesArray.length()).mapNotNull { i ->
            val entryObj = entriesArray.optJSONObject(i) ?: return@mapNotNull null
            SgplEntry(
                trackId = stringValue(entryObj, "track_id"),
                path = stringValue(entryObj, "path"),
                title = stringValue(entryObj, "title"),
                artist = stringValue(entryObj, "artist"),
                durationMs = longValue(entryObj, "duration_ms", 0L),
                rating = intValue(entryObj, "rating", 0),
                startMs = longValue(entryObj, "start_ms", 0L),
                endMs = longValue(entryObj, "end_ms", 0L),
                gainDb = floatValue(entryObj, "gain_db", 0f),
                eqPreset = stringValue(entryObj, "eq_preset"),
                notes = stringValue(entryObj, "notes"),
                mood = stringValue(entryObj, "mood"),
                tags = stringList(entryObj, "tags"),
                custom = stringMap(objectValue(entryObj, "custom")),
            )
        }

        return SgplPlaylist(
            format = format,
            version = version,
            name = stringValue(root, "name"),
            description = stringValue(root, "description"),
            mixing = mixing,
            rules = rules,
            entries = entries,
            includes = stringList(root, "includes"),
            tags = stringList(root, "tags"),
        )
    }

    fun fromTracks(name: String, tracks: List<Track>): SgplPlaylist = SgplPlaylist(
        format = FORMAT,
        version = VERSION,
        name = name,
        description = "",
        mixing = SgplMixing(),
        rules = null,
        entries = tracks.map { track ->
            SgplEntry(
                trackId = track.id,
                path = track.path.ifBlank { track.uri },
                title = track.title,
                artist = track.artist,
                durationMs = track.durationMs,
                rating = track.rating,
            )
        },
        includes = emptyList(),
        tags = emptyList(),
    )

    fun evaluateRules(rules: SgplRuleSet, tracks: List<Track>): List<Track> {
        val mode = rules.match.trim().uppercase(Locale.ROOT)
        val matched = if (rules.rules.isEmpty()) {
            if (mode == "OR" || mode == "ANY") emptyList() else tracks
        } else {
            tracks.filter { track ->
                if (mode == "OR" || mode == "ANY") {
                    rules.rules.any { matchesCondition(track, it) }
                } else {
                    rules.rules.all { matchesCondition(track, it) }
                }
            }
        }

        val ordered = if (rules.shuffle) shuffleDeterministically(matched) else matched
        return if (rules.limit > 0) ordered.take(rules.limit) else ordered
    }

    fun exportM3u(p: SgplPlaylist): String = buildString {
        append("#EXTM3U\n")
        append("#PLAYLIST:").append(singleLine(p.name)).append('\n')
        for (entry in p.entries) {
            if (entry.path.isEmpty()) continue
            val artist = entry.artist.ifEmpty { "Unknown" }
            val title = entry.title.ifEmpty { titleFromPath(entry.path) }
            append("#EXTINF:")
                .append(entry.durationMs / 1000)
                .append(',')
                .append(singleLine(artist))
                .append(" - ")
                .append(singleLine(title))
                .append('\n')
            append(singleLine(entry.path)).append('\n')
        }
    }

    private fun mixingJson(m: SgplMixing): JSONObject = JSONObject()
        .put("crossfade_secs", m.crossfadeSecs)
        .put("normalization", m.normalization)
        .put("eq_preset", m.eqPreset)
        .put("master_gain_db", m.masterGainDb.toDouble())
        .put("repeat_mode", m.repeatMode)

    private fun ruleSetJson(r: SgplRuleSet): JSONObject = JSONObject()
        .put("match", r.match)
        .put("rules", JSONArray().also { arr ->
            r.rules.forEach { rule ->
                arr.put(
                    JSONObject()
                        .put("field", rule.field)
                        .put("op", rule.op)
                        .put("value", rule.value),
                )
            }
        })
        .put("limit", r.limit)
        .put("shuffle", r.shuffle)

    private fun entriesJson(entries: List<SgplEntry>): JSONArray {
        val arr = JSONArray()
        for (e in entries) {
            val custom = JSONObject()
            for ((key, value) in e.custom.toSortedMap()) custom.put(key, value)
            arr.put(
                JSONObject()
                    .put("track_id", e.trackId)
                    .put("path", e.path)
                    .put("title", e.title)
                    .put("artist", e.artist)
                    .put("duration_ms", e.durationMs)
                    .put("rating", e.rating)
                    .put("start_ms", e.startMs)
                    .put("end_ms", e.endMs)
                    .put("gain_db", e.gainDb.toDouble())
                    .put("eq_preset", e.eqPreset)
                    .put("notes", e.notes)
                    .put("mood", e.mood)
                    .put("tags", stringArray(e.tags))
                    .put("custom", custom),
            )
        }
        return arr
    }

    private fun stringArray(values: List<String>): JSONArray {
        val arr = JSONArray()
        values.forEach(arr::put)
        return arr
    }

    private fun value(obj: JSONObject, key: String): Any? {
        if (obj.has(key)) return obj.opt(key)
        val camel = camelCase(key)
        if (camel != key && obj.has(camel)) return obj.opt(camel)
        return null
    }

    private fun camelCase(key: String): String = buildString {
        var upperNext = false
        for (c in key) {
            if (c == '_') upperNext = true
            else if (upperNext) {
                append(c.uppercaseChar())
                upperNext = false
            } else append(c)
        }
    }

    private fun stringValue(obj: JSONObject, key: String, default: String = ""): String {
        val v = value(obj, key) ?: return default
        if (v === JSONObject.NULL) return default
        return v.toString()
    }

    private fun intValue(obj: JSONObject, key: String, default: Int): Int {
        val v = value(obj, key) ?: return default
        if (v === JSONObject.NULL) return default
        return if (v is Number) v.toInt() else v.toString().toIntOrNull() ?: default
    }

    private fun longValue(obj: JSONObject, key: String, default: Long): Long {
        val v = value(obj, key) ?: return default
        if (v === JSONObject.NULL) return default
        return if (v is Number) v.toLong() else v.toString().toLongOrNull() ?: default
    }

    private fun floatValue(obj: JSONObject, key: String, default: Float): Float {
        val v = value(obj, key) ?: return default
        if (v === JSONObject.NULL) return default
        return if (v is Number) v.toFloat() else v.toString().toFloatOrNull() ?: default
    }

    private fun boolValue(obj: JSONObject, key: String, default: Boolean): Boolean {
        val v = value(obj, key) ?: return default
        if (v === JSONObject.NULL) return default
        return if (v is Boolean) v else v.toString().equals("true", ignoreCase = true)
    }

    private fun objectValue(obj: JSONObject, key: String): JSONObject? {
        val v = value(obj, key) ?: return null
        if (v === JSONObject.NULL) return null
        return v as? JSONObject
            ?: throw IllegalArgumentException("Expected '$key' to be a JSON object")
    }

    private fun arrayValue(obj: JSONObject, key: String): JSONArray {
        val v = value(obj, key) ?: return JSONArray()
        if (v === JSONObject.NULL) return JSONArray()
        return v as? JSONArray
            ?: throw IllegalArgumentException("Expected '$key' to be a JSON array")
    }

    private fun stringList(obj: JSONObject, key: String): List<String> {
        val arr = arrayValue(obj, key)
        return (0 until arr.length()).map { arr.optString(it) }
    }

    private fun stringMap(obj: JSONObject?): Map<String, String> {
        if (obj == null) return emptyMap()
        return obj.keys().asSequence().associateWith { obj.optString(it) }
    }

    private fun matchesCondition(track: Track, rule: SgplRule): Boolean {
        val field = rule.field.trim().lowercase(Locale.ROOT)
        val op = rule.op.trim().lowercase(Locale.ROOT)
        val expected = rule.value.trim()

        val numeric = numericField(track, field)
        if (numeric != null) {
            val rhs = expected.toDoubleOrNull() ?: return false
            return when (op) {
                "=", "==", "eq" -> numeric == rhs
                "!=", "ne" -> numeric != rhs
                ">", "gt" -> numeric > rhs
                ">=", "gte" -> numeric >= rhs
                "<", "lt" -> numeric < rhs
                "<=", "lte" -> numeric <= rhs
                "in" -> expected.split(',').mapNotNull { it.trim().toDoubleOrNull() }.any { numeric == it }
                "not_in" -> expected.split(',').mapNotNull { it.trim().toDoubleOrNull() }.all { numeric != it }
                else -> false
            }
        }

        val actual = stringField(track, field)?.lowercase(Locale.ROOT) ?: return false
        val needle = expected.lowercase(Locale.ROOT)
        return when (op) {
            "=", "==", "eq" -> actual == needle
            "!=", "ne" -> actual != needle
            "contains", ":" -> actual.contains(needle)
            "not_contains" -> !actual.contains(needle)
            "starts_with" -> actual.startsWith(needle)
            "ends_with" -> actual.endsWith(needle)
            "in" -> needle.split(',').any { actual == it.trim() }
            "not_in" -> needle.split(',').all { actual != it.trim() }
            ">", "gt" -> actual > needle
            ">=", "gte" -> actual >= needle
            "<", "lt" -> actual < needle
            "<=", "lte" -> actual <= needle
            else -> false
        }
    }

    private fun numericField(track: Track, field: String): Double? = when (field) {
        "year" -> track.year.toDouble()
        "rating" -> track.rating.toDouble()
        "playcount", "play_count", "plays" -> track.playCount.toDouble()
        "duration_ms", "durationms" -> track.durationMs.toDouble()
        "duration", "duration_secs" -> track.durationMs / 1000.0
        else -> null
    }

    private fun stringField(track: Track, field: String): String? = when (field) {
        "title" -> track.title
        "artist" -> track.artist
        "album" -> track.album
        "genre" -> track.genre
        "path" -> track.path
        "uri" -> track.uri
        "id", "track_id" -> track.id
        else -> null
    }

    private fun shuffleDeterministically(tracks: List<Track>): List<Track> {
        val result = tracks.toMutableList()
        var state = 0L
        for (i in result.size - 1 downTo 1) {
            state = state * SHUFFLE_MULTIPLIER + SHUFFLE_INCREMENT
            val j = ((state ushr 33) % (i + 1).toLong()).toInt()
            Collections.swap(result, i, j)
        }
        return result
    }

    private fun singleLine(text: String): String = text.replace('\r', ' ').replace('\n', ' ')

    private fun titleFromPath(path: String): String {
        val name = path.substringAfterLast('/').substringAfterLast('\\')
        val dot = name.lastIndexOf('.')
        return if (dot > 0) name.substring(0, dot) else name
    }
}
