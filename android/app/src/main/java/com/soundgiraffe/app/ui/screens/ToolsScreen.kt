package com.soundgiraffe.app.ui.screens

import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Surface
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.media3.session.MediaController
import com.soundgiraffe.app.data.Bookmark
import com.soundgiraffe.app.data.BookmarkStore
import com.soundgiraffe.app.data.LibraryRepository
import com.soundgiraffe.app.data.PartyConfig
import com.soundgiraffe.app.data.PartyEngine
import com.soundgiraffe.app.data.PartyState
import com.soundgiraffe.app.data.SleepTimerStore
import com.soundgiraffe.app.data.Track
import com.soundgiraffe.app.ui.PlayerSnapshot
import com.soundgiraffe.app.ui.theme.LcdPanel
import com.soundgiraffe.app.ui.theme.LocalSkinColors
import com.soundgiraffe.app.ui.theme.WinampBevelButton
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

private const val MAX_VISIBLE_BOOKMARKS = 100

@Composable
fun ToolsScreen(
    repository: LibraryRepository,
    controller: MediaController?,
    state: PlayerSnapshot,
    modifier: Modifier = Modifier,
) {
    val context = LocalContext.current
    val colors = LocalSkinColors.current
    val scope = rememberCoroutineScope()
    var status by remember { mutableStateOf("") }
    val currentTrackId = state.mediaId.trim()

    var bookmarks by remember { mutableStateOf(emptyList<Bookmark>()) }
    var bookmarkLabel by remember { mutableStateOf("") }
    var jumpTimeText by remember { mutableStateOf("") }

    LaunchedEffect(currentTrackId) {
        bookmarks = if (currentTrackId.isBlank()) {
            emptyList()
        } else {
            withContext(Dispatchers.IO) {
                runCatching { BookmarkStore.forTrack(context, currentTrackId) }
                    .getOrDefault(emptyList())
            }
        }
    }

    fun reloadBookmarks() {
        bookmarks = if (currentTrackId.isBlank()) {
            emptyList()
        } else {
            runCatching { BookmarkStore.forTrack(context, currentTrackId) }
                .getOrDefault(emptyList())
        }
    }

    fun seekPlayer(targetMs: Long, description: String) {
        val ctrl = controller
        if (ctrl == null) {
            status = "Player is not connected"
            return
        }
        val safeTarget = targetMs.coerceAtLeast(0L)
        val clamped = if (state.durationMs > 0L) {
            safeTarget.coerceIn(0L, state.durationMs)
        } else {
            safeTarget
        }
        runCatching { ctrl.seekTo(clamped) }
            .onSuccess { status = "Jumped to $description (${BookmarkStore.formatTime(clamped)})" }
            .onFailure { status = "Seek failed" }
    }

    fun addBookmarkAtCurrentPosition() {
        if (currentTrackId.isBlank()) {
            status = "Play a track to add bookmarks"
            return
        }
        val position = state.positionMs.coerceAtLeast(0L)
        val label = bookmarkLabel.trim().ifEmpty {
            "Bookmark ${BookmarkStore.formatTime(position)}"
        }
        val added = runCatching {
            BookmarkStore.add(context, currentTrackId, label, position)
        }.getOrNull()
        if (added == null) {
            status = "Could not save bookmark"
        } else {
            bookmarkLabel = ""
            reloadBookmarks()
            status = "Bookmark added at ${BookmarkStore.formatTime(added.positionMs)}"
        }
    }

    fun removeBookmark(bookmark: Bookmark) {
        val removed = runCatching { BookmarkStore.remove(context, bookmark.id) }
            .getOrDefault(false)
        reloadBookmarks()
        status = if (removed) {
            "Deleted bookmark \"${bookmark.label}\""
        } else {
            "Bookmark not found"
        }
    }

    fun jumpToBookmark(bookmark: Bookmark) {
        seekPlayer(bookmark.positionMs, bookmark.label.ifBlank { "bookmark" })
    }

    var sleepDeadline by remember { mutableStateOf(SleepTimerStore.deadlineMs(context)) }
    var sleepRemaining by remember { mutableStateOf(SleepTimerStore.remainingMs(context)) }
    var sleepRefresh by remember { mutableStateOf(0) }
    val latestController by rememberUpdatedState(controller)

    LaunchedEffect(context, sleepRefresh) {
        while (isActive) {
            val deadline = SleepTimerStore.deadlineMs(context)
            sleepDeadline = deadline
            sleepRemaining = SleepTimerStore.remainingMs(context)
            if (deadline > 0L && SleepTimerStore.isExpired(context)) {
                runCatching { latestController?.pause() }
                SleepTimerStore.cancel(context)
                sleepDeadline = 0L
                sleepRemaining = 0L
                status = "Sleep timer expired — playback paused"
            }
            delay(1_000L)
        }
    }

    var partyConfig by remember { mutableStateOf(PartyConfig()) }
    var partyState by remember { mutableStateOf(PartyState()) }
    var tracks by remember { mutableStateOf(emptyList<Track>()) }
    var suggestion by remember { mutableStateOf<Track?>(null) }
    var partyStatus by remember { mutableStateOf("") }

    LaunchedEffect(repository) {
        val loaded = withContext(Dispatchers.IO) {
            val stored = runCatching { PartyEngine.load(context) }.getOrDefault(PartyState())
            val localTracks = runCatching { repository.loadLocalTracks() }
                .getOrDefault(emptyList())
            stored to localTracks
        }
        partyState = loaded.first
        tracks = loaded.second
        partyStatus = if (loaded.second.isEmpty()) {
            "No local tracks found"
        } else {
            "Loaded ${loaded.second.size} track${if (loaded.second.size == 1) "" else "s"}"
        }
    }

    LaunchedEffect(tracks, partyState, partyConfig) {
        val localTracks = tracks
        if (localTracks.isEmpty()) {
            suggestion = null
            return@LaunchedEffect
        }
        val snapshot = partyState.copy(
            history = partyState.history.toList(),
            playedAt = partyState.playedAt.toMap(),
        )
        suggestion = runCatching {
            PartyEngine.nextTrack(localTracks, snapshot, partyConfig, System.currentTimeMillis())
        }.getOrNull()
    }

    fun clearPartyHistory() {
        val cleared = PartyState()
        partyState = cleared
        partyStatus = "Party history cleared"
        scope.launch {
            withContext(Dispatchers.IO) {
                runCatching { PartyEngine.save(context, cleared) }
            }
        }
    }

    Column(
        modifier = modifier
            .fillMaxSize()
            .verticalScroll(rememberScrollState())
            .padding(12.dp),
        verticalArrangement = Arrangement.spacedBy(10.dp),
    ) {
        LcdPanel(
            title = "TOOLS",
            subtitle = "Bookmarks · Sleep Timer · Party Mode",
            status = status,
            readout = if (currentTrackId.isBlank()) "NO TRACK" else "TRACK ${currentTrackId.take(8)}",
        )

        ToolsSectionCard(title = "BOOKMARKS") {
            Text(
                text = if (currentTrackId.isBlank()) {
                    "Play a track to add and jump to bookmarks."
                } else {
                    "Current track · ${BookmarkStore.formatTime(state.positionMs)}"
                },
                style = MaterialTheme.typography.bodySmall,
                color = colors.text.copy(alpha = 0.72f),
            )
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.spacedBy(6.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                OutlinedTextField(
                    value = bookmarkLabel,
                    onValueChange = { if (it.length <= 64) bookmarkLabel = it },
                    singleLine = true,
                    label = { Text("Bookmark label") },
                    modifier = Modifier.weight(1f),
                )
                WinampBevelButton(
                    label = "Add",
                    onClick = { addBookmarkAtCurrentPosition() },
                    enabled = currentTrackId.isNotBlank(),
                )
            }
            if (bookmarks.isEmpty()) {
                Text(
                    text = if (currentTrackId.isBlank()) {
                        "No active track."
                    } else {
                        "No bookmarks for this track yet."
                    },
                    style = MaterialTheme.typography.bodySmall,
                    color = colors.text.copy(alpha = 0.7f),
                )
            } else {
                val visibleBookmarks = bookmarks.take(MAX_VISIBLE_BOOKMARKS)
                for (bookmark in visibleBookmarks) {
                    Row(
                        modifier = Modifier.fillMaxWidth(),
                        horizontalArrangement = Arrangement.spacedBy(6.dp),
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        Column(modifier = Modifier.weight(1f)) {
                            Text(
                                text = bookmark.label.ifBlank { "Bookmark" },
                                style = MaterialTheme.typography.bodyMedium,
                                color = colors.text,
                                maxLines = 1,
                                overflow = TextOverflow.Ellipsis,
                            )
                            Text(
                                text = BookmarkStore.formatTime(bookmark.positionMs),
                                style = MaterialTheme.typography.labelSmall,
                                color = colors.accent,
                                fontFamily = FontFamily.Monospace,
                            )
                        }
                        WinampBevelButton(
                            label = "Jump",
                            onClick = { jumpToBookmark(bookmark) },
                            enabled = controller != null,
                        )
                        WinampBevelButton(
                            label = "Delete",
                            onClick = { removeBookmark(bookmark) },
                        )
                    }
                }
                if (bookmarks.size > visibleBookmarks.size) {
                    Text(
                        text = "+${bookmarks.size - visibleBookmarks.size} more bookmark(s)",
                        style = MaterialTheme.typography.labelSmall,
                        color = colors.text.copy(alpha = 0.65f),
                    )
                }
            }
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.spacedBy(6.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                OutlinedTextField(
                    value = jumpTimeText,
                    onValueChange = { if (it.length <= 24) jumpTimeText = it },
                    singleLine = true,
                    label = { Text("Jump to time") },
                    placeholder = { Text("MM:SS or HH:MM:SS") },
                    modifier = Modifier.weight(1f),
                )
                WinampBevelButton(
                    label = "Jump",
                    onClick = {
                        val target = BookmarkStore.parseTime(jumpTimeText)
                        if (target == null) {
                            status = "Invalid time. Use SS, MM:SS, or HH:MM:SS"
                        } else {
                            seekPlayer(target, BookmarkStore.formatTime(target))
                        }
                    },
                    enabled = jumpTimeText.isNotBlank(),
                )
            }
        }

        ToolsSectionCard(title = "SLEEP TIMER") {
            Text(
                text = if (sleepDeadline > 0L) {
                    "Remaining ${SleepTimerStore.formatRemaining(sleepRemaining)}"
                } else {
                    "No sleep timer"
                },
                style = MaterialTheme.typography.titleMedium,
                color = colors.accent,
                fontFamily = FontFamily.Monospace,
            )
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.spacedBy(6.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                for (minutes in listOf(5, 15, 30, 60)) {
                    WinampBevelButton(
                        label = "$minutes min",
                        onClick = {
                            val deadline = SleepTimerStore.setTimer(context, minutes)
                            sleepDeadline = deadline
                            sleepRemaining = SleepTimerStore.remainingMs(context)
                            sleepRefresh += 1
                            status = "Sleep timer set for $minutes min"
                        },
                        modifier = Modifier.weight(1f),
                    )
                }
            }
            WinampBevelButton(
                label = "Cancel timer",
                onClick = {
                    SleepTimerStore.cancel(context)
                    sleepDeadline = 0L
                    sleepRemaining = 0L
                    sleepRefresh += 1
                    status = "Sleep timer cancelled"
                },
                enabled = sleepDeadline > 0L,
                modifier = Modifier.fillMaxWidth(),
            )
        }

        ToolsSectionCard(title = "PARTY MODE") {
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.SpaceBetween,
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Text(
                    text = "Enable Party Mode",
                    style = MaterialTheme.typography.bodyMedium,
                    color = colors.text,
                )
                Switch(
                    checked = partyConfig.enabled,
                    onCheckedChange = { enabled ->
                        partyConfig = partyConfig.copy(enabled = enabled)
                        partyStatus = if (enabled) "Party mode enabled" else "Party mode disabled"
                    },
                )
            }
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.spacedBy(6.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Text(
                    text = "Min rating",
                    style = MaterialTheme.typography.bodyMedium,
                    color = colors.text,
                    modifier = Modifier.weight(1f),
                )
                WinampBevelButton(
                    label = "-",
                    onClick = {
                        partyConfig = partyConfig.copy(
                            minRating = (partyConfig.minRating - 1).coerceIn(0, 5),
                        )
                    },
                    enabled = partyConfig.minRating > 0,
                )
                Text(
                    text = "${partyConfig.minRating} / 5",
                    style = MaterialTheme.typography.labelLarge,
                    color = colors.accent,
                    fontFamily = FontFamily.Monospace,
                )
                WinampBevelButton(
                    label = "+",
                    onClick = {
                        partyConfig = partyConfig.copy(
                            minRating = (partyConfig.minRating + 1).coerceIn(0, 5),
                        )
                    },
                    enabled = partyConfig.minRating < 5,
                )
            }
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.spacedBy(6.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Text(
                    text = "Max repeat artist gap",
                    style = MaterialTheme.typography.bodyMedium,
                    color = colors.text,
                    modifier = Modifier.weight(1f),
                )
                WinampBevelButton(
                    label = "-",
                    onClick = {
                        partyConfig = partyConfig.copy(
                            maxRepeatArtistGap = (partyConfig.maxRepeatArtistGap - 1).coerceIn(0, 20),
                        )
                    },
                    enabled = partyConfig.maxRepeatArtistGap > 0,
                )
                Text(
                    text = "${partyConfig.maxRepeatArtistGap}",
                    style = MaterialTheme.typography.labelLarge,
                    color = colors.accent,
                    fontFamily = FontFamily.Monospace,
                )
                WinampBevelButton(
                    label = "+",
                    onClick = {
                        partyConfig = partyConfig.copy(
                            maxRepeatArtistGap = (partyConfig.maxRepeatArtistGap + 1).coerceIn(0, 20),
                        )
                    },
                    enabled = partyConfig.maxRepeatArtistGap < 20,
                )
            }
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.SpaceBetween,
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Text(
                    text = "History: ${partyState.history.size} play(s)",
                    style = MaterialTheme.typography.bodyMedium,
                    color = colors.text,
                    modifier = Modifier.weight(1f),
                )
                WinampBevelButton(
                    label = "Clear history",
                    onClick = { clearPartyHistory() },
                    enabled = partyState.history.isNotEmpty() || partyState.playedAt.isNotEmpty(),
                )
            }
            val nextSuggestion = suggestion
            Text(
                text = "NEXT SUGGESTION",
                style = MaterialTheme.typography.labelSmall,
                fontWeight = FontWeight.SemiBold,
                color = colors.text.copy(alpha = 0.7f),
            )
            Text(
                text = when {
                    tracks.isEmpty() -> "No local tracks loaded."
                    nextSuggestion == null -> "No suggestion available."
                    else -> "${nextSuggestion.title} — ${nextSuggestion.artist}"
                },
                style = MaterialTheme.typography.bodyMedium,
                color = colors.text,
                maxLines = 3,
                overflow = TextOverflow.Ellipsis,
            )
            if (nextSuggestion != null) {
                Text(
                    text = "Rating ${nextSuggestion.rating}/5 · plays ${nextSuggestion.playCount} · " +
                        nextSuggestion.genre.ifBlank { "Unknown genre" },
                    style = MaterialTheme.typography.labelSmall,
                    color = colors.text.copy(alpha = 0.68f),
                )
            }
            if (!partyConfig.enabled) {
                Text(
                    text = "Party Mode is off — suggestions follow library order.",
                    style = MaterialTheme.typography.labelSmall,
                    color = colors.text.copy(alpha = 0.65f),
                )
            }
            if (partyStatus.isNotBlank()) {
                Text(
                    text = partyStatus,
                    style = MaterialTheme.typography.labelSmall,
                    color = colors.accent,
                )
            }
        }
    }
}

@Composable
private fun ToolsSectionCard(
    title: String,
    content: @Composable ColumnScope.() -> Unit,
) {
    val colors = LocalSkinColors.current
    val shape = RoundedCornerShape(if (colors.squared) 3.dp else 14.dp)
    Surface(
        modifier = Modifier.fillMaxWidth(),
        shape = shape,
        color = colors.raised,
        border = BorderStroke(1.dp, colors.outline.copy(alpha = 0.75f)),
    ) {
        Column(
            modifier = Modifier.padding(12.dp),
            verticalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            Text(
                text = title,
                style = MaterialTheme.typography.labelLarge,
                fontWeight = FontWeight.SemiBold,
                color = colors.text,
                letterSpacing = 1.4.sp,
            )
            content()
        }
    }
}
