package com.soundgiraffe.app.data

import org.json.JSONObject
import java.io.File
import java.util.Locale

private const val MAX_RESULT_LINES = 100
private const val MAX_TOP_RATED = 10
private const val MAX_TOP_ARTISTS = 5
private const val MAX_RENAME_EXAMPLES = 5
private const val MAX_AUTO_TAG_EXAMPLES = 5
private const val DEFAULT_RENAME_PATTERN = "<Artist>/<Album>/<Track> - <Title>"

data class PluginManifest(
    val name: String,
    val version: String,
    val kind: String,
    val action: String,
    val value: String,
    val enabled: Boolean,
)

data class PluginResult(
    val plugin: String,
    val lines: List<String>,
    val error: String? = null,
)

object PluginEngine {
    fun parseManifest(text: String): Map<String, String> {
        val out = LinkedHashMap<String, String>()
        for (rawLine in text.removePrefix("\uFEFF").lineSequence()) {
            val line = rawLine.trim()
            if (line.isEmpty() || line.startsWith("#")) continue
            val separator = line.indexOf('=')
            if (separator < 0) continue
            val key = line.substring(0, separator).trim()
            if (key.isEmpty()) continue
            out[key] = line.substring(separator + 1).trim()
        }
        return out
    }

    fun loadManifests(dir: File): List<PluginManifest> {
        return try {
            if (!dir.isDirectory) return emptyList()
            val files = dir.listFiles { file ->
                file.isFile && file.extension == "sgplugin"
            } ?: return emptyList()
            files.sortedBy { it.name }.mapNotNull { file ->
                try {
                    manifestFromMap(parseManifest(file.readText(Charsets.UTF_8)))
                } catch (_: Exception) {
                    null
                }
            }
        } catch (_: Exception) {
            emptyList()
        }
    }

    fun builtins(): List<PluginManifest> = listOf(
        PluginManifest("Top Rated Report", "1", "builtin", "top-rated", "", true),
        PluginManifest("Auto-Tag Preview", "1", "builtin", "auto-tag", "", true),
        PluginManifest("Library Summary", "1", "builtin", "summary", "", true),
        PluginManifest("Duplicate Report", "1", "builtin", "duplicates", "", true),
    )

    fun run(
        manifest: PluginManifest,
        tracks: List<Track>,
        duplicates: List<List<String>> = emptyList(),
    ): PluginResult {
        return try {
            when (manifest.kind.trim().lowercase(Locale.ROOT)) {
                "native" -> PluginResult(
                    plugin = manifest.name,
                    lines = emptyList(),
                    error = "native plugins are not supported on Android",
                )
                "declarative", "builtin" -> {
                    val lines = runAction(manifest, tracks, duplicates)
                    if (lines == null) {
                        PluginResult(
                            plugin = manifest.name,
                            lines = emptyList(),
                            error = "unknown declarative action '${manifest.action}'",
                        )
                    } else {
                        PluginResult(
                            plugin = manifest.name,
                            lines = lines.take(MAX_RESULT_LINES),
                        )
                    }
                }
                else -> PluginResult(
                    plugin = manifest.name,
                    lines = emptyList(),
                    error = "unsupported plugin kind '${manifest.kind}'",
                )
            }
        } catch (e: Throwable) {
            PluginResult(
                plugin = manifest.name,
                lines = emptyList(),
                error = e.message?.takeIf { it.isNotBlank() } ?: "plugin failed",
            )
        }
    }

    fun runAll(manifests: List<PluginManifest>, tracks: List<Track>): List<PluginResult> =
        manifests.filter { it.enabled }.map { run(it, tracks) }

    private fun manifestFromMap(map: Map<String, String>): PluginManifest {
        val name = map["name"]?.takeIf { it.isNotBlank() } ?: "unnamed"
        val kind = map["kind"].orEmpty().trim().lowercase(Locale.ROOT)
        val parsedEnabled = map["enabled"]?.let { it != "0" && it != "false" } ?: true
        val runnableKind = kind == "declarative" || kind == "builtin"
        return PluginManifest(
            name = name,
            version = map["version"].orEmpty(),
            kind = kind,
            action = map["action"].orEmpty(),
            value = map["value"].orEmpty(),
            enabled = parsedEnabled && runnableKind,
        )
    }

    private fun runAction(
        manifest: PluginManifest,
        tracks: List<Track>,
        duplicates: List<List<String>>,
    ): List<String>? = when (manifest.action.trim().lowercase(Locale.ROOT)) {
        "filter" -> runFilter(manifest, tracks)
        "summary" -> runSummary(manifest, tracks)
        "rename-pattern" -> runRenamePattern(manifest, tracks)
        "stats-json" -> runStatsJson(manifest, tracks)
        "cover-check" -> runCoverCheck(manifest, tracks)
        "top-rated" -> runTopRated(tracks)
        "auto-tag" -> runAutoTag(tracks)
        "duplicates" -> runDuplicates(duplicates)
        else -> null
    }

    private fun runFilter(manifest: PluginManifest, tracks: List<Track>): List<String> {
        val needle = manifest.value.trim().lowercase(Locale.ROOT)
        val count = tracks.count { track ->
            needle.isEmpty() || listOf(
                track.title,
                track.artist,
                track.album,
                track.genre,
                track.path,
            ).any { it.lowercase(Locale.ROOT).contains(needle) }
        }
        return listOf("[${manifest.name}] $count of ${tracks.size} tracks match '${manifest.value}'")
    }

    private fun runSummary(manifest: PluginManifest, tracks: List<Track>): List<String> {
        val artistCount = tracks.map { displayArtist(it) }.toSet().size
        val totalDuration = tracks.sumOf { it.durationMs.coerceAtLeast(0L) }
        val rated4Plus = tracks.count { it.rating >= 4 }
        val lines = mutableListOf(
            "[${manifest.name}] ${tracks.size} tracks, $artistCount artists, " +
                "${formatDuration(totalDuration)}, $rated4Plus rated 4+",
        )
        val topArtists = tracks.groupingBy { displayArtist(it) }
            .eachCount()
            .entries
            .sortedWith(
                compareByDescending<Map.Entry<String, Int>> { it.value }
                    .thenBy { it.key.lowercase(Locale.ROOT) },
            )
            .take(MAX_TOP_ARTISTS)
        for ((artist, count) in topArtists) {
            lines += "Top artist: $artist ($count ${if (count == 1) "track" else "tracks"})"
        }
        return lines
    }

    private fun runRenamePattern(manifest: PluginManifest, tracks: List<Track>): List<String> {
        val pattern = manifest.value.ifBlank { DEFAULT_RENAME_PATTERN }
        return tracks.take(MAX_RENAME_EXAMPLES).map { renderRenamePattern(pattern, it) }
    }

    private fun runStatsJson(manifest: PluginManifest, tracks: List<Track>): List<String> {
        val stats = JSONObject()
            .put("name", manifest.name)
            .put("tracks", tracks.size)
            .put("artists", tracks.map { displayArtist(it) }.toSet().size)
            .put("albums", tracks.map { displayAlbum(it) }.toSet().size)
            .put("total_duration_ms", tracks.sumOf { it.durationMs.coerceAtLeast(0L) })
            .put("rated_4_plus", tracks.count { it.rating >= 4 })
        return listOf(stats.toString())
    }

    private fun runCoverCheck(manifest: PluginManifest, tracks: List<Track>): List<String> {
        val missing = tracks.count { it.uri.isBlank() }
        return listOf("[${manifest.name}] $missing of ${tracks.size} tracks missing cover art")
    }

    private fun runTopRated(tracks: List<Track>): List<String> {
        val top = tracks.filter { it.rating >= 4 }
            .sortedWith(
                compareByDescending<Track> { it.rating }
                    .thenBy { displayTitle(it) },
            )
            .take(MAX_TOP_RATED)
        if (top.isEmpty()) return listOf("no tracks rated 4 or 5")
        return top.map { track ->
            "${displayArtist(track)} - ${displayTitle(track)} (${track.rating}/5)"
        }
    }

    private fun runAutoTag(tracks: List<Track>): List<String> {
        val lines = mutableListOf<String>()
        var fixed = 0
        for (track in tracks) {
            if (track.artist.isNotBlank() || track.title.isNotBlank()) continue
            val stem = fileStem(track)
            if (stem.isEmpty()) continue
            val separator = stem.indexOf(" - ")
            if (separator < 0) continue
            val artist = stem.substring(0, separator)
            val title = stem.substring(separator + 3)
            fixed++
            if (lines.size < MAX_AUTO_TAG_EXAMPLES) {
                lines += "would split '$stem' into artist '$artist' / title '$title'"
            }
        }
        lines += "$fixed filenames contain 'Artist - Title'"
        return lines
    }

    private fun runDuplicates(duplicates: List<List<String>>): List<String> {
        if (duplicates.isEmpty()) return listOf("no duplicate groups found")
        return duplicates.mapIndexed { index, group ->
            "Group ${index + 1}: ${group.joinToString(", ")}"
        }
    }

    private fun renderRenamePattern(template: String, track: Track): String {
        var result = template
        result = result.replace("<Artist>", sanitizePathPart(displayArtist(track)))
        result = result.replace("<Album>", sanitizePathPart(displayAlbum(track)))
        result = result.replace("<Title>", sanitizePathPart(displayTitle(track)))
        result = result.replace("<Track>", "")
        result = result.replace("<Year>", track.year.toString())
        result = result.replace("<Genre>", sanitizePathPart(track.genre))
        result = result.replace("<AlbumArtist>", "")
        result = result.replace("<Disc>", "")
        return result
    }

    private fun sanitizePathPart(value: String): String = buildString(value.length) {
        for (ch in value) {
            val allowed = ch in 'a'..'z' ||
                ch in 'A'..'Z' ||
                ch in '0'..'9' ||
                ch == ' ' ||
                ch == '-' ||
                ch == '_' ||
                ch == '.'
            append(if (allowed) ch else '_')
        }
    }.trim()

    private fun displayTitle(track: Track): String {
        if (track.title.isNotEmpty()) return track.title
        val source = track.path.ifBlank { track.uri }
        val name = source.substringAfterLast('/').substringAfterLast('\\')
        val dot = name.lastIndexOf('.')
        val stem = if (dot > 0) name.substring(0, dot) else name
        return stem.ifEmpty { track.path }
    }

    private fun displayArtist(track: Track): String =
        if (track.artist.isEmpty()) "Unknown artist" else track.artist

    private fun displayAlbum(track: Track): String =
        if (track.album.isEmpty()) "Unknown album" else track.album

    private fun fileStem(track: Track): String {
        val source = track.path.ifBlank { track.uri }
        if (source.isBlank()) return ""
        val name = source.substringBefore('?').substringAfterLast('/').substringAfterLast('\\')
        val dot = name.lastIndexOf('.')
        return if (dot > 0) name.substring(0, dot) else name
    }
}
