package com.soundgiraffe.app.data

import android.content.Context
import android.content.SharedPreferences
import org.json.JSONArray
import org.json.JSONObject
import java.util.Locale

data class PartyConfig(
    val enabled: Boolean = false,
    val minRating: Int = 0,
    val maxRepeatArtistGap: Int = 3,
    val genreVariety: Boolean = true,
    val preferLessPlayed: Boolean = true,
    val avoidRecentMs: Long = 120_000L,
    val historyLimit: Int = 50,
)

data class PartyState(
    var history: List<String> = emptyList(),
    var playedAt: Map<String, Long> = emptyMap(),
)

/** Desktop-compatible intelligent continuous playback ("party mode"). */
object PartyEngine {
    const val PREFS_NAME = "soundgiraffe"
    const val KEY_PARTY_STATE = "party_state"

    private const val RATING_WEIGHT = 10.0
    private const val PLAY_BALANCE_WEIGHT = 12.0
    private const val RECENCY_WEIGHT = 25.0
    private const val ARTIST_REPEAT_WEIGHT = 30.0
    private const val GENRE_VARIETY_BONUS = 5.0
    private const val GENRE_REPEAT_PENALTY = 10.0
    private const val GENRE_HISTORY_WINDOW = 2
    private const val HARD_HISTORY_CAP = 4096

    fun load(context: Context): PartyState =
        decode(prefs(context).getString(KEY_PARTY_STATE, null))

    fun save(context: Context, state: PartyState) {
        prefs(context).edit()
            .putString(KEY_PARTY_STATE, encode(state))
            .apply()
    }

    fun loadState(context: Context): PartyState = load(context)

    fun saveState(context: Context, state: PartyState) = save(context, state)

    fun clear(context: Context) {
        prefs(context).edit().remove(KEY_PARTY_STATE).apply()
    }

    fun encode(state: PartyState): String {
        val history = JSONArray()
        for (id in state.history) history.put(id)
        val played = JSONObject()
        for ((id, timestamp) in state.playedAt) played.put(id, timestamp)
        return JSONObject()
            .put("history", history)
            .put("played_at", played)
            .toString()
    }

    fun decode(raw: String?): PartyState {
        if (raw.isNullOrBlank()) return PartyState()
        val obj = runCatching { JSONObject(raw) }.getOrNull() ?: return PartyState()
        val history = ArrayList<String>()
        obj.optJSONArray("history")?.let { array ->
            for (i in 0 until array.length()) {
                if (array.isNull(i)) continue
                val value = array.opt(i)
                if (value is String) history += value
            }
        }
        val playedAt = LinkedHashMap<String, Long>()
        val playedObj = obj.optJSONObject("played_at") ?: obj.optJSONObject("playedAt")
        playedObj?.let { map ->
            val keys = map.keys()
            while (keys.hasNext()) {
                val key = keys.next()
                val value = map.optLong(key, Long.MIN_VALUE)
                if (value >= 0L) playedAt[key] = value
            }
        }
        return PartyState(history = history, playedAt = playedAt)
    }

    fun recordPlay(state: PartyState, trackId: String, nowMs: Long): PartyState {
        val combined = ArrayList<String>(state.history.size + 1)
        combined.addAll(state.history)
        combined.add(trackId)
        val history = if (combined.size > HARD_HISTORY_CAP) {
            combined.subList(combined.size - HARD_HISTORY_CAP, combined.size).toList()
        } else {
            combined
        }
        val retained = history.toHashSet()
        val playedAt = LinkedHashMap<String, Long>()
        for ((id, timestamp) in state.playedAt) {
            if (id in retained) playedAt[id] = timestamp
        }
        playedAt[trackId] = nowMs
        return PartyState(history = history, playedAt = playedAt)
    }

    fun scoreTrack(
        track: Track,
        state: PartyState,
        cfg: PartyConfig,
        nowMs: Long,
    ): Float {
        val history = prunedHistory(state.history, cfg.historyLimit)
        val historyPlays = history.count { it == track.id }.toLong()
        val lastPlay = state.playedAt[track.id]?.takeIf { it > 0L }
        val mood = moodFor(history, nowMs)
        return scoreValue(
            track = track,
            historyPlays = historyPlays,
            lastPlay = lastPlay,
            recentArtists = emptyList(),
            recentGenres = emptyList(),
            cfg = cfg,
            nowMs = nowMs,
            mood = mood,
        ).toFloat()
    }

    fun nextTrack(
        tracks: List<Track>,
        state: PartyState,
        cfg: PartyConfig,
        nowMs: Long,
    ): Track? {
        pruneState(state, cfg.historyLimit)
        if (tracks.isEmpty()) return null
        val candidates = dedupeById(tracks)
        if (!cfg.enabled) return tracks.first()

        val byId = HashMap<String, Track>(candidates.size)
        for (track in candidates) byId[track.id] = track

        val eligible = candidates.filter { it.rating >= cfg.minRating }
        val pool = if (eligible.isEmpty()) candidates else eligible

        val historyPlays = HashMap<String, Long>()
        for (id in state.history) {
            historyPlays[id] = (historyPlays[id] ?: 0L) + 1L
        }
        val recentArtists = recentArtistsFor(state.history, byId, cfg.maxRepeatArtistGap)
        val recentGenres = recentGenresFor(state.history, byId, GENRE_HISTORY_WINDOW)
        val mood = moodFor(state.history, nowMs)

        var best: Track? = null
        var bestScore = Double.NEGATIVE_INFINITY
        var bestId = ""
        for (track in pool) {
            val score = scoreValue(
                track = track,
                historyPlays = historyPlays[track.id] ?: 0L,
                lastPlay = state.playedAt[track.id]?.takeIf { it > 0L },
                recentArtists = recentArtists,
                recentGenres = recentGenres,
                cfg = cfg,
                nowMs = nowMs,
                mood = mood,
            )
            if (best == null || score > bestScore || (score == bestScore && track.id < bestId)) {
                best = track
                bestScore = score
                bestId = track.id
            }
        }
        return best
    }

    fun prefillQueue(
        tracks: List<Track>,
        state: PartyState,
        cfg: PartyConfig,
        nowMs: Long,
        count: Int,
    ): List<Track> {
        if (count <= 0 || tracks.isEmpty()) return emptyList()
        val remaining = dedupeById(tracks).toMutableList()
        val priorHistory = state.history.toSet()
        val picked = ArrayList<Track>(minOf(count, remaining.size))
        for (i in 0 until count) {
            if (remaining.isEmpty()) break
            val fresh = remaining.filter { it.id !in priorHistory }
            val pool = if (fresh.isEmpty()) remaining else fresh
            val pick = nextTrack(pool, state, cfg, nowMs) ?: break
            remaining.removeAll { it.id == pick.id }
            val updated = recordPlay(state, pick.id, nowMs)
            state.history = updated.history
            state.playedAt = updated.playedAt
            picked += pick
        }
        pruneState(state, cfg.historyLimit)
        return picked
    }

    private fun scoreValue(
        track: Track,
        historyPlays: Long,
        lastPlay: Long?,
        recentArtists: List<String>,
        recentGenres: List<String>,
        cfg: PartyConfig,
        nowMs: Long,
        mood: Double,
    ): Double {
        var score = track.rating.coerceAtMost(5).toDouble() * (RATING_WEIGHT + mood * 0.2)

        if (cfg.preferLessPlayed) {
            val plays = track.playCount.coerceAtLeast(0).toLong() + historyPlays
            score += (PLAY_BALANCE_WEIGHT + mood * 0.4) / (1.0 + plays.toDouble())
        }

        if (cfg.avoidRecentMs > 0L && lastPlay != null) {
            val elapsed = if (nowMs > lastPlay) nowMs - lastPlay else 0L
            if (elapsed < cfg.avoidRecentMs) {
                val proximity = 1.0 - elapsed.toDouble() / cfg.avoidRecentMs.toDouble()
                score -= (RECENCY_WEIGHT + mood * 2.0) * proximity
            }
        }

        if (cfg.maxRepeatArtistGap > 0) {
            val artist = normalize(track.artist)
            if (artist.isNotEmpty()) {
                val position = recentArtists.indexOf(artist)
                if (position >= 0) {
                    val decay = 1.0 - position.toDouble() / recentArtists.size.toDouble()
                    score -= (ARTIST_REPEAT_WEIGHT + mood * 2.0) * maxOf(decay, 0.2)
                }
            }
        }

        if (cfg.genreVariety && recentGenres.isNotEmpty()) {
            val genre = normalize(track.genre)
            if (genre.isNotEmpty()) {
                if (recentGenres.any { it == genre }) {
                    score -= GENRE_REPEAT_PENALTY
                } else {
                    score += GENRE_VARIETY_BONUS + mood
                }
            }
        }
        return score
    }

    private fun recentArtistsFor(
        history: List<String>,
        byId: Map<String, Track>,
        gap: Int,
    ): List<String> = recentValues(history, gap, byId) { track -> track.artist }

    private fun recentGenresFor(
        history: List<String>,
        byId: Map<String, Track>,
        window: Int,
    ): List<String> = recentValues(history, window, byId) { track -> track.genre }

    private inline fun recentValues(
        history: List<String>,
        count: Int,
        byId: Map<String, Track>,
        value: (Track) -> String,
    ): List<String> {
        if (count <= 0 || history.isEmpty()) return emptyList()
        val result = ArrayList<String>(minOf(count, history.size))
        val start = (history.size - count).coerceAtLeast(0)
        for (index in history.size - 1 downTo start) {
            val track = byId[history[index]] ?: continue
            val normalized = normalize(value(track))
            if (normalized.isNotEmpty()) result += normalized
        }
        return result
    }

    private fun pruneState(state: PartyState, limit: Int) {
        val bounded = prunedHistory(state.history, limit)
        if (bounded !== state.history) {
            state.history = bounded
        }
        val retained = state.history.toHashSet()
        if (state.playedAt.keys.any { it !in retained }) {
            val filtered = LinkedHashMap<String, Long>()
            for ((id, timestamp) in state.playedAt) {
                if (id in retained) filtered[id] = timestamp
            }
            state.playedAt = filtered
        }
    }

    private fun prunedHistory(history: List<String>, limit: Int): List<String> {
        val safeLimit = limit.coerceAtLeast(0)
        if (history.size <= safeLimit) return history
        if (safeLimit == 0) return emptyList()
        return history.takeLast(safeLimit)
    }

    private fun dedupeById(tracks: List<Track>): List<Track> {
        val seen = HashSet<String>(tracks.size)
        val result = ArrayList<Track>(tracks.size)
        for (track in tracks) {
            if (seen.add(track.id)) result += track
        }
        return result
    }

    private fun normalize(value: String): String = value.trim().lowercase(Locale.ROOT)

    private fun moodFor(history: List<String>, nowMs: Long): Double {
        val seed = mixSeed(nowMs, historyHash(history))
        val bits = seed ushr 11
        return bits.toDouble() / (1L shl 53).toDouble()
    }

    private fun historyHash(history: List<String>): Long {
        val offset = 0xcbf29ce484222325uL.toLong()
        val prime = 0x00000100000001b3L
        var hash = offset
        for (id in history) {
            for (byte in id.toByteArray(Charsets.UTF_8)) {
                hash = hash xor (byte.toLong() and 0xffL)
                hash *= prime
            }
            hash = hash xor 0xffL
            hash *= prime
        }
        return hash
    }

    private fun mixSeed(nowMs: Long, historyHash: Long): Long {
        var x = nowMs xor (historyHash * 0x9e3779b97f4a7c15uL.toLong())
        x = (x xor (x ushr 30)) * 0xbf58476d1ce4e5b9uL.toLong()
        x = (x xor (x ushr 27)) * 0x94d049bb133111ebuL.toLong()
        return x xor (x ushr 31)
    }

    private fun prefs(context: Context): SharedPreferences =
        context.getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE)
}
