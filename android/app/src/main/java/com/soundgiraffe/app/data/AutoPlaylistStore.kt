package com.soundgiraffe.app.data

import android.content.Context
import android.content.SharedPreferences
import org.json.JSONArray
import org.json.JSONObject
import java.util.Collections
import java.util.Locale
import java.util.UUID

data class AutoPlaylistRules(
    val artistContains: String = "",
    val albumContains: String = "",
    val genreContains: String = "",
    val titleContains: String = "",
    val minRating: Int = 0,
    val yearFrom: Int = 0,
    val yearTo: Int = 0,
    val maxDurationMs: Long = 0L,
    val limit: Int = 0,
    val shuffle: Boolean = false,
)

data class AutoPlaylist(
    val id: String = "",
    val name: String = "",
    val rules: AutoPlaylistRules = AutoPlaylistRules(),
)

/** Named autoplaylist rule storage and pure AND-rule evaluation. */
object AutoPlaylistStore {
    const val PREFS_NAME = "soundgiraffe"
    const val KEY_AUTOPLAYLISTS = "auto_playlists"
    private const val MAX_AUTOPLAYLISTS = 100
    private const val SHUFFLE_MULTIPLIER = 6364136223846793005L
    private const val SHUFFLE_INCREMENT = 1442695040888963407L

    fun newId(): String = "auto:${UUID.randomUUID().toString().take(8)}"

    fun matches(rules: AutoPlaylistRules, track: Track): Boolean {
        if (rules.minRating > 0 && track.rating < rules.minRating) return false
        if (rules.yearFrom > 0 && track.year < rules.yearFrom) return false
        if (rules.yearTo > 0 && track.year > rules.yearTo) return false
        if (rules.maxDurationMs > 0L && track.durationMs > rules.maxDurationMs) return false
        if (rules.artistContains.trim().isNotEmpty() &&
            !track.artist.contains(rules.artistContains.trim(), ignoreCase = true)
        ) {
            return false
        }
        if (rules.albumContains.trim().isNotEmpty() &&
            !track.album.contains(rules.albumContains.trim(), ignoreCase = true)
        ) {
            return false
        }
        if (rules.genreContains.trim().isNotEmpty() &&
            !track.genre.contains(rules.genreContains.trim(), ignoreCase = true)
        ) {
            return false
        }
        if (rules.titleContains.trim().isNotEmpty() &&
            !track.title.contains(rules.titleContains.trim(), ignoreCase = true)
        ) {
            return false
        }
        return true
    }

    fun evaluate(rules: AutoPlaylistRules, tracks: List<Track>): List<Track> {
        val matched = tracks.filter { matches(rules, it) }
        val ordered = if (rules.shuffle) shuffleDeterministically(matched) else matched
        return if (rules.limit > 0) ordered.take(rules.limit) else ordered
    }

    fun evaluate(playlist: AutoPlaylist, tracks: List<Track>): List<Track> =
        evaluate(playlist.rules, tracks)

    fun encode(playlists: List<AutoPlaylist>): String {
        val array = JSONArray()
        for (playlist in playlists) {
            val r = playlist.rules
            val rules = JSONObject()
                .put("artist_contains", r.artistContains)
                .put("album_contains", r.albumContains)
                .put("genre_contains", r.genreContains)
                .put("title_contains", r.titleContains)
                .put("min_rating", r.minRating)
                .put("year_from", r.yearFrom)
                .put("year_to", r.yearTo)
                .put("max_duration_ms", r.maxDurationMs)
                .put("limit", r.limit)
                .put("shuffle", r.shuffle)
            array.put(
                JSONObject()
                    .put("id", playlist.id)
                    .put("name", playlist.name)
                    .put("rules", rules),
            )
        }
        return array.toString()
    }

    fun decode(raw: String?): List<AutoPlaylist> {
        if (raw.isNullOrBlank()) return emptyList()
        val array = runCatching { JSONArray(raw) }.getOrNull() ?: return emptyList()
        val result = ArrayList<AutoPlaylist>(array.length())
        for (i in 0 until array.length()) {
            val obj = array.optJSONObject(i) ?: continue
            val rulesObj = obj.optJSONObject("rules") ?: obj
            val rules = AutoPlaylistRules(
                artistContains = rulesObj.optString("artist_contains", ""),
                albumContains = rulesObj.optString("album_contains", ""),
                genreContains = rulesObj.optString("genre_contains", ""),
                titleContains = rulesObj.optString("title_contains", ""),
                minRating = rulesObj.optInt("min_rating", 0).coerceIn(0, 5),
                yearFrom = rulesObj.optInt("year_from", 0).coerceAtLeast(0),
                yearTo = rulesObj.optInt("year_to", 0).coerceAtLeast(0),
                maxDurationMs = rulesObj.optLong("max_duration_ms", 0L).coerceAtLeast(0L),
                limit = rulesObj.optInt("limit", 0).coerceAtLeast(0),
                shuffle = rulesObj.optBoolean("shuffle", false),
            )
            result += AutoPlaylist(
                id = obj.optString("id", ""),
                name = obj.optString("name", ""),
                rules = rules,
            )
        }
        return result
    }

    fun load(context: Context): List<AutoPlaylist> =
        decode(prefs(context).getString(KEY_AUTOPLAYLISTS, null))

    fun save(context: Context, playlists: List<AutoPlaylist>) {
        prefs(context).edit()
            .putString(KEY_AUTOPLAYLISTS, encode(playlists.take(MAX_AUTOPLAYLISTS)))
            .apply()
    }

    fun upsert(existing: List<AutoPlaylist>, playlist: AutoPlaylist): List<AutoPlaylist> {
        val withId = if (playlist.id.isBlank()) playlist.copy(id = newId()) else playlist
        val index = existing.indexOfFirst { it.id == withId.id }
        return if (index >= 0) {
            existing.toMutableList().also { it[index] = withId }
        } else {
            existing + withId
        }
    }

    fun upsert(context: Context, playlist: AutoPlaylist): List<AutoPlaylist> {
        val updated = upsert(load(context), playlist).take(MAX_AUTOPLAYLISTS)
        save(context, updated)
        return updated
    }

    fun remove(context: Context, id: String): List<AutoPlaylist> {
        val updated = load(context).filterNot { it.id == id }
        save(context, updated)
        return updated
    }

    fun toSgpl(auto: AutoPlaylist): SgplPlaylist {
        val rules = auto.rules
        val terms = ArrayList<SgplRule>()
        rules.artistContains.trim().takeIf { it.isNotEmpty() }?.let {
            terms += SgplRule("artist", "contains", it)
        }
        rules.albumContains.trim().takeIf { it.isNotEmpty() }?.let {
            terms += SgplRule("album", "contains", it)
        }
        rules.genreContains.trim().takeIf { it.isNotEmpty() }?.let {
            terms += SgplRule("genre", "contains", it)
        }
        rules.titleContains.trim().takeIf { it.isNotEmpty() }?.let {
            terms += SgplRule("title", "contains", it)
        }
        if (rules.minRating > 0) {
            terms += SgplRule("rating", ">=", rules.minRating.coerceIn(0, 5).toString())
        }
        if (rules.yearFrom > 0) {
            terms += SgplRule("year", ">=", rules.yearFrom.toString())
        }
        if (rules.yearTo > 0) {
            terms += SgplRule("year", "<=", rules.yearTo.toString())
        }
        if (rules.maxDurationMs > 0L) {
            terms += SgplRule("duration_ms", "<=", rules.maxDurationMs.toString())
        }
        val ruleSet = SgplRuleSet(
            match = "AND",
            rules = terms,
            limit = rules.limit.coerceAtLeast(0),
            shuffle = rules.shuffle,
        )
        return SgplPlaylist(
            format = SgplCodec.FORMAT,
            version = SgplCodec.VERSION,
            name = auto.name,
            description = "",
            mixing = SgplMixing(),
            rules = ruleSet,
            entries = emptyList(),
            includes = emptyList(),
            tags = emptyList(),
        )
    }

    fun fromSgpl(sgpl: SgplPlaylist): AutoPlaylist {
        var artist = ""
        var album = ""
        var genre = ""
        var title = ""
        var minRating = 0
        var yearFrom = 0
        var yearTo = 0
        var maxDurationMs = 0L
        val ruleSet = sgpl.rules
        if (ruleSet != null) {
            for (rule in ruleSet.rules) {
                val field = rule.field.trim().lowercase(Locale.ROOT)
                val op = rule.op.trim().lowercase(Locale.ROOT)
                val value = rule.value.trim()
                when (field) {
                    "artist" -> if (isContainsOp(op)) artist = value
                    "album" -> if (isContainsOp(op)) album = value
                    "genre" -> if (isContainsOp(op)) genre = value
                    "title" -> if (isContainsOp(op)) title = value
                    "rating" -> if (op == ">=" || op == ">" || op == "gte" || op == "gt") {
                        minRating = value.toIntOrNull()?.coerceIn(0, 5) ?: minRating
                    }
                    "year" -> when (op) {
                        ">=", ">", "gte", "gt" -> yearFrom = value.toIntOrNull() ?: yearFrom
                        "<=", "<", "lte", "lt" -> yearTo = value.toIntOrNull() ?: yearTo
                    }
                    "duration_ms", "durationms" -> if (op == "<=" || op == "<" || op == "lte" || op == "lt") {
                        maxDurationMs = value.toLongOrNull() ?: maxDurationMs
                    }
                    "duration", "duration_secs" -> if (op == "<=" || op == "<" || op == "lte" || op == "lt") {
                        maxDurationMs = value.toLongOrNull()?.coerceAtLeast(0L)?.times(1000L)
                            ?: maxDurationMs
                    }
                }
            }
        }
        val rules = AutoPlaylistRules(
            artistContains = artist,
            albumContains = album,
            genreContains = genre,
            titleContains = title,
            minRating = minRating,
            yearFrom = yearFrom,
            yearTo = yearTo,
            maxDurationMs = maxDurationMs,
            limit = ruleSet?.limit?.coerceAtLeast(0) ?: 0,
            shuffle = ruleSet?.shuffle ?: false,
        )
        return AutoPlaylist(id = "", name = sgpl.name, rules = rules)
    }

    private fun isContainsOp(op: String): Boolean = op == "contains" || op == ":" || op == "eq" || op == "="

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

    private fun prefs(context: Context): SharedPreferences =
        context.getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE)
}
