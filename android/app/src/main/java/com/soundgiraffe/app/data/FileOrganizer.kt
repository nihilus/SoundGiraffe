package com.soundgiraffe.app.data

import java.io.File
import java.io.FileInputStream
import java.io.FileOutputStream
import java.io.IOException

data class OrganizeItem(
    val source: File,
    val destination: File,
    val sidecarSource: File? = null,
    val sidecarDestination: File? = null,
)

data class OrganizePlan(
    val items: List<OrganizeItem>,
    val errors: List<String>,
)

data class OrganizeReport(
    val moved: Int,
    val sidecarsMoved: Int,
    val skipped: Int,
    val errors: List<String>,
)

object FileOrganizer {
    private const val MAX_DESTINATION_ATTEMPTS = 10_000
    private const val DEFAULT_EXTENSION = "mp3"

    fun renderPath(template: String, track: Track): String {
        val artist = sanitize(displayArtist(track))
        // Android's Track has no separate album-artist, track-number or disc field.
        val albumArtist = artist
        val album = sanitize(displayAlbum(track))
        val title = sanitize(displayTitle(track))
        val year = track.year.toString()
        val genre = sanitize(track.genre)
        val trackNumber = ""
        val disc = "0"
        return template
            .replace("<Artist>", artist)
            .replace("<AlbumArtist>", albumArtist)
            .replace("<Album>", album)
            .replace("<Title>", title)
            .replace("<Track>", trackNumber)
            .replace("<Year>", year)
            .replace("<Genre>", genre)
            .replace("<Disc>", disc)
    }

    fun plan(tracks: List<Track>, template: String, baseDir: File): OrganizePlan {
        if (template.isBlank()) {
            return OrganizePlan(emptyList(), listOf("Organize template is empty"))
        }
        val baseDirectory = baseDir.absoluteFile
        if (baseDirectory.exists() && !baseDirectory.isDirectory) {
            return OrganizePlan(emptyList(), listOf("Base folder is not a directory: ${baseDirectory.path}"))
        }
        val reserved = HashSet<String>()
        val seenIds = HashSet<String>()
        val seenSources = HashSet<String>()
        val items = mutableListOf<OrganizeItem>()
        val errors = mutableListOf<String>()
        for (track in tracks) {
            if (track.id.isNotBlank() && !seenIds.add(track.id)) continue
            if (track.path.isBlank()) {
                errors += "Track '${track.title.ifBlank { track.id }}' has no local path"
                continue
            }
            val source = File(track.path)
            val sourceKey = fileKey(source)
            if (!seenSources.add(sourceKey)) continue
            val rendered = renderPath(template, track)
            val baseDestination = resolveDestination(rendered, source, baseDirectory)
            if (baseDestination == null) {
                errors += "Destination escapes base folder for ${source.path}"
                continue
            }
            val sidecarSource = findSidecar(source)
            var attempt = 0
            while (true) {
                if (attempt > MAX_DESTINATION_ATTEMPTS) {
                    errors += "Could not find a free destination for ${source.path}"
                    break
                }
                val candidate = numberedDestination(baseDestination, attempt)
                val candidateKey = fileKey(candidate)
                val candidateSidecar = sidecarSource?.let { sidecarDestinationFor(candidate) }
                val candidateSidecarKey = candidateSidecar?.let(::fileKey)
                val reservedConflict = candidateKey in reserved ||
                    (candidateSidecarKey != null && candidateSidecarKey in reserved)
                val destinationConflict = (candidateKey != sourceKey && candidate.exists()) || reservedConflict
                val sidecarConflict = sidecarSource != null && candidateSidecar != null &&
                    candidateSidecarKey != fileKey(sidecarSource) && candidateSidecar.exists()
                if (!destinationConflict && !sidecarConflict) {
                    reserved += candidateKey
                    if (candidateSidecarKey != null) reserved += candidateSidecarKey
                    items += OrganizeItem(
                        source = source,
                        destination = candidate,
                        sidecarSource = sidecarSource,
                        sidecarDestination = candidateSidecar,
                    )
                    break
                }
                attempt++
            }
        }
        return OrganizePlan(items, errors)
    }

    fun execute(items: List<OrganizeItem>, dryRun: Boolean = true): OrganizeReport {
        var moved = 0
        var sidecarsMoved = 0
        var skipped = 0
        val errors = mutableListOf<String>()
        val movedFiles = mutableListOf<Pair<File, File>>()
        var failure: String? = null
        for (item in items) {
            if (fileKey(item.source) == fileKey(item.destination) ||
                !item.source.isFile ||
                item.destination.exists()
            ) {
                skipped++
                continue
            }
            val sidecarMove = sidecarMovePair(item)
            if (dryRun) {
                moved++
                if (sidecarMove != null) sidecarsMoved++
                continue
            }
            try {
                moveFileChecked(item.source, item.destination, movedFiles)
                if (sidecarMove != null) {
                    moveFileChecked(sidecarMove.first, sidecarMove.second, movedFiles)
                    sidecarsMoved++
                }
                moved++
            } catch (e: Exception) {
                failure = e.message ?: "Failed to move ${item.source.path}"
                break
            }
        }
        if (failure != null) {
            val rollbackErrors = rollback(movedFiles)
            errors += failure
            if (rollbackErrors.isNotEmpty()) {
                errors += "rollback failed: ${rollbackErrors.joinToString("; ")}"
            }
            return OrganizeReport(moved = 0, sidecarsMoved = 0, skipped = skipped, errors = errors)
        }
        return OrganizeReport(moved, sidecarsMoved, skipped, errors)
    }

    fun undo(report: OrganizeReport, items: List<OrganizeItem>): OrganizeReport {
        if (report.moved <= 0) return OrganizeReport(0, 0, 0, emptyList())
        var moved = 0
        var sidecarsMoved = 0
        val errors = mutableListOf<String>()
        for (item in items.asReversed()) {
            if (moved >= report.moved) break
            if (fileKey(item.source) == fileKey(item.destination) ||
                !item.destination.isFile ||
                item.source.exists()
            ) {
                continue
            }
            try {
                moveFile(item.destination, item.source)
                moved++
            } catch (e: Exception) {
                errors += "${item.destination.path} -> ${item.source.path}: ${e.message ?: "undo failed"}"
                continue
            }
            val sidecarSource = item.sidecarSource
            val sidecarDestination = item.sidecarDestination
            if (sidecarSource != null && sidecarDestination != null &&
                fileKey(sidecarSource) != fileKey(sidecarDestination) &&
                sidecarDestination.isFile && !sidecarSource.exists()
            ) {
                try {
                    moveFile(sidecarDestination, sidecarSource)
                    sidecarsMoved++
                } catch (e: Exception) {
                    errors += "${sidecarDestination.path} -> ${sidecarSource.path}: ${e.message ?: "undo failed"}"
                }
            }
        }
        return OrganizeReport(
            moved = moved,
            sidecarsMoved = sidecarsMoved,
            skipped = (report.moved - moved).coerceAtLeast(0),
            errors = errors,
        )
    }

    private fun sanitize(value: String): String = buildString(value.length) {
        for (c in value) {
            append(if (isAllowed(c)) c else '_')
        }
    }.trim()

    private fun isAllowed(c: Char): Boolean =
        c in 'a'..'z' || c in 'A'..'Z' || c in '0'..'9' ||
            c == ' ' || c == '-' || c == '_' || c == '.'

    private fun displayArtist(track: Track): String =
        track.artist.ifEmpty { "Unknown artist" }

    private fun displayAlbum(track: Track): String =
        track.album.ifEmpty { "Unknown album" }

    private fun displayTitle(track: Track): String {
        if (track.title.isNotEmpty()) return track.title
        val name = File(track.path).name
        val dot = name.lastIndexOf('.')
        return if (dot > 0) name.substring(0, dot) else name
    }

    private fun resolveDestination(rendered: String, source: File, baseDir: File): File? {
        if (rendered.isBlank()) return null
        val base = baseDir.absoluteFile.toPath().normalize()
        val raw = File(rendered)
        val candidate = if (raw.isAbsolute) raw else File(baseDir.absolutePath, rendered)
        var destination = candidate.toPath().normalize()
        if (!destination.startsWith(base) || destination == base) return null
        val name = destination.fileName?.toString() ?: return null
        val dot = name.lastIndexOf('.')
        if (dot <= 0) {
            val extension = sourceExtension(source)
            destination = destination.resolveSibling("$name.$extension").normalize()
        }
        if (!destination.startsWith(base) || destination == base) return null
        return destination.toFile()
    }

    private fun sourceExtension(source: File): String {
        val name = source.name
        val dot = name.lastIndexOf('.')
        return if (dot > 0 && dot < name.length - 1) name.substring(dot + 1) else DEFAULT_EXTENSION
    }

    private fun numberedDestination(base: File, attempt: Int): File {
        if (attempt == 0) return base
        val parent = base.parentFile
        val name = base.name
        val dot = name.lastIndexOf('.')
        val numbered = if (dot > 0 && dot < name.length - 1) {
            "${name.substring(0, dot)} ($attempt)${name.substring(dot)}"
        } else {
            "$name ($attempt)"
        }
        return if (parent != null) File(parent, numbered) else File(numbered)
    }

    private fun findSidecar(source: File): File? {
        val parent = source.parentFile ?: return null
        val name = source.name
        val dot = name.lastIndexOf('.')
        val stem = if (dot > 0) name.substring(0, dot) else name
        if (stem.isEmpty()) return null
        for (candidateName in listOf("$stem.lrc", "$stem.LRC")) {
            val candidate = File(parent, candidateName)
            if (candidate.isFile) return candidate
        }
        return null
    }

    private fun sidecarDestinationFor(destination: File): File {
        val parent = destination.parentFile
        val name = destination.name
        val dot = name.lastIndexOf('.')
        val stem = if (dot > 0) name.substring(0, dot) else name
        return if (parent != null) File(parent, "$stem.lrc") else File("$stem.lrc")
    }

    private fun sidecarMovePair(item: OrganizeItem): Pair<File, File>? {
        val sidecarSource = item.sidecarSource ?: return null
        val sidecarDestination = item.sidecarDestination ?: return null
        if (fileKey(sidecarSource) == fileKey(sidecarDestination)) return null
        if (!sidecarSource.isFile || sidecarDestination.exists()) return null
        return sidecarSource to sidecarDestination
    }

    private fun moveFileChecked(from: File, to: File, moved: MutableList<Pair<File, File>>) {
        try {
            moveFile(from, to)
        } catch (e: Exception) {
            throw IOException("${from.path} -> ${to.path}: ${e.message}", e)
        }
        moved += from to to
    }

    private fun moveFile(from: File, to: File) {
        val parent = to.parentFile ?: throw IOException("destination has no parent directory")
        if (!parent.exists() && !parent.mkdirs() && !parent.isDirectory) {
            throw IOException("cannot create directory ${parent.path}")
        }
        if (!parent.isDirectory) throw IOException("not a directory: ${parent.path}")
        if (to.exists()) throw IOException("destination already exists")
        if (!from.isFile) throw IOException("source is not a file")
        if (from.renameTo(to)) return
        try {
            FileInputStream(from).use { input ->
                FileOutputStream(to).use { output ->
                    input.copyTo(output)
                }
            }
            to.setLastModified(from.lastModified())
            if (!from.delete()) {
                to.delete()
                throw IOException("cannot remove source ${from.path}")
            }
        } catch (e: IOException) {
            to.delete()
            throw e
        }
    }

    private fun rollback(movedFiles: List<Pair<File, File>>): List<String> {
        val errors = mutableListOf<String>()
        for ((from, to) in movedFiles.asReversed()) {
            try {
                moveFile(to, from)
            } catch (e: Exception) {
                errors += "${to.path}: ${e.message ?: "rollback failed"}"
            }
        }
        return errors
    }

    private fun fileKey(file: File): String =
        file.absoluteFile.toPath().normalize().toString()
}
