package com.soundgiraffe.app.ui.screens

import android.content.Context
import android.net.Uri
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.detectHorizontalDragGestures
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Slider
import androidx.compose.material3.Surface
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
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.media3.session.MediaController
import com.soundgiraffe.app.data.DecodedAudio
import com.soundgiraffe.app.data.EditOp
import com.soundgiraffe.app.data.LibraryRepository
import com.soundgiraffe.app.data.MultitrackSession
import com.soundgiraffe.app.data.OfflineAudioEditor
import com.soundgiraffe.app.data.TimelineHistory
import com.soundgiraffe.app.data.Track
import com.soundgiraffe.app.data.TrackClip
import com.soundgiraffe.app.data.TrackLane
import com.soundgiraffe.app.data.moveClip
import com.soundgiraffe.app.data.setClipFade
import com.soundgiraffe.app.data.setClipGain
import com.soundgiraffe.app.data.splitClip
import com.soundgiraffe.app.data.trimClip
import com.soundgiraffe.app.ui.rememberPlayerState
import com.soundgiraffe.app.ui.theme.LcdPanel
import com.soundgiraffe.app.ui.theme.LocalSkinColors
import com.soundgiraffe.app.ui.theme.WinampBevelButton
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import java.io.ByteArrayOutputStream
import java.io.File
import java.io.InputStream
import java.util.Locale
import kotlin.math.roundToInt
import kotlin.math.roundToLong

private val LANE_COLORS = listOf(
    "#4f8ef7",
    "#ff8800",
    "#5beb5b",
    "#ba68c8",
    "#4dd0e1",
    "#ffd54f",
    "#ff8a65",
    "#80cbc4",
)

private const val SESSION_FILE_NAME = "soundgiraffe-mix.sgsession"
private const val RENDER_FILE_NAME = "soundgiraffe-mix.wav"
private const val EDIT_FILE_NAME = "soundgiraffe-edit.wav"
private const val LANE_HEIGHT_DP = 30f
private const val TIMELINE_PADDING_DP = 12
private const val TIMELINE_MIN_SCALE_MS = 10_000L
private const val EDIT_RANGE_MAX_MS = 600_000f

@Composable
fun MultitrackScreen(
    repository: LibraryRepository,
    controller: MediaController?,
    modifier: Modifier = Modifier,
) {
    val context = LocalContext.current
    val colors = LocalSkinColors.current
    val scope = rememberCoroutineScope()
    val playerState by rememberPlayerState(controller)

    val initialSession = remember { MultitrackSession.new("SoundGiraffe Mix") }
    var session by remember { mutableStateOf(initialSession) }
    val history = remember { TimelineHistory(initialSession) }
    var canUndo by remember { mutableStateOf(false) }
    var canRedo by remember { mutableStateOf(false) }
    var cursorMs by remember { mutableStateOf(0L) }
    var libraryTracks by remember { mutableStateOf(emptyList<Track>()) }
    var selectedLaneId by remember { mutableStateOf<String?>(null) }
    var nextLaneNumber by remember { mutableStateOf(1) }
    var status by remember { mutableStateOf("Ready · WAV clips render offline") }
    var busy by remember { mutableStateOf(false) }

    val sessionsDir = remember(context) { File(context.filesDir, "sessions").apply { mkdirs() } }
    val rendersDir = remember(context) { File(context.filesDir, "mixdowns").apply { mkdirs() } }
    val editsDir = remember(context) { File(context.filesDir, "edits").apply { mkdirs() } }
    val sessionFile = remember(sessionsDir) { File(sessionsDir, SESSION_FILE_NAME) }
    val renderFile = remember(rendersDir) { File(rendersDir, RENDER_FILE_NAME) }

    val currentTrack = libraryTracks.firstOrNull { it.id == playerState.mediaId }
    val currentClipPath = currentTrack?.path?.takeIf { it.isNotBlank() }
        ?: playerState.uri.takeIf { it.isNotBlank() }
    val currentLabel = currentTrack?.title
        ?: playerState.title.ifBlank { "Current track" }

    LaunchedEffect(repository) {
        libraryTracks = withContext(Dispatchers.IO) {
            runCatching { repository.loadLocalTracks() }.getOrDefault(emptyList())
        }
    }

    fun refreshHistoryFlags() {
        canUndo = history.canUndo
        canRedo = history.canRedo
    }

    fun commitSession(next: MultitrackSession, message: String? = null) {
        val committed = history.record(next)
        session = committed
        refreshHistoryFlags()
        if (message != null) status = message
    }

    fun previewEdit(label: String, edit: (MultitrackSession) -> MultitrackSession) {
        runCatching { edit(session) }
            .onSuccess { next -> session = next }
            .onFailure { status = "$label failed: ${it.message ?: it.javaClass.simpleName}" }
    }

    fun commitEdit(label: String, edit: (MultitrackSession) -> MultitrackSession) {
        runCatching { edit(session) }
            .onSuccess { next -> commitSession(next, label) }
            .onFailure { status = "$label failed: ${it.message ?: it.javaClass.simpleName}" }
    }

    fun commitPreview(message: String = "Edited timeline") {
        val before = history.current
        val committed = history.record(session)
        session = committed
        refreshHistoryFlags()
        if (committed !== before) status = message
    }

    fun undoEdit() {
        val result = history.undo() ?: run {
            status = "Nothing to undo"
            return
        }
        session = result
        refreshHistoryFlags()
        if (selectedLaneId != null && result.tracks.none { it.id == selectedLaneId }) {
            selectedLaneId = result.tracks.firstOrNull()?.id
        }
        status = "Undo"
    }

    fun redoEdit() {
        val result = history.redo() ?: run {
            status = "Nothing to redo"
            return
        }
        session = result
        refreshHistoryFlags()
        if (selectedLaneId != null && result.tracks.none { it.id == selectedLaneId }) {
            selectedLaneId = result.tracks.firstOrNull()?.id
        }
        status = "Redo"
    }

    fun addLane(): TrackLane {
        val id = "lane-${nextLaneNumber++}-${System.nanoTime() and 0xFFFFL}"
        return TrackLane(
            id = id,
            name = "Lane ${session.tracks.size + 1}",
            color = LANE_COLORS[(session.tracks.size) % LANE_COLORS.size],
        )
    }

    fun addEmptyLane() {
        val lane = addLane()
        commitSession(session.copy(tracks = session.tracks + lane), "Added ${lane.name}")
        selectedLaneId = lane.id
    }

    fun addCurrentClip() {
        val path = currentClipPath
        if (path.isNullOrBlank()) {
            status = "Play or select a track before adding a clip"
            return
        }
        var tracks = session.tracks
        var targetId = selectedLaneId?.takeIf { id -> tracks.any { it.id == id } }
        var addedLane: TrackLane? = null
        if (targetId == null) {
            val lane = addLane()
            tracks = tracks + lane
            targetId = lane.id
            addedLane = lane
        }
        val durationByPath = libraryTracks.associate { it.path to it.durationMs }
        val updated = tracks.map { track ->
            if (track.id != targetId) {
                track
            } else {
                val offset = track.clips.maxOfOrNull { existing ->
                    val length = existing.endMs?.let { (it - existing.startMs).coerceAtLeast(0L) }
                        ?: durationByPath[existing.path]?.coerceAtLeast(0L)
                        ?: 0L
                    existing.offsetMs + length
                } ?: 0L
                track.copy(
                    clips = track.clips + TrackClip(
                        path = path,
                        offsetMs = offset,
                        startMs = 0L,
                        endMs = null,
                        gainDb = 0f,
                    ),
                )
            }
        }
        if (addedLane != null) selectedLaneId = addedLane.id
        commitSession(
            session.copy(tracks = updated),
            "Added '$currentLabel' to ${updated.first { it.id == targetId }.name}",
        )
    }

    fun saveSession() {
        if (busy) return
        busy = true
        status = "Saving session…"
        scope.launch {
            val result = withContext(Dispatchers.IO) {
                runCatching { session.save(sessionFile) }
            }
            status = result.fold(
                { "Saved ${it.absolutePath}" },
                { "Save failed: ${it.message ?: it.javaClass.simpleName}" },
            )
            busy = false
        }
    }

    fun loadSession() {
        if (busy) return
        busy = true
        status = "Loading session…"
        scope.launch {
            val result = withContext(Dispatchers.IO) {
                runCatching { MultitrackSession.load(sessionFile) }
            }
            result.onSuccess { loaded ->
                history.reset(loaded)
                session = loaded
                refreshHistoryFlags()
                selectedLaneId = loaded.tracks.firstOrNull()?.id
                nextLaneNumber = loaded.tracks.size + 1
                status = "Loaded ${sessionFile.absolutePath}"
            }.onFailure {
                status = "Load failed: ${it.message ?: it.javaClass.simpleName}"
            }
            busy = false
        }
    }

    fun renderSession() {
        if (busy) return
        busy = true
        status = "Rendering stereo mixdown…"
        scope.launch {
            val result = withContext(Dispatchers.IO) {
                runCatching {
                    val clipSamples = mutableMapOf<String, DecodedAudio>()
                    val activeTracks = session.activeTracks().ifEmpty { session.tracks }
                    for (track in activeTracks) {
                        for (clip in track.clips) {
                            if (clip.path !in clipSamples) {
                                clipSamples[clip.path] = decodeClip(context, clip.path)
                            }
                        }
                    }
                    session.exportWav(clipSamples, renderFile)
                }
            }
            status = result.fold(
                {
                    val frames = runCatching { OfflineAudioEditor.decodeWav(it.readBytes()).frames }
                        .getOrNull()
                    val detail = frames?.let { count -> " · $count frames" }.orEmpty()
                    "Rendered ${it.absolutePath}$detail"
                },
                { "Render failed: ${it.message ?: it.javaClass.simpleName}" },
            )
            busy = false
        }
    }

    fun applyOfflineEdits(sourcePath: String, ops: List<EditOp>) {
        if (busy) return
        if (ops.isEmpty()) {
            status = "Select at least one offline edit"
            return
        }
        busy = true
        status = "Applying ${ops.size} offline edit(s)…"
        scope.launch {
            val result = withContext(Dispatchers.IO) {
                runCatching {
                    val decoded = decodeClip(context, sourcePath)
                    val processed = OfflineAudioEditor.applyChain(
                        decoded.samples,
                        decoded.channels,
                        decoded.sampleRate,
                        ops,
                    )
                    val outFile = File(editsDir, EDIT_FILE_NAME)
                    OfflineAudioEditor.renderToWavFile(
                        processed,
                        decoded.channels,
                        decoded.sampleRate,
                        outFile,
                        OfflineAudioEditor.BIT_DEPTH_PCM24,
                    )
                }
            }
            status = result.fold(
                { file ->
                    val frames = runCatching {
                        OfflineAudioEditor.decodeWav(file.readBytes()).frames
                    }.getOrNull()
                    val detail = frames?.let { count -> " · $count frames" }.orEmpty()
                    "Saved offline edit ${file.absolutePath}$detail"
                },
                { "Offline edit failed: ${it.message ?: it.javaClass.simpleName}" },
            )
            busy = false
        }
    }

    val knownDurations = remember(libraryTracks) {
        libraryTracks.associate { it.path to it.durationMs }
    }
    val totalDurationMs = timelineTotalMs(session, knownDurations)
    val timelineScaleMs = maxOf(totalDurationMs, TIMELINE_MIN_SCALE_MS)

    Column(
        modifier = modifier
            .fillMaxSize()
            .verticalScroll(rememberScrollState())
            .padding(12.dp),
        verticalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        Text(
            text = "MULTITRACK · SAW STUDIO",
            style = MaterialTheme.typography.titleMedium,
            color = colors.text,
            letterSpacing = 2.sp,
        )
        LcdPanel(
            title = session.name,
            subtitle = buildString {
                append("${session.tracks.size} LANES")
                append("  ${session.tracks.sumOf { it.clips.size }} CLIPS")
                append("  ${session.sampleRate} Hz")
                append("  MASTER ${formatDb(session.masterGainDb)} dB")
            },
            status = if (busy) "WORKING…" else status,
            readout = if (currentClipPath != null) "CURRENT: $currentLabel" else "NO CURRENT TRACK",
        )

        Surface(
            color = colors.panel,
            border = BorderStroke(1.dp, colors.bevel_dark),
            shape = RoundedCornerShape(3.dp),
            modifier = Modifier.fillMaxWidth(),
        ) {
            Column(
                modifier = Modifier.padding(12.dp),
                verticalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                Text(
                    text = "ARRANGEMENT",
                    style = MaterialTheme.typography.titleSmall,
                    color = colors.text,
                    letterSpacing = 1.sp,
                )
                SessionTimeline(
                    session = session,
                    durations = knownDurations,
                    cursorMs = cursorMs,
                    onScrub = { ms ->
                        cursorMs = ms.coerceIn(0L, timelineScaleMs)
                    },
                    modifier = Modifier
                        .fillMaxWidth()
                        .height(((session.tracks.size.coerceAtLeast(1) * LANE_HEIGHT_DP) + 28f).dp),
                )
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.SpaceBetween,
                ) {
                    Text(
                        text = "CURSOR ${cursorMs} ms  ·  TOTAL ${totalDurationMs} ms",
                        color = colors.lcd_fg,
                        fontFamily = FontFamily.Monospace,
                        fontSize = 10.sp,
                    )
                    Text(
                        text = "DRAG TIMELINE TO SCRUB",
                        color = colors.text.copy(alpha = 0.65f),
                        fontFamily = FontFamily.Monospace,
                        fontSize = 9.sp,
                    )
                }
                Row(
                    modifier = Modifier
                        .fillMaxWidth()
                        .horizontalScroll(rememberScrollState()),
                    horizontalArrangement = Arrangement.spacedBy(6.dp),
                ) {
                    WinampBevelButton(label = "+ Lane", onClick = ::addEmptyLane, enabled = !busy)
                    WinampBevelButton(label = "+ Clip", onClick = ::addCurrentClip, enabled = !busy)
                    WinampBevelButton(
                        label = "Undo",
                        onClick = ::undoEdit,
                        enabled = !busy && canUndo,
                    )
                    WinampBevelButton(
                        label = "Redo",
                        onClick = ::redoEdit,
                        enabled = !busy && canRedo,
                    )
                    WinampBevelButton(label = "Save", onClick = ::saveSession, enabled = !busy)
                    WinampBevelButton(label = "Load", onClick = ::loadSession, enabled = !busy)
                    WinampBevelButton(label = "Render WAV", onClick = ::renderSession, enabled = !busy)
                }
                Column {
                    Text(
                        text = "MASTER GAIN  ${formatDb(session.masterGainDb)} dB",
                        style = MaterialTheme.typography.labelMedium,
                        color = colors.text,
                    )
                    Slider(
                        value = session.masterGainDb.coerceIn(-12f, 12f),
                        valueRange = -12f..12f,
                        steps = 47,
                        onValueChange = { value ->
                            session = session.copy(
                                masterGainDb = (value * 2).roundToInt() / 2f,
                            )
                        },
                        onValueChangeFinished = {
                            commitPreview("Master gain ${formatDb(session.masterGainDb)} dB")
                        },
                    )
                }
                Text(
                    text = "Loop ${session.loopStartMs / 1000.0}s → ${session.loopEndMs / 1000.0}s" +
                        if (session.loopEndMs <= session.loopStartMs) " (unset)" else "",
                    color = colors.lcd_fg,
                    fontFamily = FontFamily.Monospace,
                    fontSize = 10.sp,
                )
            }
        }

        OfflineEditsCard(
            currentClipPath = currentClipPath,
            renderFile = renderFile,
            busy = busy,
            onApply = ::applyOfflineEdits,
        )

        Row(
            modifier = Modifier.fillMaxWidth(),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.SpaceBetween,
        ) {
            Text(
                text = "TRACK LANES",
                style = MaterialTheme.typography.titleSmall,
                color = colors.text,
                letterSpacing = 1.sp,
            )
            Text(
                text = "TAP A LANE TO TARGET CLIPS",
                color = colors.lcd_fg,
                fontFamily = FontFamily.Monospace,
                fontSize = 10.sp,
            )
        }

        if (session.tracks.isEmpty()) {
            Text(
                text = "Empty arrangement. Add a lane or use + Clip to place the current track.",
                style = MaterialTheme.typography.bodySmall,
                color = colors.text.copy(alpha = 0.75f),
            )
        } else {
            session.tracks.forEachIndexed { laneIndex, track ->
                LaneCard(
                    lane = track,
                    laneIndex = laneIndex,
                    selected = track.id == selectedLaneId,
                    cursorMs = cursorMs,
                    durations = knownDurations,
                    onSelect = { selectedLaneId = track.id },
                    onToggleMute = {
                        commitSession(
                            session.copy(
                                tracks = session.tracks.map {
                                    if (it.id == track.id) it.copy(muted = !it.muted) else it
                                },
                            ),
                            if (track.muted) "Unmuted ${track.name}" else "Muted ${track.name}",
                        )
                    },
                    onToggleSolo = {
                        commitSession(
                            session.copy(
                                tracks = session.tracks.map {
                                    if (it.id == track.id) it.copy(solo = !it.solo) else it
                                },
                            ),
                            if (track.solo) "Unsoloed ${track.name}" else "Soloed ${track.name}",
                        )
                    },
                    onRemoveClip = { index ->
                        val next = session.copy(
                            tracks = session.tracks.map {
                                if (it.id == track.id) {
                                    it.copy(clips = it.clips.filterIndexed { i, _ -> i != index })
                                } else {
                                    it
                                }
                            },
                        )
                        commitSession(next, "Removed clip")
                    },
                    onPreviewEdit = ::previewEdit,
                    onCommitEdit = ::commitEdit,
                    onCommitPreview = { commitPreview() },
                )
            }
        }
    }
}

@Composable
private fun SessionTimeline(
    session: MultitrackSession,
    durations: Map<String, Long>,
    cursorMs: Long,
    onScrub: (Long) -> Unit,
    modifier: Modifier = Modifier,
) {
    val colors = LocalSkinColors.current
    val scaleMs = maxOf(timelineTotalMs(session, durations), TIMELINE_MIN_SCALE_MS)
    val latestOnScrub = rememberUpdatedState(onScrub)
    val latestScaleMs = rememberUpdatedState(scaleMs)
    Box(
        modifier = modifier
            .background(colors.lcd_bg, RoundedCornerShape(3.dp))
            .border(1.dp, colors.bevel_dark, RoundedCornerShape(3.dp)),
    ) {
        Canvas(
            modifier = Modifier
                .fillMaxSize()
                .padding(TIMELINE_PADDING_DP.dp)
                .pointerInput(Unit) {
                    awaitEachGesture {
                        val width = size.width.coerceAtLeast(1)
                        fun scrub(x: Float) {
                            val fraction = (x / width.toFloat()).coerceIn(0f, 1f)
                            latestOnScrub.value((fraction * latestScaleMs.value).roundToLong())
                        }
                        val down = awaitFirstDown(requireUnconsumed = false)
                        scrub(down.position.x)
                        down.consume()
                        do {
                            val event = awaitPointerEvent()
                            val change = event.changes.firstOrNull() ?: break
                            scrub(change.position.x)
                            change.consume()
                        } while (event.changes.any { it.pressed })
                    }
                },
        ) {
            val laneCount = session.tracks.size.coerceAtLeast(1)
            val laneHeight = size.height / laneCount
            for (index in 0 until laneCount) {
                val y = index * laneHeight
                if (index % 2 == 1) {
                    drawRect(
                        color = colors.raised.copy(alpha = 0.18f),
                        topLeft = Offset(0f, y),
                        size = Size(size.width, laneHeight),
                    )
                }
                drawLine(
                    color = colors.bevel_dark.copy(alpha = 0.65f),
                    start = Offset(0f, y + laneHeight),
                    end = Offset(size.width, y + laneHeight),
                    strokeWidth = 1f,
                )
            }
            for (step in 1 until 10) {
                val x = size.width * step / 10f
                drawLine(
                    color = colors.bevel_dark.copy(alpha = 0.30f),
                    start = Offset(x, 0f),
                    end = Offset(x, size.height),
                    strokeWidth = 1f,
                )
            }
            if (session.loopEndMs > session.loopStartMs) {
                val startX = (session.loopStartMs.toFloat() / scaleMs) * size.width
                val endX = (session.loopEndMs.toFloat() / scaleMs) * size.width
                drawRect(
                    color = colors.accent.copy(alpha = 0.10f),
                    topLeft = Offset(startX, 0f),
                    size = Size((endX - startX).coerceAtLeast(1f), size.height),
                )
            }
            session.tracks.forEachIndexed { laneIndex, track ->
                val laneTop = laneIndex * laneHeight
                val tint = parseHexColor(track.color, colors.accent)
                for (clip in track.clips) {
                    val lengthMs = clipLengthMs(clip, durations)
                    val left = ((clip.offsetMs.toFloat() / scaleMs) * size.width)
                        .coerceIn(0f, size.width)
                    val right = (((clip.offsetMs + lengthMs).toFloat() / scaleMs) * size.width)
                        .coerceIn(left + 2f, size.width)
                    val clipWidth = (right - left).coerceAtLeast(2f)
                    val clipTop = laneTop + laneHeight * 0.18f
                    val clipHeight = laneHeight * 0.64f
                    drawRect(
                        color = if (track.muted) colors.bevel_dark else tint.copy(alpha = 0.78f),
                        topLeft = Offset(left, clipTop),
                        size = Size(clipWidth, clipHeight),
                    )
                    drawRect(
                        color = colors.bevel_light.copy(alpha = 0.35f),
                        topLeft = Offset(left, clipTop),
                        size = Size(clipWidth, 1f),
                    )
                    if (lengthMs > 0L && clipWidth > 4f) {
                        val fadeLine = colors.lcd_bg.copy(alpha = 0.75f)
                        if (clip.fadeInMs > 0L) {
                            val fadeWidth = (
                                (clip.fadeInMs.toFloat() / lengthMs.toFloat())
                                    .coerceIn(0f, 1f) * clipWidth
                                )
                            drawLine(
                                color = fadeLine,
                                start = Offset(left, clipTop + clipHeight),
                                end = Offset(left + fadeWidth, clipTop),
                                strokeWidth = 1.5f,
                            )
                        }
                        if (clip.fadeOutMs > 0L) {
                            val fadeWidth = (
                                (clip.fadeOutMs.toFloat() / lengthMs.toFloat())
                                    .coerceIn(0f, 1f) * clipWidth
                                )
                            drawLine(
                                color = fadeLine,
                                start = Offset(right - fadeWidth, clipTop),
                                end = Offset(right, clipTop + clipHeight),
                                strokeWidth = 1.5f,
                            )
                        }
                    }
                }
            }
            val cursorX = ((cursorMs.toFloat() / scaleMs) * size.width)
                .coerceIn(0f, size.width)
            drawLine(
                color = colors.gold,
                start = Offset(cursorX, 0f),
                end = Offset(cursorX, size.height),
                strokeWidth = 2f,
            )
            drawRect(
                color = colors.gold,
                topLeft = Offset((cursorX - 3f).coerceAtLeast(0f), 0f),
                size = Size(6f, 6f),
            )
        }
    }
}

@Composable
private fun OfflineEditsCard(
    currentClipPath: String?,
    renderFile: File,
    busy: Boolean,
    onApply: (String, List<EditOp>) -> Unit,
) {
    val colors = LocalSkinColors.current
    var sourceKind by remember { mutableStateOf("mixdown") }
    var fadeInMs by remember { mutableStateOf(0f) }
    var fadeOutMs by remember { mutableStateOf(0f) }
    var gainDb by remember { mutableStateOf(0f) }
    var normalize by remember { mutableStateOf(false) }
    var reverse by remember { mutableStateOf(false) }
    var silenceStartMs by remember { mutableStateOf(0f) }
    var silenceEndMs by remember { mutableStateOf(0f) }

    val sourcePath = if (sourceKind == "clip") {
        currentClipPath?.takeIf { it.isNotBlank() }
    } else if (renderFile.isFile) {
        renderFile.absolutePath
    } else {
        null
    }
    val sourceLabel = when {
        sourceKind == "clip" -> currentClipPath?.takeIf { it.isNotBlank() } ?: "No current clip"
        renderFile.isFile -> renderFile.absolutePath
        else -> "No rendered mixdown yet"
    }

    Surface(
        color = colors.panel,
        border = BorderStroke(1.dp, colors.bevel_dark),
        shape = RoundedCornerShape(3.dp),
        modifier = Modifier.fillMaxWidth(),
    ) {
        Column(
            modifier = Modifier.padding(12.dp),
            verticalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            Text(
                text = "OFFLINE AUDIO EDITS",
                style = MaterialTheme.typography.titleSmall,
                color = colors.text,
                letterSpacing = 1.sp,
            )
            Text(
                text = "CHAIN: Fade In → Fade Out → Normalize → Reverse → Gain → Silence",
                color = colors.lcd_fg,
                fontFamily = FontFamily.Monospace,
                fontSize = 9.sp,
            )
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .horizontalScroll(rememberScrollState()),
                horizontalArrangement = Arrangement.spacedBy(6.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                WinampBevelButton(
                    label = "Mixdown",
                    active = sourceKind == "mixdown",
                    onClick = { sourceKind = "mixdown" },
                    enabled = !busy,
                )
                WinampBevelButton(
                    label = "Current Clip",
                    active = sourceKind == "clip",
                    onClick = { sourceKind = "clip" },
                    enabled = !busy && !currentClipPath.isNullOrBlank(),
                )
                Text(
                    text = sourceLabel,
                    color = colors.text.copy(alpha = 0.7f),
                    fontFamily = FontFamily.Monospace,
                    fontSize = 9.sp,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
            }
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .horizontalScroll(rememberScrollState()),
                horizontalArrangement = Arrangement.spacedBy(6.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                DragValue(
                    label = "FADE IN",
                    value = fadeInMs,
                    range = 0f..EDIT_RANGE_MAX_MS,
                    step = 50f,
                    suffix = " ms",
                    onValueChange = { fadeInMs = it },
                )
                DragValue(
                    label = "FADE OUT",
                    value = fadeOutMs,
                    range = 0f..EDIT_RANGE_MAX_MS,
                    step = 50f,
                    suffix = " ms",
                    onValueChange = { fadeOutMs = it },
                )
                DragValue(
                    label = "GAIN",
                    value = gainDb,
                    range = -24f..24f,
                    step = 0.5f,
                    decimals = 1,
                    suffix = " dB",
                    onValueChange = { gainDb = it },
                )
                DragValue(
                    label = "SILENCE START",
                    value = silenceStartMs,
                    range = 0f..EDIT_RANGE_MAX_MS,
                    step = 50f,
                    suffix = " ms",
                    onValueChange = { silenceStartMs = it },
                )
                DragValue(
                    label = "SILENCE END",
                    value = silenceEndMs,
                    range = 0f..EDIT_RANGE_MAX_MS,
                    step = 50f,
                    suffix = " ms",
                    onValueChange = { silenceEndMs = it },
                )
            }
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .horizontalScroll(rememberScrollState()),
                horizontalArrangement = Arrangement.spacedBy(6.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                WinampBevelButton(
                    label = "Normalize",
                    active = normalize,
                    onClick = { normalize = !normalize },
                    enabled = !busy,
                )
                WinampBevelButton(
                    label = "Reverse",
                    active = reverse,
                    onClick = { reverse = !reverse },
                    enabled = !busy,
                )
                WinampBevelButton(
                    label = "Apply & Save",
                    onClick = {
                        val path = sourcePath
                        if (path != null) {
                            val ops = mutableListOf<EditOp>()
                            if (fadeInMs >= 1f) ops.add(EditOp.FadeIn(fadeInMs.roundToLong()))
                            if (fadeOutMs >= 1f) ops.add(EditOp.FadeOut(fadeOutMs.roundToLong()))
                            if (normalize) ops.add(EditOp.Normalize())
                            if (reverse) ops.add(EditOp.Reverse)
                            if (gainDb != 0f) ops.add(EditOp.Gain(gainDb))
                            if (silenceEndMs > silenceStartMs) {
                                ops.add(
                                    EditOp.Silence(
                                        silenceStartMs.roundToLong(),
                                        silenceEndMs.roundToLong(),
                                    ),
                                )
                            }
                            onApply(path, ops)
                        }
                    },
                    enabled = !busy && sourcePath != null,
                )
            }
        }
    }
}

@Composable
private fun DragValue(
    label: String,
    value: Float,
    onValueChange: (Float) -> Unit,
    modifier: Modifier = Modifier,
    onValueChangeFinished: () -> Unit = {},
    range: ClosedFloatingPointRange<Float> = 0f..EDIT_RANGE_MAX_MS,
    step: Float = 10f,
    decimals: Int = 0,
    suffix: String = "",
) {
    val colors = LocalSkinColors.current
    var editing by remember { mutableStateOf(false) }
    var text by remember(value, editing) {
        mutableStateOf(formatNumeric(value, decimals))
    }
    val latestValue = rememberUpdatedState(value)
    val latestOnChange = rememberUpdatedState(onValueChange)
    val latestFinished = rememberUpdatedState(onValueChangeFinished)
    val latestRange = rememberUpdatedState(range)
    val latestStep = rememberUpdatedState(step)

    fun commitText() {
        val parsed = text.trim().replace(',', '.').toFloatOrNull()
        if (parsed != null && parsed.isFinite()) {
            val coerced = parsed.coerceIn(range.start, range.endInclusive)
            val snapped = if (step > 0f) {
                (coerced / step).roundToInt() * step
            } else {
                coerced
            }
            val finalValue = snapped.coerceIn(range.start, range.endInclusive)
            onValueChange(finalValue)
            onValueChangeFinished()
        }
        editing = false
    }

    if (editing) {
        Row(
            modifier = modifier,
            horizontalArrangement = Arrangement.spacedBy(4.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            OutlinedTextField(
                value = text,
                onValueChange = { text = it },
                label = { Text(label, fontSize = 9.sp) },
                singleLine = true,
                textStyle = TextStyle(
                    color = colors.text,
                    fontFamily = FontFamily.Monospace,
                    fontSize = 11.sp,
                ),
                keyboardOptions = KeyboardOptions(imeAction = ImeAction.Done),
                keyboardActions = KeyboardActions(onDone = { commitText() }),
                modifier = Modifier.width(118.dp),
            )
            WinampBevelButton(label = "OK", onClick = { commitText() })
        }
    } else {
        Column(
            modifier = modifier
                .width(98.dp)
                .background(colors.lcd_bg.copy(alpha = 0.55f), RoundedCornerShape(2.dp))
                .border(1.dp, colors.bevel_dark, RoundedCornerShape(2.dp))
                .pointerInput(Unit) {
                    val thresholdPx = 6.dp.toPx()
                    var dragAccum = 0f
                    var dragValue = 0f
                    detectHorizontalDragGestures(
                        onDragStart = {
                            dragAccum = 0f
                            dragValue = latestValue.value
                        },
                        onDragEnd = { latestFinished.value() },
                        onDragCancel = { latestFinished.value() },
                        onHorizontalDrag = { change, dragAmount ->
                            change.consume()
                            val stepSize = latestStep.value
                            if (stepSize <= 0f) return@detectHorizontalDragGestures
                            dragAccum += dragAmount
                            val steps = (dragAccum / thresholdPx).toInt()
                            if (steps == 0) return@detectHorizontalDragGestures
                            dragAccum -= steps * thresholdPx
                            val currentRange = latestRange.value
                            val raw = (dragValue + steps * stepSize)
                                .coerceIn(currentRange.start, currentRange.endInclusive)
                            val snapped = ((raw / stepSize).roundToInt() * stepSize)
                                .coerceIn(currentRange.start, currentRange.endInclusive)
                            if (snapped != dragValue) {
                                dragValue = snapped
                                latestOnChange.value(snapped)
                            }
                        },
                    )
                }
                .clickable {
                    text = formatNumeric(value, decimals)
                    editing = true
                }
                .padding(horizontal = 6.dp, vertical = 4.dp),
            verticalArrangement = Arrangement.spacedBy(1.dp),
        ) {
            Text(
                text = label,
                color = colors.text.copy(alpha = 0.65f),
                fontFamily = FontFamily.Monospace,
                fontSize = 8.sp,
                maxLines = 1,
            )
            Text(
                text = formatNumeric(value, decimals) + suffix,
                color = colors.lcd_fg,
                fontFamily = FontFamily.Monospace,
                fontSize = 11.sp,
                maxLines = 1,
            )
        }
    }
}

@Composable
private fun LaneCard(
    lane: TrackLane,
    laneIndex: Int,
    selected: Boolean,
    cursorMs: Long,
    durations: Map<String, Long>,
    onSelect: () -> Unit,
    onToggleMute: () -> Unit,
    onToggleSolo: () -> Unit,
    onRemoveClip: (Int) -> Unit,
    onPreviewEdit: (String, (MultitrackSession) -> MultitrackSession) -> Unit,
    onCommitEdit: (String, (MultitrackSession) -> MultitrackSession) -> Unit,
    onCommitPreview: () -> Unit,
) {
    val colors = LocalSkinColors.current
    val tint = parseHexColor(lane.color, colors.accent)
    Surface(
        color = colors.panel,
        border = BorderStroke(
            1.dp,
            if (selected) colors.accent else colors.bevel_dark,
        ),
        shape = RoundedCornerShape(3.dp),
        modifier = Modifier
            .fillMaxWidth()
            .clickable(onClick = onSelect),
    ) {
        Column(
            modifier = Modifier.padding(10.dp),
            verticalArrangement = Arrangement.spacedBy(6.dp),
        ) {
            Row(
                modifier = Modifier.fillMaxWidth(),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                Box(
                    modifier = Modifier
                        .background(tint, RoundedCornerShape(2.dp))
                        .padding(horizontal = 6.dp, vertical = 2.dp),
                ) {
                    Text(
                        text = "LANE ${laneIndex + 1}",
                        color = Color.Black.copy(alpha = 0.8f),
                        fontSize = 9.sp,
                        fontWeight = FontWeight.Bold,
                    )
                }
                Column(modifier = Modifier.weight(1f)) {
                    Text(
                        text = lane.name,
                        color = colors.text,
                        fontSize = 13.sp,
                        fontWeight = FontWeight.SemiBold,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                    Text(
                        text = "${lane.clips.size} clips  ·  ${formatDb(lane.gainDb)} dB  ·  " +
                            "PAN ${formatPanValue(lane.pan)}",
                        color = colors.text.copy(alpha = 0.7f),
                        fontFamily = FontFamily.Monospace,
                        fontSize = 10.sp,
                    )
                }
                WinampBevelButton(
                    label = "M",
                    active = lane.muted,
                    onClick = onToggleMute,
                )
                WinampBevelButton(
                    label = "S",
                    active = lane.solo,
                    onClick = onToggleSolo,
                )
            }
            if (lane.clips.isEmpty()) {
                Text(
                    text = "No clips on this lane.",
                    color = colors.text.copy(alpha = 0.55f),
                    fontSize = 11.sp,
                )
            } else {
                lane.clips.forEachIndexed { index, clip ->
                    val endMin = (clip.startMs + 1L).toFloat()
                    val endMax = maxOf(EDIT_RANGE_MAX_MS, endMin + 60_000f)
                    val displayEnd = (clip.endMs
                        ?: durations[clip.path]
                        ?: durations[File(clip.path).name]
                        ?: (clip.startMs + 60_000L))
                        .coerceAtLeast(clip.startMs + 1L)
                    val offsetMax = maxOf(EDIT_RANGE_MAX_MS, clip.offsetMs.toFloat() + 60_000f)
                    Column(
                        modifier = Modifier
                            .fillMaxWidth()
                            .background(
                                colors.lcd_bg.copy(alpha = 0.55f),
                                RoundedCornerShape(2.dp),
                            )
                            .padding(horizontal = 8.dp, vertical = 5.dp),
                        verticalArrangement = Arrangement.spacedBy(5.dp),
                    ) {
                        Row(
                            modifier = Modifier.fillMaxWidth(),
                            verticalAlignment = Alignment.CenterVertically,
                            horizontalArrangement = Arrangement.spacedBy(8.dp),
                        ) {
                            Column(modifier = Modifier.weight(1f)) {
                                Text(
                                    text = clip.path.substringAfterLast('/')
                                        .ifBlank { "Clip ${index + 1}" },
                                    color = colors.lcd_fg,
                                    fontSize = 11.sp,
                                    maxLines = 1,
                                    overflow = TextOverflow.Ellipsis,
                                )
                                Text(
                                    text = buildString {
                                        append("offset ${clip.offsetMs} ms")
                                        append("  start ${clip.startMs} ms")
                                        clip.endMs?.let { append("  end $it ms") }
                                        append("  gain ${formatDb(clip.gainDb)} dB")
                                        append("  fade ${clip.fadeInMs}/${clip.fadeOutMs} ms")
                                    },
                                    color = colors.text.copy(alpha = 0.7f),
                                    fontFamily = FontFamily.Monospace,
                                    fontSize = 9.sp,
                                    maxLines = 1,
                                    overflow = TextOverflow.Ellipsis,
                                )
                            }
                            WinampBevelButton(
                                label = "Del",
                                onClick = { onRemoveClip(index) },
                            )
                        }
                        Row(
                            modifier = Modifier
                                .fillMaxWidth()
                                .horizontalScroll(rememberScrollState()),
                            horizontalArrangement = Arrangement.spacedBy(6.dp),
                            verticalAlignment = Alignment.CenterVertically,
                        ) {
                            DragValue(
                                label = "OFFSET",
                                value = clip.offsetMs.toFloat(),
                                range = 0f..offsetMax,
                                step = 10f,
                                suffix = " ms",
                                onValueChange = { value ->
                                    val offset = value.roundToLong().coerceAtLeast(0L)
                                    onPreviewEdit("Move clip") { current ->
                                        moveClip(current, laneIndex, index, offset)
                                    }
                                },
                                onValueChangeFinished = onCommitPreview,
                            )
                            DragValue(
                                label = "TRIM START",
                                value = clip.startMs.toFloat(),
                                range = 0f..EDIT_RANGE_MAX_MS,
                                step = 10f,
                                suffix = " ms",
                                onValueChange = { value ->
                                    val start = value.roundToLong().coerceAtLeast(0L)
                                    onPreviewEdit("Trim clip") { current ->
                                        trimClip(current, laneIndex, index, start, clip.endMs)
                                    }
                                },
                                onValueChangeFinished = onCommitPreview,
                            )
                            DragValue(
                                label = "TRIM END",
                                value = displayEnd.toFloat(),
                                range = endMin..endMax,
                                step = 10f,
                                suffix = " ms",
                                onValueChange = { value ->
                                    val end = value.roundToLong()
                                        .coerceAtLeast(clip.startMs + 1L)
                                    onPreviewEdit("Trim clip") { current ->
                                        trimClip(current, laneIndex, index, clip.startMs, end)
                                    }
                                },
                                onValueChangeFinished = onCommitPreview,
                            )
                            DragValue(
                                label = "GAIN",
                                value = clip.gainDb,
                                range = -24f..24f,
                                step = 0.5f,
                                decimals = 1,
                                suffix = " dB",
                                onValueChange = { value ->
                                    onPreviewEdit("Set clip gain") { current ->
                                        setClipGain(current, laneIndex, index, value)
                                    }
                                },
                                onValueChangeFinished = onCommitPreview,
                            )
                            DragValue(
                                label = "FADE IN",
                                value = clip.fadeInMs.toFloat(),
                                range = 0f..EDIT_RANGE_MAX_MS,
                                step = 10f,
                                suffix = " ms",
                                onValueChange = { value ->
                                    val fadeIn = value.roundToLong().coerceAtLeast(0L)
                                    onPreviewEdit("Set clip fade") { current ->
                                        setClipFade(
                                            current,
                                            laneIndex,
                                            index,
                                            fadeIn,
                                            clip.fadeOutMs,
                                        )
                                    }
                                },
                                onValueChangeFinished = onCommitPreview,
                            )
                            DragValue(
                                label = "FADE OUT",
                                value = clip.fadeOutMs.toFloat(),
                                range = 0f..EDIT_RANGE_MAX_MS,
                                step = 10f,
                                suffix = " ms",
                                onValueChange = { value ->
                                    val fadeOut = value.roundToLong().coerceAtLeast(0L)
                                    onPreviewEdit("Set clip fade") { current ->
                                        setClipFade(
                                            current,
                                            laneIndex,
                                            index,
                                            clip.fadeInMs,
                                            fadeOut,
                                        )
                                    }
                                },
                                onValueChangeFinished = onCommitPreview,
                            )
                            WinampBevelButton(
                                label = "Split @ Cursor",
                                onClick = {
                                    onCommitEdit("Split clip at $cursorMs ms") { current ->
                                        splitClip(current, laneIndex, index, cursorMs, durations)
                                    }
                                },
                            )
                        }
                    }
                }
            }
        }
    }
}

private fun timelineTotalMs(
    session: MultitrackSession,
    durations: Map<String, Long>,
): Long {
    var maxMs = 0L
    for (track in session.tracks) {
        for (clip in track.clips) {
            val length = clipLengthMs(clip, durations)
            val clipEnd = if (clip.offsetMs > Long.MAX_VALUE - length) {
                Long.MAX_VALUE
            } else {
                clip.offsetMs + length
            }
            if (clipEnd > maxMs) maxMs = clipEnd
        }
    }
    if (session.loopEndMs > maxMs) maxMs = session.loopEndMs
    return maxMs
}

private fun clipLengthMs(clip: TrackClip, durations: Map<String, Long>): Long {
    clip.endMs?.let { end -> return (end - clip.startMs).coerceAtLeast(0L) }
    val duration = durations[clip.path] ?: durations[File(clip.path).name] ?: 5_000L
    return (duration - clip.startMs).coerceAtLeast(0L)
}

private fun formatNumeric(value: Float, decimals: Int): String = if (decimals <= 0) {
    value.roundToLong().toString()
} else {
    String.format(Locale.US, "%.${decimals}f", value)
}

private fun decodeClip(context: Context, path: String): DecodedAudio {
    val bytes = readClipBytes(context, path)
    return OfflineAudioEditor.decodeWav(bytes)
}

private fun readClipBytes(context: Context, path: String): ByteArray {
    val limit = OfflineAudioEditor.MAX_FILE_BYTES
    if (path.startsWith("content://")) {
        val uri = Uri.parse(path)
        val input = context.contentResolver.openInputStream(uri)
            ?: throw IllegalArgumentException("Cannot open $path")
        return input.use { readBounded(it, limit) }
    }
    if (path.startsWith("file://")) {
        val parsed = Uri.parse(path)
        val filePath = parsed.path ?: throw IllegalArgumentException("Invalid file URI $path")
        return readFileBytes(File(filePath), limit)
    }
    return readFileBytes(File(path), limit)
}

private fun readFileBytes(file: File, limit: Long): ByteArray {
    if (!file.isFile) throw IllegalArgumentException("File not found: ${file.name}")
    if (file.length() > limit) {
        throw IllegalArgumentException("${file.name} exceeds ${limit / (1024 * 1024)} MiB limit")
    }
    return file.readBytes()
}

private fun readBounded(input: InputStream, limit: Long): ByteArray {
    val out = ByteArrayOutputStream()
    val buffer = ByteArray(8192)
    var total = 0L
    while (true) {
        val count = input.read(buffer)
        if (count < 0) break
        total += count
        if (total > limit) {
            throw IllegalArgumentException("Clip exceeds ${limit / (1024 * 1024)} MiB limit")
        }
        out.write(buffer, 0, count)
    }
    return out.toByteArray()
}

private fun parseHexColor(value: String, fallback: Color): Color = try {
    val hex = value.trim().removePrefix("#")
    when (hex.length) {
        6 -> Color(0xFF000000L or hex.toLong(16))
        8 -> Color(hex.toLong(16))
        else -> fallback
    }
} catch (_: Exception) {
    fallback
}

private fun formatDb(db: Float): String {
    val text = String.format(Locale.US, "%.1f", db)
    return if (db > 0f) "+$text" else text
}

private fun formatPanValue(pan: Float): String = when {
    pan < -0.05f -> "L${(-pan * 100).roundToInt()}"
    pan > 0.05f -> "R${(pan * 100).roundToInt()}"
    else -> "C"
}
