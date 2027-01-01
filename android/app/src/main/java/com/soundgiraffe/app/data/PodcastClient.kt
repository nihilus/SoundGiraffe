package com.soundgiraffe.app.data

import android.content.Context
import android.content.SharedPreferences
import org.json.JSONArray
import java.io.ByteArrayOutputStream
import java.io.File
import java.io.FileOutputStream
import java.io.IOException
import java.io.InputStream
import java.net.HttpURLConnection
import java.net.URL
import java.nio.charset.StandardCharsets
import java.security.MessageDigest

private const val MAX_FEED_BYTES = 4 * 1024 * 1024
private const val MAX_EPISODE_BYTES = 128L * 1024 * 1024
private const val EPISODE_CACHE_DIR = "podcasts"
private const val READ_BUFFER_BYTES = 8 * 1024
private const val DOWNLOAD_BUFFER_BYTES = 16 * 1024
private const val USER_AGENT = "SoundGiraffe/0.1"
private const val MAX_FEEDS = 100
private const val PREFS_NAME = "soundgiraffe"
private const val KEY_PODCAST_FEEDS = "podcast_feeds"
private const val KEY_LAST_REFRESH_PREFIX = "podcast_last_refresh:"
private const val KEY_PODCAST_LISTENED_PREFIX = "podcast_listened:"
private const val DEFAULT_REFRESH_INTERVAL_MS = 6L * 60L * 60L * 1000L
private const val EPISODE_CONNECT_TIMEOUT_MS = 15_000
private const val EPISODE_READ_TIMEOUT_MS = 30_000
private const val HEX_DIGITS = "0123456789abcdef"

data class PodcastEpisode(
    val title: String,
    val url: String,
    val published: String = "",
    val description: String = "",
    val durationMs: Long = 0L,
)

data class PodcastFeed(
    val title: String,
    val url: String,
    val episodes: List<PodcastEpisode>,
)

/**
 * Podcast RSS fetching and lightweight XML parsing, mirroring the desktop
 * `src/podcasts.rs` implementation without external XML dependencies.
 */
object PodcastClient {
    /**
     * Parse an RSS/XML document into a [PodcastFeed]. Malformed markup is
     * ignored rather than throwing; [feedUrl] is used when the channel has no
     * link element.
     */
    fun parseFeed(xml: String, feedUrl: String = ""): PodcastFeed {
        val source = xml.trimStart('\uFEFF')
        var feedTitle = ""
        var feedLink = ""
        val episodes = mutableListOf<PodcastEpisode>()
        var item: EpisodeBuilder? = null
        var field: Field? = null
        val text = StringBuilder()
        var pos = 0

        while (pos < source.length) {
            val lt = source.indexOf('<', pos)
            if (lt < 0) {
                appendText(text, field, source.substring(pos))
                break
            }
            appendText(text, field, source.substring(pos, lt))
            if (source.startsWith("<![CDATA[", lt)) {
                val end = source.indexOf("]]>", lt + 9)
                if (end < 0) break
                if (field != null) text.append(source, lt + 9, end)
                pos = end + 3
                continue
            }
            if (source.startsWith("<!--", lt)) {
                val end = source.indexOf("-->", lt + 4)
                if (end < 0) break
                pos = end + 3
                continue
            }
            val gt = source.indexOf('>', lt + 1)
            if (gt < 0) break
            val raw = source.substring(lt + 1, gt)
            pos = gt + 1
            if (raw.startsWith("?") || raw.startsWith("!")) continue

            val closing = raw.startsWith("/")
            val content = if (closing) raw.substring(1) else raw
            val nameEnd = content.indexOfFirst { it.isWhitespace() || it == '/' }
                .let { if (it < 0) content.length else it }
            val name = asciiLower(content.substring(0, nameEnd))
            if (name.isEmpty()) continue

            if (name == "item") {
                if (closing) {
                    item?.let { ep ->
                        if (ep.title.isNotEmpty() || ep.url.isNotEmpty()) episodes += ep.build()
                    }
                    item = null
                } else {
                    item?.let { previous ->
                        if (previous.title.isNotEmpty() || previous.url.isNotEmpty()) {
                            episodes += previous.build()
                        }
                    }
                    item = EpisodeBuilder()
                }
                field = null
                text.setLength(0)
                continue
            }

            val current = item
            if (current != null) {
                if (!closing) {
                    if (name == "enclosure" || name == "media:content") {
                        if (current.url.isEmpty()) {
                            attrValue(content, "url")?.let { current.url = xmlUnescape(it).trim() }
                        }
                        continue
                    }
                    field = when (name) {
                        "title" -> Field.TITLE
                        "description", "summary", "itunes:summary" -> Field.DESCRIPTION
                        "pubdate", "dc:date" -> Field.PUB_DATE
                        "itunes:duration", "duration" -> Field.DURATION
                        "link" -> Field.LINK
                        "guid" -> Field.GUID
                        else -> null
                    }
                    text.setLength(0)
                } else {
                    val active = field
                    field = null
                    if (active != null) {
                        val value = text.toString().trim()
                        when (active) {
                            Field.TITLE -> current.title = value
                            Field.DESCRIPTION -> current.description = value
                            Field.PUB_DATE -> current.published = value
                            Field.DURATION -> current.durationMs = parseDurationMs(value)
                            Field.LINK -> if (current.url.isEmpty()) current.url = value
                            Field.GUID -> if (current.url.isEmpty() &&
                                (value.startsWith("http://") || value.startsWith("https://"))
                            ) {
                                current.url = value
                            }
                        }
                        text.setLength(0)
                    }
                }
            } else if (!closing) {
                field = when {
                    name == "title" && feedTitle.isEmpty() -> Field.TITLE
                    name == "link" && feedLink.isEmpty() -> Field.LINK
                    else -> null
                }
                text.setLength(0)
            } else {
                val active = field
                field = null
                if (active != null) {
                    val value = text.toString().trim()
                    when (active) {
                        Field.TITLE -> feedTitle = value
                        Field.LINK -> feedLink = value
                        else -> {}
                    }
                    text.setLength(0)
                }
            }
        }

        item?.let { ep ->
            if (ep.title.isNotEmpty() || ep.url.isNotEmpty()) episodes += ep.build()
        }
        val url = if (feedLink.isNotEmpty()) feedLink else feedUrl.trim()
        return PodcastFeed(title = feedTitle, url = url, episodes = episodes)
    }

    /**
     * Fetch and parse an RSS podcast feed, bounded to 4 MiB.
     *
     * @throws IOException on network failure, non-2xx HTTP status or oversized response.
     */
    fun fetchFeed(url: String, timeoutMs: Int = 15_000): PodcastFeed {
        val feedUrl = url.trim()
        val timeout = timeoutMs.coerceAtLeast(1)
        val conn = URL(feedUrl).openConnection() as HttpURLConnection
        try {
            conn.connectTimeout = timeout
            conn.readTimeout = timeout
            conn.instanceFollowRedirects = true
            conn.setRequestProperty("User-Agent", USER_AGENT)
            conn.setRequestProperty(
                "Accept",
                "application/rss+xml, application/atom+xml, application/xml, text/xml, */*",
            )
            val status = conn.responseCode
            if (status !in 200..299) {
                throw IOException("Podcast feed HTTP $status for $feedUrl")
            }
            val bytes = readBounded(conn.inputStream, MAX_FEED_BYTES)
            return parseFeed(String(bytes, StandardCharsets.UTF_8), feedUrl)
        } finally {
            conn.disconnect()
        }
    }

    /** Parse `seconds`, `MM:SS` or `HH:MM:SS`; blank or invalid input yields 0. */
    fun parseDurationMs(raw: String): Long {
        val trimmed = raw.trim()
        if (trimmed.isEmpty()) return 0L
        val parts = trimmed.split(':')
        val seconds = when (parts.size) {
            1 -> parts[0].toDoubleOrNull() ?: 0.0
            2 -> (parts[0].toDoubleOrNull() ?: 0.0) * 60.0 +
                (parts[1].toDoubleOrNull() ?: 0.0)
            3 -> (parts[0].toDoubleOrNull() ?: 0.0) * 3600.0 +
                (parts[1].toDoubleOrNull() ?: 0.0) * 60.0 +
                (parts[2].toDoubleOrNull() ?: 0.0)
            else -> 0.0
        }
        if (!seconds.isFinite() || seconds <= 0.0) return 0L
        return (seconds * 1000.0).coerceAtMost(Long.MAX_VALUE.toDouble()).toLong()
    }

    fun markEpisodeListened(context: Context, url: String, listened: Boolean) {
        PodcastStore.markEpisodeListened(context, url, listened)
    }

    fun isEpisodeListened(context: Context, url: String): Boolean =
        PodcastStore.isEpisodeListened(context, url)

    fun shouldAutoRefresh(
        context: Context,
        url: String,
        nowMs: Long,
        intervalMs: Long = DEFAULT_REFRESH_INTERVAL_MS,
    ): Boolean = PodcastStore.shouldAutoRefresh(context, url, nowMs, intervalMs)

    fun isRefreshDue(
        lastRefreshMs: Long,
        nowMs: Long,
        intervalMs: Long = DEFAULT_REFRESH_INTERVAL_MS,
    ): Boolean = PodcastStore.isRefreshDue(lastRefreshMs, nowMs, intervalMs)

    /** Returns an already downloaded episode file when present and within the cache bound. */
    fun cachedEpisodeFile(context: Context, episode: PodcastEpisode): File? =
        cachedEpisodeFile(context, episode.url)

    fun cachedEpisodeFile(context: Context, url: String): File? {
        val trimmed = url.trim()
        if (trimmed.isEmpty()) return null
        val file = episodeCacheFile(context, trimmed)
        if (!file.isFile) return null
        val size = file.length()
        if (size <= 0L || size > MAX_EPISODE_BYTES) return null
        return file
    }

    fun downloadedEpisodeFile(context: Context, episode: PodcastEpisode): File? =
        cachedEpisodeFile(context, episode)

    fun downloadedEpisodeFile(context: Context, url: String): File? =
        cachedEpisodeFile(context, url)

    /**
     * Downloads [episode] into `filesDir/podcasts`, bounded to 128 MiB per file
     * and 128 MiB for the cache. Returns the cached file, or null on failure.
     */
    fun downloadEpisode(context: Context, episode: PodcastEpisode): File? =
        downloadEpisode(context, episode.url)

    fun downloadEpisode(context: Context, url: String): File? {
        val trimmed = url.trim()
        if (!trimmed.startsWith("http://") && !trimmed.startsWith("https://")) return null
        val existing = cachedEpisodeFile(context, trimmed)
        if (existing != null) {
            existing.setLastModified(System.currentTimeMillis())
            return existing
        }
        val dir = File(context.filesDir, EPISODE_CACHE_DIR)
        val dest = episodeCacheFile(context, trimmed)
        if (dest.exists() && !dest.delete()) return null
        val temp = File(dir, dest.name + ".part")
        if (temp.exists()) temp.delete()
        var connection: HttpURLConnection? = null
        try {
            if (!dir.exists() && !dir.mkdirs()) return null
            val conn = URL(trimmed).openConnection() as HttpURLConnection
            connection = conn
            conn.connectTimeout = EPISODE_CONNECT_TIMEOUT_MS
            conn.readTimeout = EPISODE_READ_TIMEOUT_MS
            conn.instanceFollowRedirects = true
            conn.setRequestProperty("User-Agent", USER_AGENT)
            val status = conn.responseCode
            if (status !in 200..299) return null
            val contentLength = conn.contentLengthLong
            if (contentLength > MAX_EPISODE_BYTES) return null
            var total = 0L
            var oversized = false
            conn.inputStream.use { input ->
                FileOutputStream(temp).use { output ->
                    val buffer = ByteArray(DOWNLOAD_BUFFER_BYTES)
                    while (true) {
                        val read = input.read(buffer)
                        if (read < 0) break
                        total += read
                        if (total > MAX_EPISODE_BYTES) {
                            oversized = true
                            break
                        }
                        output.write(buffer, 0, read)
                    }
                    output.flush()
                }
            }
            if (oversized || total <= 0L) {
                temp.delete()
                return null
            }
            if (!temp.renameTo(dest)) {
                temp.delete()
                return null
            }
            pruneEpisodeCache(context, dest)
            return dest
        } catch (_: Exception) {
            temp.delete()
            return null
        } finally {
            connection?.disconnect()
        }
    }

    private fun episodeCacheFile(context: Context, url: String): File =
        File(File(context.filesDir, EPISODE_CACHE_DIR), "${sha256Hex(url)}.${episodeExtension(url)}")

    private fun episodeExtension(url: String): String {
        val path = url.substringBefore('?').substringBefore('#').substringAfterLast('/')
        val extension = path.substringAfterLast('.', "").lowercase()
        return if (extension.length in 1..8 && extension.all { it.isLetterOrDigit() }) {
            extension
        } else {
            "audio"
        }
    }

    private fun pruneEpisodeCache(context: Context, keep: File) {
        val files = File(context.filesDir, EPISODE_CACHE_DIR)
            .listFiles()
            ?.filter {
                it.isFile && it.name != keep.name && !it.name.endsWith(".part")
            }
            ?: return
        var used = keep.length()
        for (file in files.sortedByDescending { it.lastModified() }) {
            if (used + file.length() > MAX_EPISODE_BYTES) {
                file.delete()
            } else {
                used += file.length()
            }
        }
    }

    private fun sha256Hex(text: String): String {
        val digest = MessageDigest.getInstance("SHA-256")
            .digest(text.toByteArray(StandardCharsets.UTF_8))
        val out = StringBuilder(digest.size * 2)
        for (byte in digest) {
            val value = byte.toInt() and 0xff
            out.append(HEX_DIGITS[value ushr 4])
            out.append(HEX_DIGITS[value and 0x0f])
        }
        return out.toString()
    }

    /** Decode named XML entities and decimal/hex numeric character references. */
    fun xmlUnescape(text: String): String {
        if (!text.contains('&')) return text
        val out = StringBuilder(text.length)
        var pos = 0
        while (pos < text.length) {
            val amp = text.indexOf('&', pos)
            if (amp < 0) {
                out.append(text, pos, text.length)
                break
            }
            out.append(text, pos, amp)
            val semi = text.indexOf(';', amp + 1)
            if (semi < 0) {
                out.append('&')
                pos = amp + 1
                continue
            }
            val entity = text.substring(amp + 1, semi)
            if (entity.length > 10 || entity.any { it == '&' || it == '<' || it == ' ' || it == '\t' || it == '\n' || it == '\r' }) {
                out.append('&')
                pos = amp + 1
                continue
            }
            val replacement = when (entity) {
                "amp" -> "&"
                "lt" -> "<"
                "gt" -> ">"
                "quot" -> "\""
                "apos" -> "'"
                "nbsp" -> "\u00A0"
                else -> decodeNumericEntity(entity)
            }
            if (replacement != null) {
                out.append(replacement)
            } else {
                out.append(text, amp, semi + 1)
            }
            pos = semi + 1
        }
        return out.toString()
    }
}

/** SharedPreferences-backed subscribed podcast feed list and refresh timestamps. */
object PodcastStore {
    private fun prefs(context: Context): SharedPreferences =
        context.getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE)

    fun loadFeedUrls(context: Context): List<String> {
        val raw = prefs(context).getString(KEY_PODCAST_FEEDS, null) ?: return emptyList()
        val array = runCatching { JSONArray(raw) }.getOrNull() ?: return emptyList()
        val urls = mutableListOf<String>()
        for (i in 0 until array.length()) {
            val url = array.optString(i, "").trim()
            if (url.isNotEmpty() && url !in urls) urls += url
        }
        return urls
    }

    fun saveFeedUrls(context: Context, urls: List<String>) {
        val cleaned = mutableListOf<String>()
        for (url in urls) {
            val trimmed = url.trim()
            if (trimmed.isEmpty() || trimmed in cleaned) continue
            cleaned += trimmed
            if (cleaned.size >= MAX_FEEDS) break
        }
        val array = JSONArray()
        cleaned.forEach { array.put(it) }
        prefs(context).edit().putString(KEY_PODCAST_FEEDS, array.toString()).apply()
    }

    /** Adds [url] unless blank, already subscribed or the 100-feed cap is reached. */
    fun addFeedUrl(context: Context, url: String): Boolean {
        val trimmed = url.trim()
        if (trimmed.isEmpty()) return false
        val current = loadFeedUrls(context)
        if (trimmed in current || current.size >= MAX_FEEDS) return false
        saveFeedUrls(context, current + trimmed)
        return true
    }

    /** Removes [url]; returns true when it was subscribed. */
    fun removeFeedUrl(context: Context, url: String): Boolean {
        val trimmed = url.trim()
        val current = loadFeedUrls(context)
        val updated = current.filterNot { it == trimmed }
        if (updated.size == current.size) return false
        saveFeedUrls(context, updated)
        return true
    }

    fun setLastRefresh(context: Context, url: String, epochMs: Long) {
        val key = url.trim()
        if (key.isEmpty()) return
        prefs(context).edit().putLong(KEY_LAST_REFRESH_PREFIX + key, epochMs).apply()
    }

    fun lastRefresh(context: Context, url: String): Long {
        val key = url.trim()
        if (key.isEmpty()) return 0L
        return prefs(context).getLong(KEY_LAST_REFRESH_PREFIX + key, 0L)
    }

    fun markEpisodeListened(context: Context, url: String, listened: Boolean) {
        val key = url.trim()
        if (key.isEmpty()) return
        prefs(context).edit()
            .putBoolean(KEY_PODCAST_LISTENED_PREFIX + key, listened)
            .apply()
    }

    fun isEpisodeListened(context: Context, url: String): Boolean {
        val key = url.trim()
        if (key.isEmpty()) return false
        return prefs(context).getBoolean(KEY_PODCAST_LISTENED_PREFIX + key, false)
    }

    fun isRefreshDue(
        lastRefreshMs: Long,
        nowMs: Long,
        intervalMs: Long = DEFAULT_REFRESH_INTERVAL_MS,
    ): Boolean {
        if (lastRefreshMs <= 0L) return true
        val interval = intervalMs.coerceAtLeast(0L)
        val elapsed = nowMs - lastRefreshMs
        if (elapsed < 0L) return false
        return elapsed >= interval
    }

    fun shouldAutoRefresh(
        context: Context,
        url: String,
        nowMs: Long,
        intervalMs: Long = DEFAULT_REFRESH_INTERVAL_MS,
    ): Boolean = isRefreshDue(lastRefresh(context, url), nowMs, intervalMs)
}

private enum class Field {
    TITLE,
    DESCRIPTION,
    PUB_DATE,
    DURATION,
    LINK,
    GUID,
}

private class EpisodeBuilder {
    var title: String = ""
    var url: String = ""
    var published: String = ""
    var description: String = ""
    var durationMs: Long = 0L

    fun build(): PodcastEpisode = PodcastEpisode(
        title = title,
        url = url,
        published = published,
        description = description,
        durationMs = durationMs,
    )
}

private fun appendText(text: StringBuilder, field: Field?, chunk: String) {
    if (field != null) text.append(PodcastClient.xmlUnescape(chunk))
}

private fun readBounded(stream: InputStream, maxBytes: Int): ByteArray =
    stream.use { input ->
        val out = ByteArrayOutputStream()
        val buffer = ByteArray(READ_BUFFER_BYTES)
        while (true) {
            val n = input.read(buffer)
            if (n < 0) break
            if (out.size() + n > maxBytes) {
                throw IOException("Podcast feed exceeds $maxBytes bytes")
            }
            out.write(buffer, 0, n)
        }
        out.toByteArray()
    }

private fun attrValue(tag: String, wanted: String): String? {
    val lowerTag = asciiLower(tag)
    val lowerWanted = asciiLower(wanted)
    var from = 0
    while (from <= lowerTag.length - lowerWanted.length) {
        val start = lowerTag.indexOf(lowerWanted, from)
        if (start < 0) return null
        val beforeOk = start == 0 || tag[start - 1].isWhitespace() || tag[start - 1] == '/'
        val after = start + lowerWanted.length
        val boundaryOk = after >= lowerTag.length ||
            lowerTag[after].isWhitespace() || lowerTag[after] == '=' || lowerTag[after] == '/'
        if (beforeOk && boundaryOk) {
            val value = tag.substring(after).trimStart()
            if (value.startsWith("=")) {
                val rest = value.substring(1).trimStart()
                if (rest.isNotEmpty() && (rest[0] == '"' || rest[0] == '\'')) {
                    val quote = rest[0]
                    val end = rest.indexOf(quote, 1)
                    if (end < 0) return null
                    return rest.substring(1, end)
                }
                val end = rest.indexOfFirst { it.isWhitespace() || it == '/' }
                    .let { if (it < 0) rest.length else it }
                return rest.substring(0, end)
            }
        }
        from = start + lowerWanted.length
    }
    return null
}

private fun asciiLower(text: String): String {
    val chars = CharArray(text.length) { i ->
        val c = text[i]
        if (c in 'A'..'Z') c + ('a' - 'A') else c
    }
    return String(chars)
}

private fun decodeNumericEntity(entity: String): String? {
    if (!entity.startsWith("#")) return null
    val body = entity.substring(1)
    val value: Long = when {
        body.startsWith("x") || body.startsWith("X") -> body.substring(1).toLongOrNull(16)
        else -> body.toLongOrNull(10)
    } ?: return null
    if (value < 0 || value > 0x10FFFF || value in 0xD800..0xDFFF) return null
    return String(Character.toChars(value.toInt()))
}
