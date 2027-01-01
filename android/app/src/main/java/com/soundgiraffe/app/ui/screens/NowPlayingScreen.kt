package com.soundgiraffe.app.ui.screens

import android.content.Context
import android.net.Uri
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.VolumeDown
import androidx.compose.material.icons.automirrored.filled.VolumeUp
import androidx.compose.material.icons.filled.MusicNote
import androidx.compose.material.icons.filled.Pause
import androidx.compose.material.icons.filled.PlayArrow
import androidx.compose.material.icons.filled.Repeat
import androidx.compose.material.icons.filled.RepeatOne
import androidx.compose.material.icons.filled.Shuffle
import androidx.compose.material.icons.filled.SkipNext
import androidx.compose.material.icons.filled.SkipPrevious
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Slider
import androidx.compose.material3.SliderDefaults
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.lerp
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.media3.common.Player
import androidx.media3.session.MediaController
import com.soundgiraffe.app.data.LibraryRepository
import com.soundgiraffe.app.data.LrcParser
import com.soundgiraffe.app.data.formatDuration
import com.soundgiraffe.app.ui.PlayerSnapshot
import com.soundgiraffe.app.ui.theme.LcdPanel
import com.soundgiraffe.app.ui.theme.LocalSkinColors
import com.soundgiraffe.app.ui.theme.SkinColors
import com.soundgiraffe.app.ui.theme.SpectrumBars
import com.soundgiraffe.app.ui.theme.WinampBevelButton
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

private val LRC_TAG = Regex("\\[(?:\\d{1,2}:\\d{1,2}(?:[.:]\\d{1,3})?|[a-zA-Z]+:[^\\]]*)]")

private fun stripLrcTimestamps(raw: String): String =
    raw.lineSequence()
        .map { LRC_TAG.replace(it, "").trim() }
        .filter { it.isNotEmpty() }
        .joinToString("\n")

private suspend fun fetchTrackLyrics(
    repository: LibraryRepository,
    artist: String,
    title: String,
    album: String,
    durationSec: Int,
    uri: String,
    force: Boolean,
): String? = withContext(Dispatchers.IO) {
    try {
        val path = repository.localPathForUri(uri)
        repository.fetchLyrics(
            artist = artist,
            title = title,
            album = album,
            durationSec = durationSec,
            path = path.orEmpty(),
            force = force,
        )
    } catch (e: kotlinx.coroutines.CancellationException) {
        throw e
    } catch (_: Throwable) {
        null
    }
}

private fun trackFormatLabel(uri: String): String {
    if (uri.isBlank()) return "NO TRACK"
    if (uri.startsWith("http", ignoreCase = true)) return "STREAM"
    val clean = uri.substringBefore('?').substringBefore('#')
    val ext = clean.substringAfterLast('.', "").uppercase()
    return when (ext) {
        "" -> "LOCAL AUDIO"
        "M4A", "AAC" -> "AAC"
        else -> ext.take(7)
    }
}

@Composable
fun NowPlayingScreen(
    state: PlayerSnapshot,
    controller: MediaController?,
    modifier: Modifier = Modifier,
    context: Context = LocalContext.current,
) {
    val colors = LocalSkinColors.current
    val repository = remember(context) { LibraryRepository(context) }
    val subtitle = listOf(state.artist, state.album).filter { it.isNotBlank() }.joinToString(" — ")
    val status = buildString {
        append(if (state.isPlaying) "PLAY" else "PAUSED")
        if (state.durationMs > 0) {
            append("  ${formatDuration(state.positionMs)} / ${formatDuration(state.durationMs)}")
        }
        if (state.shuffle) append("  SHUFFLE")
        when (state.repeatMode) {
            Player.REPEAT_MODE_ONE -> append("  REPEAT 1")
            Player.REPEAT_MODE_ALL -> append("  REPEAT ALL")
        }
    }

    val artwork by produceState<ImageBitmap?>(
        initialValue = null,
        state.uri,
        state.artist,
        state.title,
        state.album,
        context,
    ) {
        value = null
        val uri = state.uri
        if (uri.isBlank()) return@produceState
        val embedded = withContext(Dispatchers.IO) {
            runCatching { repository.loadEmbeddedArtwork(context, Uri.parse(uri)) }.getOrNull()
        }
        if (embedded != null) {
            value = embedded
            return@produceState
        }
        val artist = state.artist.trim()
        val title = state.title.trim()
        val album = state.album.trim()
        if (artist.isEmpty() || title.isEmpty() || album.isEmpty()) return@produceState
        value = withContext(Dispatchers.IO) {
            runCatching {
                repository.fetchRemoteArtwork(context, artist, title, album)?.asImageBitmap()
            }.getOrNull()
        }
    }

    val scope = rememberCoroutineScope()
    var showWaveform by remember { mutableStateOf(false) }
    var lyrics by remember { mutableStateOf<String?>(null) }
    var lyricsLoading by remember { mutableStateOf(false) }
    var lyricsError by remember { mutableStateOf<String?>(null) }
    val trackKey = "${state.uri}\u0000${state.title}\u0000${state.artist}"
    val currentTrackKey by rememberUpdatedState(trackKey)
    val syncedLines = remember(lyrics) { lyrics?.let { LrcParser.parse(it) }.orEmpty() }
    val plainLyrics = remember(lyrics) { lyrics?.let { stripLrcTimestamps(it) } }
    val activeLyricIndex = if (syncedLines.isNotEmpty()) {
        LrcParser.activeLineIndex(syncedLines, state.positionMs)
    } else {
        null
    }
    val lyricListState = rememberLazyListState()
    LaunchedEffect(activeLyricIndex, syncedLines.size, state.uri) {
        if (activeLyricIndex != null && syncedLines.isNotEmpty()) {
            lyricListState.animateScrollToItem(activeLyricIndex.coerceIn(0, syncedLines.lastIndex))
        } else if (syncedLines.isEmpty()) {
            lyricListState.scrollToItem(0)
        }
    }

    LaunchedEffect(state.uri, state.title, state.artist, state.album) {
        lyrics = null
        lyricsError = null
        lyricsLoading = false
        val uri = state.uri
        val title = state.title
        val artist = state.artist
        val album = state.album
        if (uri.isBlank() && title.isBlank()) return@LaunchedEffect
        if (!repository.autoLyricsEnabled()) return@LaunchedEffect
        val fetchKey = "$uri\u0000$title\u0000$artist"
        val durationSec = (state.durationMs / 1000L).toInt()
        lyricsLoading = true
        val fetched = fetchTrackLyrics(
            repository = repository,
            artist = artist,
            title = title,
            album = album,
            durationSec = durationSec,
            uri = uri,
            force = false,
        )
        if (currentTrackKey != fetchKey) return@LaunchedEffect
        lyricsLoading = false
        if (!fetched.isNullOrBlank()) {
            lyrics = fetched
        }
    }

    val heroShape = RoundedCornerShape(if (colors.squared) 2.dp else 20.dp)
    val cardShape = RoundedCornerShape(if (colors.squared) 2.dp else 18.dp)
    val artShape = RoundedCornerShape(if (colors.squared) 2.dp else 16.dp)
    val topBarShape = RoundedCornerShape(if (colors.squared) 2.dp else 16.dp)
    val art = artwork

    if (showWaveform) {
        WaveformScreen(
            controller = controller,
            repository = repository,
            onBack = { showWaveform = false },
            modifier = modifier.fillMaxSize(),
        )
        return
    }

    Column(
        modifier = modifier
            .fillMaxSize()
            .verticalScroll(rememberScrollState())
            .padding(
                horizontal = if (colors.squared) 12.dp else 16.dp,
                vertical = if (colors.squared) 10.dp else 14.dp,
            ),
        verticalArrangement = Arrangement.spacedBy(if (colors.squared) 10.dp else 14.dp),
    ) {
        Surface(
            modifier = Modifier.fillMaxWidth(),
            shape = topBarShape,
            color = colors.header,
            border = cardBorder(colors, 0.8f),
            shadowElevation = if (colors.squared) 0.dp else 1.dp,
        ) {
            Row(
                modifier = Modifier.fillMaxWidth().padding(horizontal = 14.dp, vertical = 10.dp),
                horizontalArrangement = Arrangement.SpaceBetween,
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Row(
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    Box(
                        modifier = Modifier
                            .size(8.dp)
                            .clip(if (colors.squared) RoundedCornerShape(1.dp) else CircleShape)
                            .background(colors.accent)
                    )
                    Text(
                        text = "NOW PLAYING",
                        style = MaterialTheme.typography.titleSmall,
                        color = colors.text,
                        fontWeight = FontWeight.Bold,
                        letterSpacing = 1.8.sp,
                    )
                }
                Row(
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(6.dp),
                ) {
                    WinampBevelButton(
                        label = "Waveform",
                        onClick = { showWaveform = !showWaveform },
                        active = showWaveform,
                    )
                    InfoChip(
                        label = if (state.isPlaying) "PLAYING" else "PAUSED",
                        tint = if (state.isPlaying) colors.accent else colors.gold,
                    )
                }
            }
        }

        Surface(
            modifier = Modifier.fillMaxWidth(),
            shape = heroShape,
            color = Color.Transparent,
            border = cardBorder(colors, 0.85f),
            shadowElevation = if (colors.squared) 0.dp else 3.dp,
        ) {
            Column(
                modifier = Modifier
                    .fillMaxWidth()
                    .background(
                        Brush.linearGradient(
                            if (colors.squared) {
                                listOf(colors.raised, colors.raised, colors.panel)
                            } else {
                                listOf(
                                    lerp(colors.raised, colors.chrome, 0.55f),
                                    colors.raised,
                                    lerp(colors.raised, colors.gold, 0.10f),
                                )
                            }
                        )
                    )
                    .padding(if (colors.squared) 14.dp else 18.dp),
                horizontalAlignment = Alignment.CenterHorizontally,
                verticalArrangement = Arrangement.spacedBy(if (colors.squared) 10.dp else 12.dp),
            ) {
                Surface(
                    modifier = Modifier.size(if (colors.squared) 184.dp else 210.dp),
                    shape = artShape,
                    color = colors.lcd_bg,
                    border = cardBorder(colors, 0.85f),
                    shadowElevation = if (colors.squared) 0.dp else 8.dp,
                ) {
                    if (art != null) {
                        Image(
                            bitmap = art,
                            contentDescription = "Album artwork",
                            contentScale = ContentScale.Crop,
                            modifier = Modifier.fillMaxSize(),
                        )
                    } else {
                        Box(
                            modifier = Modifier
                                .fillMaxSize()
                                .background(
                                    Brush.linearGradient(
                                        listOf(
                                            lerp(colors.lcd_bg, colors.accent, 0.28f),
                                            colors.lcd_bg,
                                        )
                                    )
                                ),
                            contentAlignment = Alignment.Center,
                        ) {
                            Icon(
                                imageVector = Icons.Filled.MusicNote,
                                contentDescription = "No album artwork",
                                tint = colors.lcd_fg.copy(alpha = 0.72f),
                                modifier = Modifier.size(72.dp),
                            )
                        }
                    }
                }

                Text(
                    text = state.title.ifBlank { "Nothing playing" },
                    style = MaterialTheme.typography.headlineSmall,
                    color = colors.text,
                    fontWeight = FontWeight.Bold,
                    textAlign = TextAlign.Center,
                    maxLines = 2,
                    overflow = TextOverflow.Ellipsis,
                )
                Text(
                    text = listOf(state.artist, state.album)
                        .filter { it.isNotBlank() }
                        .joinToString("  ·  ")
                        .ifBlank { "Pick a track from your library" },
                    style = MaterialTheme.typography.bodyMedium,
                    color = colors.text.copy(alpha = 0.68f),
                    textAlign = TextAlign.Center,
                    maxLines = 2,
                    overflow = TextOverflow.Ellipsis,
                )
                Row(
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    InfoChip(label = trackFormatLabel(state.uri), tint = colors.lcd_fg)
                    InfoChip(label = colors.displayName, tint = colors.gold)
                }
            }
        }

        LcdTitlePanel(
            title = state.title,
            subtitle = subtitle,
            status = status,
            readout = "${trackFormatLabel(state.uri)} · ${if (state.isPlaying) "STEREO" else "STANDBY"}",
        )

        SpectrumBars(
            playing = state.isPlaying,
            barCount = if (colors.squared) 20 else 24,
            height = if (colors.squared) 60.dp else 68.dp,
        )

        Surface(
            modifier = Modifier.fillMaxWidth(),
            shape = cardShape,
            color = colors.raised,
            border = cardBorder(colors, 0.82f),
            shadowElevation = if (colors.squared) 0.dp else 1.dp,
        ) {
            Column(
                modifier = Modifier.padding(horizontal = 14.dp, vertical = 12.dp),
                verticalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                Slider(
                    value = state.positionMs.coerceIn(0L, state.durationMs.coerceAtLeast(1L)).toFloat(),
                    valueRange = 0f..state.durationMs.coerceAtLeast(1L).toFloat(),
                    enabled = state.durationMs > 0,
                    onValueChange = { controller?.seekTo(it.toLong()) },
                    colors = SliderDefaults.colors(
                        thumbColor = colors.accent,
                        activeTrackColor = colors.accent,
                        inactiveTrackColor = colors.outline.copy(alpha = 0.6f),
                        disabledThumbColor = colors.accent.copy(alpha = 0.4f),
                        disabledActiveTrackColor = colors.accent.copy(alpha = 0.4f),
                        disabledInactiveTrackColor = colors.outline.copy(alpha = 0.35f),
                    ),
                )
                Row(
                    modifier = Modifier.fillMaxWidth().padding(horizontal = 2.dp),
                    horizontalArrangement = Arrangement.SpaceBetween,
                ) {
                    Text(
                        text = formatDuration(state.positionMs),
                        style = MaterialTheme.typography.labelMedium,
                        color = if (colors.squared) colors.accent else colors.gold,
                        fontWeight = FontWeight.SemiBold,
                    )
                    Text(
                        text = formatDuration(state.durationMs),
                        style = MaterialTheme.typography.labelMedium,
                        color = colors.text.copy(alpha = 0.6f),
                    )
                }

                Row(
                    modifier = Modifier.fillMaxWidth().padding(vertical = 4.dp),
                    horizontalArrangement = Arrangement.SpaceEvenly,
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    TransportButton(
                        icon = Icons.Filled.Shuffle,
                        contentDescription = "Shuffle",
                        onClick = { controller?.shuffleModeEnabled = !state.shuffle },
                        active = state.shuffle,
                    )
                    TransportButton(
                        icon = Icons.Filled.SkipPrevious,
                        contentDescription = "Previous track",
                        onClick = { controller?.seekToPrevious() },
                    )
                    TransportButton(
                        icon = if (state.isPlaying) Icons.Filled.Pause else Icons.Filled.PlayArrow,
                        contentDescription = if (state.isPlaying) "Pause" else "Play",
                        onClick = { if (state.isPlaying) controller?.pause() else controller?.play() },
                        primary = true,
                        size = 64.dp,
                    )
                    TransportButton(
                        icon = Icons.Filled.SkipNext,
                        contentDescription = "Next track",
                        onClick = { controller?.seekToNext() },
                    )
                    TransportButton(
                        icon = if (state.repeatMode == Player.REPEAT_MODE_ONE) Icons.Filled.RepeatOne
                        else Icons.Filled.Repeat,
                        contentDescription = when (state.repeatMode) {
                            Player.REPEAT_MODE_ONE -> "Repeat one"
                            Player.REPEAT_MODE_ALL -> "Repeat all"
                            else -> "Repeat off"
                        },
                        onClick = {
                            controller?.repeatMode = when (state.repeatMode) {
                                Player.REPEAT_MODE_OFF -> Player.REPEAT_MODE_ALL
                                Player.REPEAT_MODE_ALL -> Player.REPEAT_MODE_ONE
                                else -> Player.REPEAT_MODE_OFF
                            }
                        },
                        active = state.repeatMode != Player.REPEAT_MODE_OFF,
                    )
                }

                Row(
                    modifier = Modifier.fillMaxWidth(),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    Icon(
                        imageVector = if (state.volume <= 0f) Icons.AutoMirrored.Filled.VolumeDown else Icons.AutoMirrored.Filled.VolumeUp,
                        contentDescription = null,
                        tint = colors.text.copy(alpha = 0.7f),
                        modifier = Modifier.size(20.dp),
                    )
                    Slider(
                        value = state.volume,
                        valueRange = 0f..1f,
                        onValueChange = { controller?.setVolume(it) },
                        colors = SliderDefaults.colors(
                            thumbColor = colors.accent,
                            activeTrackColor = colors.accent,
                            inactiveTrackColor = colors.outline.copy(alpha = 0.6f),
                        ),
                        modifier = Modifier.weight(1f),
                    )
                    Text(
                        text = "${(state.volume * 100).toInt()}%",
                        style = MaterialTheme.typography.labelMedium,
                        color = colors.text.copy(alpha = 0.7f),
                        textAlign = TextAlign.End,
                        modifier = Modifier.widthIn(min = 36.dp),
                    )
                }
            }
        }

        Surface(
            modifier = Modifier.fillMaxWidth(),
            color = if (colors.squared) colors.panel else colors.raised,
            border = cardBorder(colors, 0.82f),
            shape = cardShape,
            shadowElevation = if (colors.squared) 0.dp else 1.dp,
        ) {
            Column(
                modifier = Modifier.padding(if (colors.squared) 12.dp else 16.dp),
                verticalArrangement = Arrangement.spacedBy(10.dp),
            ) {
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.SpaceBetween,
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Row(
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(6.dp),
                    ) {
                        Icon(
                            imageVector = Icons.Filled.MusicNote,
                            contentDescription = null,
                            tint = colors.gold,
                            modifier = Modifier.size(16.dp),
                        )
                        Text(
                            text = "LYRICS",
                            style = MaterialTheme.typography.labelLarge,
                            fontWeight = FontWeight.SemiBold,
                            color = colors.text,
                            letterSpacing = 1.4.sp,
                        )
                    }
                    Surface(
                        shape = RoundedCornerShape(if (colors.squared) 2.dp else 50.dp),
                        color = lerp(colors.panel, colors.gold, 0.16f),
                        border = BorderStroke(1.dp, colors.outline.copy(alpha = 0.55f)),
                    ) {
                        Text(
                            text = "CACHE · LRC · ID3 · LRCLIB · OVH",
                            modifier = Modifier.padding(horizontal = 8.dp, vertical = 3.dp),
                            style = MaterialTheme.typography.labelSmall,
                            color = colors.text.copy(alpha = 0.75f),
                            letterSpacing = 0.6.sp,
                        )
                    }
                }
                WinampBevelButton(
                    label = if (lyricsLoading) "Fetching…" else "Fetch Lyrics",
                    enabled = !lyricsLoading && state.title.isNotBlank(),
                    onClick = {
                        val artist = state.artist
                        val title = state.title
                        val album = state.album
                        val durationSec = (state.durationMs / 1000L).toInt()
                        val trackUri = state.uri
                        val fetchKey = trackKey
                        lyricsLoading = true
                        lyricsError = null
                        lyrics = null
                        scope.launch {
                            val fetched = fetchTrackLyrics(
                                repository = repository,
                                artist = artist,
                                title = title,
                                album = album,
                                durationSec = durationSec,
                                uri = trackUri,
                                force = true,
                            )
                            if (currentTrackKey != fetchKey) return@launch
                            lyricsLoading = false
                            if (fetched.isNullOrBlank()) {
                                lyricsError = "No lyrics found for this track."
                            } else {
                                lyrics = fetched
                            }
                        }
                    },
                    modifier = Modifier.fillMaxWidth(),
                )
                when {
                    lyricsLoading -> Text(
                        text = "Searching lyrics…",
                        style = MaterialTheme.typography.bodyMedium,
                        color = colors.text.copy(alpha = 0.72f),
                    )
                    lyricsError != null -> Text(
                        text = lyricsError.orEmpty(),
                        style = MaterialTheme.typography.bodyMedium,
                        color = colors.gold,
                        textAlign = TextAlign.Start,
                        modifier = Modifier.padding(top = 2.dp),
                    )
                    syncedLines.isNotEmpty() -> Surface(
                        shape = RoundedCornerShape(if (colors.squared) 2.dp else 12.dp),
                        color = colors.panel,
                        border = BorderStroke(1.dp, colors.outline.copy(alpha = 0.45f)),
                        modifier = Modifier.fillMaxWidth(),
                    ) {
                        LazyColumn(
                            state = lyricListState,
                            modifier = Modifier.fillMaxWidth().heightIn(max = 300.dp).padding(8.dp),
                            verticalArrangement = Arrangement.spacedBy(2.dp),
                        ) {
                            itemsIndexed(syncedLines) { index, line ->
                                val isActive = index == activeLyricIndex
                                Row(
                                    modifier = Modifier
                                        .fillMaxWidth()
                                        .background(
                                            if (isActive) colors.accent.copy(alpha = 0.16f) else Color.Transparent,
                                            RoundedCornerShape(if (colors.squared) 2.dp else 8.dp),
                                        )
                                        .clickable { controller?.seekTo(line.timeMs) }
                                        .padding(horizontal = 8.dp, vertical = 5.dp),
                                    verticalAlignment = Alignment.Top,
                                ) {
                                    Text(
                                        text = formatDuration(line.timeMs),
                                        style = MaterialTheme.typography.labelSmall.copy(
                                            fontFamily = FontFamily.Monospace,
                                        ),
                                        color = if (isActive) colors.accent else colors.text.copy(alpha = 0.45f),
                                        modifier = Modifier.widthIn(min = 44.dp),
                                    )
                                    Text(
                                        text = line.text,
                                        style = MaterialTheme.typography.bodyLarge.copy(
                                            fontFamily = FontFamily.Serif,
                                            lineHeight = 23.sp,
                                            fontWeight = if (isActive) FontWeight.Bold else FontWeight.Normal,
                                        ),
                                        color = if (isActive) colors.accent else colors.text.copy(alpha = 0.88f),
                                    )
                                }
                            }
                        }
                    }
                    plainLyrics != null -> Surface(
                        shape = RoundedCornerShape(if (colors.squared) 2.dp else 12.dp),
                        color = colors.panel,
                        border = BorderStroke(1.dp, colors.outline.copy(alpha = 0.45f)),
                        modifier = Modifier.fillMaxWidth(),
                    ) {
                        Text(
                            text = plainLyrics,
                            style = MaterialTheme.typography.bodyLarge.copy(
                                fontFamily = FontFamily.Serif,
                                lineHeight = 25.sp,
                                letterSpacing = 0.1.sp,
                            ),
                            color = colors.text.copy(alpha = 0.92f),
                            textAlign = TextAlign.Start,
                            modifier = Modifier.padding(12.dp),
                        )
                    }
                    state.title.isBlank() -> Text(
                        text = "Start playing a track to see lyrics here.",
                        style = MaterialTheme.typography.bodyMedium,
                        color = colors.text.copy(alpha = 0.68f),
                        textAlign = TextAlign.Start,
                    )
                    else -> Text(
                        text = "No lyrics loaded for “${state.title}”. Tap Fetch Lyrics to search.",
                        style = MaterialTheme.typography.bodyMedium,
                        color = colors.text.copy(alpha = 0.68f),
                        textAlign = TextAlign.Start,
                    )
                }
            }
        }
    }
}

private fun cardBorder(colors: SkinColors, alpha: Float = 0.8f): BorderStroke =
    if (colors.squared) {
        BorderStroke(
            1.dp,
            Brush.linearGradient(
                listOf(
                    colors.bevel_light.copy(alpha = 0.92f),
                    colors.bevel_dark.copy(alpha = 0.95f),
                )
            ),
        )
    } else {
        BorderStroke(1.dp, colors.outline.copy(alpha = alpha))
    }

@Composable
private fun InfoChip(label: String, tint: Color) {
    val colors = LocalSkinColors.current
    val shape = RoundedCornerShape(if (colors.squared) 2.dp else 50.dp)
    Surface(
        shape = shape,
        color = lerp(colors.header, tint, 0.14f),
        border = cardBorder(colors, 0.7f),
    ) {
        Row(
            modifier = Modifier.padding(horizontal = 10.dp, vertical = 5.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(5.dp),
        ) {
            Box(
                modifier = Modifier
                    .size(6.dp)
                    .clip(CircleShape)
                    .background(tint)
            )
            Text(
                text = label,
                style = MaterialTheme.typography.labelSmall,
                color = colors.text.copy(alpha = 0.85f),
                fontWeight = FontWeight.Medium,
                letterSpacing = 0.4.sp,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
        }
    }
}

@Composable
private fun TransportButton(
    icon: ImageVector,
    contentDescription: String,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    active: Boolean = false,
    primary: Boolean = false,
    size: Dp = 46.dp,
) {
    val colors = LocalSkinColors.current
    val shape = if (colors.squared) RoundedCornerShape(3.dp) else CircleShape
    val container = when {
        primary -> colors.accent
        active -> if (colors.squared) colors.panel else colors.accent.copy(alpha = 0.16f)
        else -> if (colors.squared) colors.raised else colors.chrome.copy(alpha = 0.7f)
    }
    val tint = when {
        primary -> colors.onAccent
        active -> colors.accent
        else -> colors.text.copy(alpha = 0.85f)
    }
    val border = when {
        primary -> null
        active -> BorderStroke(1.dp, colors.accent.copy(alpha = 0.6f))
        else -> BorderStroke(1.dp, colors.outline.copy(alpha = 0.7f))
    }
    Surface(
        onClick = onClick,
        shape = shape,
        color = container,
        contentColor = tint,
        border = border,
        shadowElevation = if (primary && !colors.squared) 6.dp else 0.dp,
        modifier = modifier.size(size),
    ) {
        Box(modifier = Modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
            Icon(
                imageVector = icon,
                contentDescription = contentDescription,
                tint = tint,
                modifier = Modifier.size(if (primary) 30.dp else 22.dp),
            )
        }
    }
}

@Composable
private fun LcdTitlePanel(title: String, subtitle: String, status: String, readout: String = "") {
    LcdPanel(
        title = title,
        subtitle = subtitle,
        status = status,
        marquee = title.length > 26,
        readout = readout,
    )
}
