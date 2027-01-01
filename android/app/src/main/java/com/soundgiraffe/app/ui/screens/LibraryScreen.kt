package com.soundgiraffe.app.ui.screens

import android.content.Context
import android.net.Uri
import android.os.Environment
import android.provider.OpenableColumns
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Check
import androidx.compose.material.icons.filled.Delete
import androidx.compose.material.icons.filled.PlayArrow
import androidx.compose.material.icons.filled.PlaylistAdd
import androidx.compose.material.icons.filled.Search
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.AssistChip
import androidx.compose.material3.Divider
import androidx.compose.material3.FilterChip
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Tab
import androidx.compose.material3.TabRow
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.media3.session.MediaController
import com.soundgiraffe.app.data.DuplicateFinder
import com.soundgiraffe.app.data.LibraryRepository
import com.soundgiraffe.app.data.Playlist
import com.soundgiraffe.app.data.PlaylistCodecs
import com.soundgiraffe.app.data.QueryParser
import com.soundgiraffe.app.data.SgplCodec
import com.soundgiraffe.app.data.SyncClient
import com.soundgiraffe.app.data.Track
import com.soundgiraffe.app.data.formatDuration
import com.soundgiraffe.app.ui.theme.StarRating
import com.soundgiraffe.app.ui.theme.WinampBevelButton
import com.soundgiraffe.app.ui.playTrack
import com.soundgiraffe.app.ui.playTracks
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import java.io.ByteArrayOutputStream
import java.io.File
import java.io.IOException
import java.util.Locale
import java.util.UUID

private const val TAB_TRACKS = 0
private const val TAB_ARTISTS = 1
private const val TAB_ALBUMS = 2
private const val TAB_GENRES = 3
private const val TAB_PLAYLISTS = 4
private const val MAX_PLAYLIST_BYTES = 4 * 1024 * 1024

private val TAB_LABELS = listOf("Tracks", "Artists", "Albums", "Genres", "Playlists")
private val SORT_LABELS = listOf("Title", "Artist", "Album", "Year", "Rating")
private val PLAYLIST_IMPORT_MIME_TYPES = arrayOf(
    "audio/x-mpegurl",
    "audio/mpegurl",
    "application/xspf+xml",
    "application/vnd.apple.mpegurl",
    "application/json",
    "text/plain",
    "*/*",
)

@Composable
fun LibraryScreen(
    repository: LibraryRepository,
    controller: MediaController?,
    onOpenNowPlaying: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val scope = rememberCoroutineScope()
    val context = LocalContext.current
    var tracks by remember { mutableStateOf(emptyList<Track>()) }
    var playlists by remember { mutableStateOf(repository.playlists()) }
    var tab by remember { mutableStateOf(TAB_TRACKS) }
    var query by remember { mutableStateOf("") }
    var starredOnly by remember { mutableStateOf(false) }
    var genreFilter by remember { mutableStateOf("") }
    var sortIndex by remember { mutableStateOf(0) }
    var selectedGroup by remember { mutableStateOf<String?>(null) }
    var pendingTrack by remember { mutableStateOf<Track?>(null) }
    var showNewPlaylist by remember { mutableStateOf(false) }
    var newPlaylistName by remember { mutableStateOf("") }
    var selectedPlaylistId by remember { mutableStateOf<String?>(null) }
    var showExportDialog by remember { mutableStateOf(false) }
    var pendingExport by remember { mutableStateOf<PlaylistExportRequest?>(null) }
    var showDuplicatesDialog by remember { mutableStateOf(false) }
    var duplicateGroups by remember { mutableStateOf(emptyList<List<String>>()) }
    var status by remember { mutableStateOf("") }

    fun reload() {
        scope.launch {
            val loaded = withContext(Dispatchers.IO) { repository.loadLocalTracks() }
            tracks = loaded
            playlists = repository.playlists()
        }
    }

    LaunchedEffect(Unit) { reload() }

    fun updateRating(track: Track, rating: Int) {
        repository.setRating(track.id, rating)
        tracks = tracks.map { if (it.id == track.id) it.copy(rating = rating) else it }
        val config = repository.syncConfig()
        if (config.host.isNotBlank() && config.token.isNotBlank()) {
            scope.launch(Dispatchers.IO) {
                runCatching { SyncClient(config).pushRating(track.id, rating) }
            }
        }
    }

    fun savePlaylists(updated: List<Playlist>) {
        repository.savePlaylists(updated)
        playlists = updated
    }

    fun createPlaylist(name: String, initialTrack: Track?) {
        val trimmed = name.trim()
        if (trimmed.isEmpty()) return
        val playlist = Playlist(
            id = "pl:${UUID.randomUUID().toString().take(8)}",
            name = trimmed,
            trackIds = listOfNotNull(initialTrack?.id),
        )
        savePlaylists(playlists + playlist)
        selectedPlaylistId = playlist.id
        newPlaylistName = ""
        showNewPlaylist = false
        pendingTrack = null
        status = "Created playlist $trimmed"
    }

    val importPlaylistLauncher = rememberLauncherForActivityResult(
        ActivityResultContracts.OpenDocument(),
    ) { uri ->
        if (uri == null) {
            status = "Import cancelled"
        } else {
            scope.launch {
                status = "Importing playlist…"
                val librarySnapshot = tracks
                val outcome = withContext(Dispatchers.IO) {
                    runCatching {
                        val mimeType = context.contentResolver.getType(uri).orEmpty()
                        val displayName = queryDisplayName(context, uri)
                        val text = readBoundedPlaylistText(context, uri)
                        val format = detectPlaylistFormat(mimeType, displayName, text)
                        val references = parsePlaylistReferences(format, text)
                        val library = librarySnapshot.ifEmpty { repository.loadLocalTracks() }
                        val index = PlaylistLibraryIndex(library)
                        val musicDir = context.getExternalFilesDir(Environment.DIRECTORY_MUSIC)
                        val trackIds = mutableListOf<String>()
                        var skipped = 0
                        for (reference in references) {
                            val track = index.resolve(reference, musicDir)
                            if (track == null) {
                                skipped++
                            } else {
                                trackIds += track.id
                            }
                        }
                        ImportedPlaylist(
                            name = playlistNameFromFileName(displayName),
                            trackIds = trackIds,
                            skipped = skipped,
                        )
                    }
                }
                outcome.fold(
                    onSuccess = { imported ->
                        val playlist = Playlist(
                            id = "pl:${UUID.randomUUID().toString().take(8)}",
                            name = imported.name,
                            trackIds = imported.trackIds,
                        )
                        savePlaylists(playlists + playlist)
                        selectedPlaylistId = playlist.id
                        status = if (imported.skipped > 0) {
                            "Imported ${imported.name} (${imported.trackIds.size} tracks, ${imported.skipped} skipped)"
                        } else {
                            "Imported ${imported.name} (${imported.trackIds.size} tracks)"
                        }
                    },
                    onFailure = { error ->
                        status = "Import failed: ${error.message ?: "could not read playlist"}"
                    },
                )
            }
        }
    }

    val exportPlaylistLauncher = rememberLauncherForActivityResult(
        ActivityResultContracts.CreateDocument("application/octet-stream"),
    ) { uri ->
        val request = pendingExport
        pendingExport = null
        if (uri == null) {
            status = "Export cancelled"
        } else if (request == null) {
            status = "Export failed: no playlist selected"
        } else {
            val playlist = playlists.firstOrNull { it.id == request.playlistId }
            if (playlist == null) {
                status = "Export failed: playlist not found"
            } else {
                val librarySnapshot = tracks
                val format = request.format
                scope.launch {
                    status = "Exporting ${playlist.name}…"
                    val outcome = withContext(Dispatchers.IO) {
                        runCatching {
                            val library = librarySnapshot.ifEmpty { repository.loadLocalTracks() }
                            val ordered = playlist.trackIds.mapNotNull { id ->
                                library.firstOrNull { it.id == id }
                            }
                            val text = buildPlaylistExport(format, playlist.name, ordered)
                            writeBoundedPlaylistText(context, uri, text)
                            ordered.size
                        }
                    }
                    outcome.fold(
                        onSuccess = { count ->
                            status = "Exported ${playlist.name} as .${format.extension} ($count tracks)"
                        },
                        onFailure = { error ->
                            status = "Export failed: ${error.message ?: "could not write playlist"}"
                        },
                    )
                }
            }
        }
    }

    fun startPlaylistExport(format: PlaylistFormat) {
        val playlist = playlists.firstOrNull { it.id == selectedPlaylistId }
        if (playlist == null) {
            showExportDialog = false
            status = "Select a playlist to export"
            return
        }
        showExportDialog = false
        pendingExport = PlaylistExportRequest(playlist.id, format)
        exportPlaylistLauncher.launch("${safePlaylistFileName(playlist.name)}.${format.extension}")
    }

    val selectedPlaylist = playlists.firstOrNull { it.id == selectedPlaylistId }

    val genres = remember(tracks) {
        tracks.map { it.genre }.filter { it.isNotBlank() }.distinct().sorted()
    }
    val visibleTracks = remember(tracks, query, starredOnly, genreFilter, sortIndex, tab, selectedGroup) {
        val trimmedQuery = query.trim()
        val advanced = isAdvancedQuery(trimmedQuery)
        val queryTerms = if (advanced) QueryParser.parse(trimmedQuery) else emptyList()
        val q = trimmedQuery.lowercase()
        val filtered = tracks.filter { t ->
            val matchesQuery = when {
                trimmedQuery.isBlank() -> true
                advanced -> QueryParser.matches(t, queryTerms)
                else -> listOf(t.title, t.artist, t.album, t.genre).any { it.lowercase().contains(q) }
            }
            val matchesStar = !starredOnly || t.rating > 0
            val matchesGenre = genreFilter.isBlank() || t.genre == genreFilter
            val matchesGroup = selectedGroup == null || when (tab) {
                TAB_ARTISTS -> t.artist == selectedGroup
                TAB_ALBUMS -> t.album == selectedGroup
                TAB_GENRES -> t.genre == selectedGroup
                else -> true
            }
            matchesQuery && matchesStar && matchesGenre && matchesGroup
        }
        when (sortIndex) {
            1 -> filtered.sortedWith(compareBy(String.CASE_INSENSITIVE_ORDER) { it.artist + it.title })
            2 -> filtered.sortedWith(compareBy(String.CASE_INSENSITIVE_ORDER) { it.album + it.title })
            3 -> filtered.sortedByDescending { it.year }
            4 -> filtered.sortedByDescending { it.rating }
            else -> filtered.sortedWith(compareBy(String.CASE_INSENSITIVE_ORDER) { it.title })
        }
    }
    val groups = remember(tracks, tab) {
        when (tab) {
            TAB_ARTISTS -> tracks.groupBy { it.artist.ifBlank { "Unknown artist" } }
            TAB_ALBUMS -> tracks.groupBy { it.album.ifBlank { "Unknown album" } }
            TAB_GENRES -> tracks.groupBy { it.genre.ifBlank { "Unknown genre" } }
            else -> emptyMap()
        }
    }

    Column(modifier = modifier.fillMaxSize()) {
        OutlinedTextField(
            value = query,
            onValueChange = { query = it },
            label = { Text("Search tracks, artists, albums…") },
            leadingIcon = { Icon(Icons.Filled.Search, contentDescription = null) },
            singleLine = true,
            modifier = Modifier.fillMaxWidth().padding(horizontal = 12.dp, vertical = 6.dp),
        )
        TabRow(selectedTabIndex = tab) {
            TAB_LABELS.forEachIndexed { index, label ->
                Tab(
                    selected = tab == index,
                    onClick = { tab = index; selectedGroup = null },
                    text = { Text(label, maxLines = 1) },
                )
            }
        }
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .horizontalScroll(rememberScrollState())
                .padding(horizontal = 12.dp, vertical = 4.dp),
            horizontalArrangement = Arrangement.spacedBy(6.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            AssistChip(
                onClick = { sortIndex = (sortIndex + 1) % SORT_LABELS.size },
                label = { Text("Sort: ${SORT_LABELS[sortIndex]}") },
            )
            FilterChip(
                selected = starredOnly,
                onClick = { starredOnly = !starredOnly },
                label = { Text("Starred") },
            )
            FilterChip(
                selected = genreFilter.isBlank(),
                onClick = { genreFilter = "" },
                label = { Text("All genres") },
            )
            genres.forEach { genre ->
                FilterChip(
                    selected = genreFilter == genre,
                    onClick = { genreFilter = if (genreFilter == genre) "" else genre },
                    label = { Text(genre) },
                )
            }
            AssistChip(
                onClick = {
                    duplicateGroups = DuplicateFinder.findDuplicates(tracks)
                    showDuplicatesDialog = true
                },
                label = { Text("Find Duplicates") },
            )
        }
        if (status.isNotBlank()) {
            Text(
                text = status,
                style = MaterialTheme.typography.labelMedium,
                color = MaterialTheme.colorScheme.primary,
                modifier = Modifier.padding(horizontal = 12.dp),
            )
        }

        when {
            tab == TAB_PLAYLISTS -> {
                LazyColumn(
                    modifier = Modifier.fillMaxSize().weight(1f),
                    contentPadding = PaddingValues(12.dp),
                    verticalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    item {
                        Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
                            Row(
                                modifier = Modifier.fillMaxWidth(),
                                horizontalArrangement = Arrangement.spacedBy(8.dp),
                                verticalAlignment = Alignment.CenterVertically,
                            ) {
                                WinampBevelButton(
                                    label = "Import Playlist",
                                    onClick = {
                                        importPlaylistLauncher.launch(PLAYLIST_IMPORT_MIME_TYPES)
                                    },
                                )
                                WinampBevelButton(
                                    label = "Export Playlist",
                                    onClick = { showExportDialog = true },
                                    enabled = selectedPlaylist != null,
                                )
                            }
                            if (selectedPlaylist == null && playlists.isNotEmpty()) {
                                Text(
                                    text = "Tap a playlist to select it for export.",
                                    style = MaterialTheme.typography.labelSmall,
                                    color = MaterialTheme.colorScheme.onSurface.copy(alpha = 0.7f),
                                )
                            }
                        }
                    }
                    item {
                        WinampBevelButton(
                            label = "New playlist",
                            onClick = { showNewPlaylist = true },
                            icon = Icons.Filled.PlaylistAdd,
                        )
                    }
                    items(playlists, key = { it.id }) { playlist ->
                        PlaylistRow(
                            playlist = playlist,
                            selected = selectedPlaylist?.id == playlist.id,
                            onSelect = { selectedPlaylistId = playlist.id },
                            onPlay = {
                                val ordered = playlist.trackIds.mapNotNull { id ->
                                    tracks.firstOrNull { it.id == id }
                                }
                                playTracks(controller, repository, ordered)
                                onOpenNowPlaying()
                            },
                            onDelete = {
                                savePlaylists(playlists.filterNot { it.id == playlist.id })
                                if (selectedPlaylistId == playlist.id) {
                                    selectedPlaylistId = null
                                    showExportDialog = false
                                }
                                status = "Deleted ${playlist.name}"
                                val syncConfig = repository.syncConfig()
                                if (syncConfig.host.isNotBlank() && syncConfig.token.isNotBlank()) {
                                    scope.launch(Dispatchers.IO) {
                                        runCatching {
                                            SyncClient(syncConfig).deletePlaylist(playlist.id)
                                        }
                                    }
                                }
                            },
                        )
                    }
                }
            }
            selectedGroup != null && tab in TAB_ARTISTS..TAB_GENRES -> {
                Row(
                    modifier = Modifier.fillMaxWidth().padding(horizontal = 12.dp, vertical = 4.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    WinampBevelButton(label = "All ${TAB_LABELS[tab]}", onClick = { selectedGroup = null })
                    Text(
                        text = selectedGroup.orEmpty(),
                        style = MaterialTheme.typography.titleMedium,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                        modifier = Modifier.padding(start = 10.dp).weight(1f),
                    )
                }
                TrackList(
                    tracks = visibleTracks,
                    onPlay = { track ->
                        playTrack(controller, repository, track)
                        onOpenNowPlaying()
                    },
                    onRate = { track, rating -> updateRating(track, rating) },
                    onAddToPlaylist = { pendingTrack = it },
                )
            }
            tab in TAB_ARTISTS..TAB_GENRES -> {
                LazyColumn(
                    modifier = Modifier.fillMaxSize().weight(1f),
                    contentPadding = PaddingValues(12.dp),
                    verticalArrangement = Arrangement.spacedBy(6.dp),
                ) {
                    items(groups.keys.sorted(), key = { it }) { name ->
                        WinampBevelButton(
                            label = "$name (${groups[name].orEmpty().size})",
                            onClick = { selectedGroup = name },
                            modifier = Modifier.fillMaxWidth(),
                        )
                    }
                }
            }
            else -> {
                TrackList(
                    tracks = visibleTracks,
                    onPlay = { track ->
                        playTrack(controller, repository, track)
                        onOpenNowPlaying()
                    },
                    onRate = { track, rating -> updateRating(track, rating) },
                    onAddToPlaylist = { pendingTrack = it },
                )
            }
        }
    }

    if (pendingTrack != null) {
        AlertDialog(
            onDismissRequest = { pendingTrack = null },
            title = { Text("Add to playlist") },
            text = {
                Column {
                    Text(pendingTrack?.title.orEmpty(), maxLines = 1, overflow = TextOverflow.Ellipsis)
                    playlists.forEach { playlist ->
                        TextButton(
                            onClick = {
                                val track = pendingTrack ?: return@TextButton
                                val ids = if (track.id in playlist.trackIds) playlist.trackIds
                                else playlist.trackIds + track.id
                                savePlaylists(
                                    playlists.map { if (it.id == playlist.id) it.copy(trackIds = ids) else it },
                                )
                                status = "Added to ${playlist.name}"
                                pendingTrack = null
                            },
                        ) {
                            Text(playlist.name)
                        }
                    }
                    TextButton(onClick = {
                        showNewPlaylist = true
                        newPlaylistName = ""
                    }) {
                        Text("New playlist…")
                    }
                }
            },
            confirmButton = {
                TextButton(onClick = { pendingTrack = null }) { Text("Close") }
            },
        )
    }

    if (showNewPlaylist) {
        AlertDialog(
            onDismissRequest = { showNewPlaylist = false },
            title = { Text("New playlist") },
            text = {
                OutlinedTextField(
                    value = newPlaylistName,
                    onValueChange = { newPlaylistName = it },
                    label = { Text("Playlist name") },
                    singleLine = true,
                )
            },
            confirmButton = {
                TextButton(onClick = { createPlaylist(newPlaylistName, pendingTrack) }) { Text("Create") }
            },
            dismissButton = {
                TextButton(onClick = { showNewPlaylist = false }) { Text("Cancel") }
            },
        )
    }

    if (showExportDialog) {
        AlertDialog(
            onDismissRequest = { showExportDialog = false },
            title = { Text("Export playlist") },
            text = {
                Column {
                    if (selectedPlaylist != null) {
                        Text(
                            text = selectedPlaylist.name,
                            style = MaterialTheme.typography.bodyMedium,
                            maxLines = 2,
                            overflow = TextOverflow.Ellipsis,
                        )
                    }
                    listOf(
                        PlaylistFormat.M3U,
                        PlaylistFormat.XSPF,
                        PlaylistFormat.SGPL,
                    ).forEach { format ->
                        TextButton(onClick = { startPlaylistExport(format) }) {
                            Text("${format.extension.uppercase(Locale.ROOT)} (.${format.extension})")
                        }
                    }
                }
            },
            confirmButton = {
                TextButton(onClick = { showExportDialog = false }) { Text("Cancel") }
            },
        )
    }

    if (showDuplicatesDialog) {
        val tracksById = remember(tracks) { tracks.associateBy { it.id } }
        val duplicateIds = duplicateGroups.flatMap { group -> group.drop(1) }.toSet()
        AlertDialog(
            onDismissRequest = { showDuplicatesDialog = false },
            title = {
                Text(
                    if (duplicateGroups.isEmpty()) "Duplicate Tracks"
                    else "Duplicate Tracks (${duplicateGroups.size} groups)",
                )
            },
            text = {
                if (duplicateGroups.isEmpty()) {
                    Text("No duplicates found")
                } else {
                    Column(
                        modifier = Modifier
                            .heightIn(max = 360.dp)
                            .verticalScroll(rememberScrollState()),
                        verticalArrangement = Arrangement.spacedBy(10.dp),
                    ) {
                        duplicateGroups.forEachIndexed { groupIndex, group ->
                            val members = group.mapNotNull { tracksById[it] }
                            val first = members.firstOrNull()
                            val artist = first?.artist?.ifBlank { "Unknown artist" } ?: "Unknown artist"
                            val title = first?.title?.ifBlank { "Unknown title" } ?: "Unknown title"
                            Column(verticalArrangement = Arrangement.spacedBy(2.dp)) {
                                Text(
                                    text = "$artist — $title (${group.size} copies)",
                                    style = MaterialTheme.typography.bodyMedium,
                                    maxLines = 2,
                                    overflow = TextOverflow.Ellipsis,
                                )
                                members.forEachIndexed { memberIndex, track ->
                                    val fileName = track.path.substringAfterLast('/').ifBlank { track.uri }
                                    Text(
                                        text = "${if (memberIndex == 0) "Keep" else "Duplicate"}: " +
                                            "${track.album.ifBlank { "Unknown album" }} · " +
                                            "${formatDuration(track.durationMs)} · $fileName",
                                        style = MaterialTheme.typography.labelSmall,
                                        color = MaterialTheme.colorScheme.onSurface.copy(alpha = 0.7f),
                                        maxLines = 1,
                                        overflow = TextOverflow.Ellipsis,
                                    )
                                }
                            }
                            if (groupIndex < duplicateGroups.lastIndex) {
                                Divider(thickness = 0.5.dp)
                            }
                        }
                    }
                }
            },
            confirmButton = {
                if (duplicateGroups.isNotEmpty()) {
                    TextButton(
                        onClick = {
                            val removedCount = playlists.sumOf { playlist ->
                                playlist.trackIds.count { it in duplicateIds }
                            }
                            if (removedCount > 0) {
                                savePlaylists(
                                    playlists.map { playlist ->
                                        playlist.copy(
                                            trackIds = playlist.trackIds.filterNot { it in duplicateIds },
                                        )
                                    },
                                )
                                status = "Removed $removedCount duplicate tracks from playlists"
                            } else {
                                status = "No duplicate tracks found in playlists"
                            }
                            showDuplicatesDialog = false
                        },
                    ) {
                        Text("Remove from playlists")
                    }
                }
            },
            dismissButton = {
                TextButton(onClick = { showDuplicatesDialog = false }) { Text("Close") }
            },
        )
    }
}

@Composable
private fun ColumnScope.TrackList(
    tracks: List<Track>,
    onPlay: (Track) -> Unit,
    onRate: (Track, Int) -> Unit,
    onAddToPlaylist: (Track) -> Unit,
    modifier: Modifier = Modifier,
) {
    if (tracks.isEmpty()) {
        Column(
            modifier = modifier.fillMaxWidth().padding(24.dp),
            horizontalAlignment = Alignment.CenterHorizontally,
        ) {
            Text("No tracks match the current filter.")
        }
        return
    }
    LazyColumn(
        modifier = modifier.fillMaxSize().weight(1f),
        contentPadding = PaddingValues(12.dp),
        verticalArrangement = Arrangement.spacedBy(4.dp),
    ) {
        items(tracks, key = { it.id }) { track ->
            TrackRow(track, onPlay, onRate, onAddToPlaylist)
            Divider(thickness = 0.5.dp)
        }
    }
}

@Composable
private fun TrackRow(
    track: Track,
    onPlay: (Track) -> Unit,
    onRate: (Track, Int) -> Unit,
    onAddToPlaylist: (Track) -> Unit,
) {
    Row(
        modifier = Modifier.fillMaxWidth().padding(vertical = 4.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Column(modifier = Modifier.weight(1f)) {
            Text(
                text = track.title,
                style = MaterialTheme.typography.bodyLarge,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
            Text(
                text = "${track.artist} — ${track.album}",
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurface.copy(alpha = 0.7f),
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
            Text(
                text = "${formatDuration(track.durationMs)}${if (track.playCount > 0) " · ${track.playCount} plays" else ""}",
                style = MaterialTheme.typography.labelSmall,
                color = MaterialTheme.colorScheme.onSurface.copy(alpha = 0.55f),
            )
        }
        StarRating(rating = track.rating, onRatingChange = { onRate(track, it) }, starSize = 15.dp)
        IconButton(onClick = { onAddToPlaylist(track) }) {
            Icon(Icons.Filled.PlaylistAdd, contentDescription = "Add to playlist")
        }
        IconButton(onClick = { onPlay(track) }) {
            Icon(Icons.Filled.PlayArrow, contentDescription = "Play ${track.title}")
        }
    }
}

@Composable
private fun PlaylistRow(
    playlist: Playlist,
    selected: Boolean,
    onSelect: () -> Unit,
    onPlay: () -> Unit,
    onDelete: () -> Unit,
) {
    Row(
        modifier = Modifier.fillMaxWidth().padding(vertical = 4.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Column(
            modifier = Modifier.weight(1f).clickable(onClick = onSelect).padding(vertical = 4.dp),
        ) {
            Row(
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(4.dp),
            ) {
                if (selected) {
                    Icon(
                        imageVector = Icons.Filled.Check,
                        contentDescription = "Selected",
                        tint = MaterialTheme.colorScheme.primary,
                        modifier = Modifier.size(16.dp),
                    )
                }
                Text(
                    text = playlist.name,
                    style = MaterialTheme.typography.bodyLarge,
                    color = if (selected) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.onSurface,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
            }
            Text(
                text = "${playlist.trackIds.size} tracks${if (playlist.auto) " · Auto" else ""}",
                style = MaterialTheme.typography.bodySmall,
            )
        }
        IconButton(onClick = onDelete) {
            Icon(Icons.Filled.Delete, contentDescription = "Delete ${playlist.name}")
        }
        WinampBevelButton(label = "Play", onClick = onPlay, icon = Icons.Filled.PlayArrow)
    }
}

private enum class PlaylistFormat(val extension: String) {
    M3U("m3u"),
    XSPF("xspf"),
    PLS("pls"),
    SGPL("sgpl"),
}

private data class PlaylistExportRequest(
    val playlistId: String,
    val format: PlaylistFormat,
)

private data class ImportedPlaylist(
    val name: String,
    val trackIds: List<String>,
    val skipped: Int,
)

private data class PlaylistReference(
    val location: String,
    val trackId: String = "",
    val title: String = "",
)

private class PlaylistLibraryIndex(library: List<Track>) {
    private val byId = HashMap<String, Track>()
    private val byUri = HashMap<String, Track>()
    private val byPath = HashMap<String, Track>()
    private val byTitle = HashMap<String, Track>()
    private val byFileStem = HashMap<String, Track>()

    init {
        for (track in library) {
            if (track.id.isNotBlank()) byId.putIfAbsent(track.id, track)
            if (track.uri.isNotBlank()) byUri.putIfAbsent(track.uri, track)
            if (track.path.isNotBlank()) {
                byPath.putIfAbsent(normalizePath(track.path), track)
                val stem = titleFromFileName(fileNameOf(track.path))
                if (stem.isNotBlank()) byFileStem.putIfAbsent(stem.lowercase(Locale.ROOT), track)
            }
            val title = track.title.trim().lowercase(Locale.ROOT)
            if (title.isNotEmpty()) byTitle.putIfAbsent(title, track)
        }
    }

    fun resolve(reference: PlaylistReference, musicDir: File?): Track? {
        if (reference.trackId.isNotBlank()) {
            byId[reference.trackId]?.let { return it }
        }
        val location = reference.location.trim()
        if (location.isNotEmpty()) {
            byUri[location]?.let { return it }
            val resolvedPath = resolvePlaylistPath(location, musicDir)
            if (resolvedPath != null) {
                byPath[normalizePath(resolvedPath)]?.let { return it }
            }
            if (!location.contains("://")) {
                byPath[normalizePath(location)]?.let { return it }
            }
        }
        val candidates = LinkedHashSet<String>()
        addTitleCandidates(candidates, reference.title)
        val pathOrLocation = if (location.startsWith("file:", ignoreCase = true)) {
            Uri.parse(location).path.orEmpty()
        } else {
            location
        }
        val fileName = fileNameOf(pathOrLocation)
        if (fileName.isNotBlank()) {
            addTitleCandidates(candidates, titleFromFileName(fileName))
        }
        for (candidate in candidates) {
            val key = candidate.trim().lowercase(Locale.ROOT)
            if (key.isEmpty()) continue
            byTitle[key]?.let { return it }
            byFileStem[key]?.let { return it }
        }
        return null
    }
}

private fun parsePlaylistReferences(format: PlaylistFormat, text: String): List<PlaylistReference> =
    when (format) {
        PlaylistFormat.M3U -> parseM3uReferences(text)
        PlaylistFormat.PLS -> PlaylistCodecs.parsePls(text).map { PlaylistReference(location = it) }
        PlaylistFormat.XSPF -> PlaylistCodecs.parseXspf(text).map { PlaylistReference(location = it) }
        PlaylistFormat.SGPL -> SgplCodec.fromJson(text).entries.map { entry ->
            PlaylistReference(
                location = entry.path,
                trackId = entry.trackId,
                title = entry.title,
            )
        }
    }

private fun parseM3uReferences(text: String): List<PlaylistReference> {
    val references = mutableListOf<PlaylistReference>()
    var pendingTitle = ""
    for (rawLine in text.lineSequence()) {
        val line = rawLine.trim()
        if (line.isEmpty()) continue
        if (line.startsWith("#")) {
            if (line.startsWith("#EXTINF", ignoreCase = true)) {
                val comma = line.indexOf(',')
                if (comma >= 0) pendingTitle = line.substring(comma + 1).trim()
            }
            continue
        }
        references += PlaylistReference(location = line, title = pendingTitle)
        pendingTitle = ""
    }
    return references
}

private fun detectPlaylistFormat(mimeType: String, fileName: String, text: String): PlaylistFormat {
    val mime = mimeType.lowercase(Locale.ROOT).substringBefore(';').trim()
    val extension = fileName.substringAfterLast('.', "").lowercase(Locale.ROOT)
    when (extension) {
        "sgpl" -> return PlaylistFormat.SGPL
        "xspf" -> return PlaylistFormat.XSPF
        "pls" -> return PlaylistFormat.PLS
        "m3u", "m3u8" -> return PlaylistFormat.M3U
    }
    when (mime) {
        "application/json", "application/sgpl" -> return PlaylistFormat.SGPL
        "application/xspf+xml" -> return PlaylistFormat.XSPF
        "audio/x-mpegurl", "audio/mpegurl", "application/vnd.apple.mpegurl",
        "audio/m3u", "audio/x-m3u8" -> return PlaylistFormat.M3U
        "audio/x-scpls", "application/pls+xml" -> return PlaylistFormat.PLS
    }
    val trimmed = text.trimStart()
    if (trimmed.startsWith("{")) return PlaylistFormat.SGPL
    if (trimmed.startsWith("[playlist]", ignoreCase = true)) return PlaylistFormat.PLS
    if (trimmed.startsWith("<?xml", ignoreCase = true) ||
        trimmed.startsWith("<playlist", ignoreCase = true) ||
        trimmed.contains("http://xspf.org", ignoreCase = true) ||
        trimmed.contains("<trackList", ignoreCase = true)
    ) {
        return PlaylistFormat.XSPF
    }
    return PlaylistFormat.M3U
}

private fun buildPlaylistExport(format: PlaylistFormat, name: String, tracks: List<Track>): String =
    when (format) {
        PlaylistFormat.M3U -> buildM3uPlaylist(name, tracks)
        PlaylistFormat.XSPF -> PlaylistCodecs.exportXspf(name, tracks)
        PlaylistFormat.PLS -> PlaylistCodecs.exportPls(tracks)
        PlaylistFormat.SGPL -> SgplCodec.toJson(SgplCodec.fromTracks(name, tracks))
    }

private fun buildM3uPlaylist(name: String, tracks: List<Track>): String = buildString {
    append("#EXTM3U\n")
    val playlistName = m3uField(name)
    if (playlistName.isNotEmpty()) append("#PLAYLIST:").append(playlistName).append('\n')
    for (track in tracks) {
        val location = m3uField(track.path.ifBlank { track.uri })
        if (location.isEmpty()) continue
        val seconds = if (track.durationMs > 0) track.durationMs / 1000 else -1
        val artist = m3uField(track.artist.ifBlank { "Unknown artist" })
        val title = m3uField(track.title.ifBlank { titleFromFileName(fileNameOf(location)) })
        append("#EXTINF:").append(seconds).append(',').append(artist).append(" - ").append(title).append('\n')
        append(location).append('\n')
    }
}

private fun m3uField(value: String): String =
    value.replace('\r', ' ').replace('\n', ' ').trim()

private fun queryDisplayName(context: Context, uri: Uri): String {
    var name = ""
    try {
        context.contentResolver.query(
            uri,
            arrayOf(OpenableColumns.DISPLAY_NAME),
            null,
            null,
            null,
        )?.use { cursor ->
            if (cursor.moveToFirst()) {
                val index = cursor.getColumnIndex(OpenableColumns.DISPLAY_NAME)
                if (index >= 0) name = cursor.getString(index).orEmpty()
            }
        }
    } catch (_: Exception) {
    }
    return name.ifBlank {
        uri.lastPathSegment?.substringAfterLast('/')?.takeIf { it.isNotBlank() }
            ?: "Imported Playlist"
    }
}

private fun readBoundedPlaylistText(context: Context, uri: Uri): String {
    val input = context.contentResolver.openInputStream(uri)
        ?: throw IOException("Could not open playlist file")
    val bytes = input.use { stream ->
        val output = ByteArrayOutputStream()
        val buffer = ByteArray(16 * 1024)
        var total = 0
        while (true) {
            val read = stream.read(buffer)
            if (read < 0) break
            total += read
            if (total > MAX_PLAYLIST_BYTES) {
                throw IOException("Playlist is larger than ${MAX_PLAYLIST_BYTES / (1024 * 1024)} MiB")
            }
            output.write(buffer, 0, read)
        }
        output.toByteArray()
    }
    return String(bytes, Charsets.UTF_8).removePrefix("\uFEFF")
}

private fun writeBoundedPlaylistText(context: Context, uri: Uri, text: String) {
    val bytes = text.toByteArray(Charsets.UTF_8)
    if (bytes.size > MAX_PLAYLIST_BYTES) {
        throw IOException("Playlist export is larger than ${MAX_PLAYLIST_BYTES / (1024 * 1024)} MiB")
    }
    val output = runCatching { context.contentResolver.openOutputStream(uri, "wt") }.getOrNull()
        ?: runCatching { context.contentResolver.openOutputStream(uri, "w") }.getOrNull()
        ?: context.contentResolver.openOutputStream(uri)
        ?: throw IOException("Could not open export destination")
    output.use { stream -> stream.write(bytes) }
}

private fun playlistNameFromFileName(fileName: String): String {
    val base = fileName.trim().substringAfterLast('/').substringAfterLast('\\')
    return base.substringBeforeLast('.', base).trim().ifBlank { "Imported Playlist" }
}

private fun safePlaylistFileName(name: String): String {
    val cleaned = buildString(name.length) {
        for (c in name.trim()) {
            append(if (c.isLetterOrDigit() || c == '-' || c == '_' || c == ' ') c else '_')
        }
    }.trim().take(80)
    return cleaned.ifBlank { "playlist" }
}

private fun resolvePlaylistPath(location: String, musicDir: File?): String? {
    val raw = location.trim()
    if (raw.isEmpty()) return null
    if (raw.startsWith("file:", ignoreCase = true)) {
        return Uri.parse(raw).path?.takeIf { it.isNotBlank() }
    }
    if (raw.contains("://")) return null
    val normalizedSeparators = raw.replace('\\', '/')
    return if (normalizedSeparators.startsWith("/")) {
        normalizePath(normalizedSeparators)
    } else {
        musicDir?.let { normalizePath("${it.absolutePath}/$normalizedSeparators") }
    }
}

private fun normalizePath(path: String): String {
    val cleaned = path.trim().replace('\\', '/')
    if (cleaned.isEmpty()) return ""
    val absolute = cleaned.startsWith("/")
    val parts = ArrayDeque<String>()
    for (part in cleaned.split('/')) {
        when (part) {
            "", "." -> Unit
            ".." -> if (parts.isNotEmpty()) parts.removeLast()
            else -> parts.addLast(part)
        }
    }
    val joined = parts.joinToString("/")
    return when {
        absolute -> "/$joined"
        joined.isEmpty() -> ""
        else -> joined
    }
}

private fun fileNameOf(path: String): String =
    path.trim()
        .substringBefore('?')
        .substringBefore('#')
        .substringAfterLast('/')
        .substringAfterLast('\\')

private fun titleFromFileName(fileName: String): String =
    fileName.trim().substringBeforeLast('.', fileName.trim()).trim()

private fun addTitleCandidates(out: MutableSet<String>, raw: String) {
    val trimmed = raw.trim()
    if (trimmed.isEmpty()) return
    out += trimmed
    val separator = trimmed.indexOf(" - ")
    if (separator > 0) {
        out += trimmed.substring(separator + 3).trim()
        out += trimmed.substring(0, separator).trim()
    }
}

private fun isAdvancedQuery(query: String): Boolean {
    if (query.isEmpty()) return false
    if (query.any { it == ':' || it == '<' || it == '>' }) return true
    return query.split(Regex("\\s+")).any { it.equals("AND", ignoreCase = true) }
}
