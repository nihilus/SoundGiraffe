package com.soundgiraffe.app.ui.screens

import android.net.Uri
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.ArrowBack
import androidx.compose.material.icons.filled.Pause
import androidx.compose.material.icons.filled.PlayArrow
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.TextMeasurer
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.drawText
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.rememberTextMeasurer
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.media3.session.MediaController
import com.soundgiraffe.app.data.LibraryRepository
import com.soundgiraffe.app.data.WaveformAnalyzer
import com.soundgiraffe.app.data.formatDuration
import com.soundgiraffe.app.ui.PlayerSnapshot
import com.soundgiraffe.app.ui.rememberPlayerState
import com.soundgiraffe.app.ui.theme.LcdPanel
import com.soundgiraffe.app.ui.theme.LocalSkinColors
import com.soundgiraffe.app.ui.theme.WinampBevelButton
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.isActive
import kotlinx.coroutines.withContext
import kotlin.math.abs
import kotlin.math.ceil

private val ZOOM_LEVELS = intArrayOf(1, 2, 4, 8)
private val RULER_STEPS_SECONDS = doubleArrayOf(
    1.0, 2.0, 5.0, 10.0, 15.0, 30.0, 60.0, 120.0, 300.0, 600.0, 1800.0, 3600.0,
)
private const val SCRUB_STEP_MS = 5_000L
private const val LOOP_WATCH_INTERVAL_MS = 100L
private const val WAVEFORM_CLICK_SLOP_DP = 6f
private const val PLAYHEAD_GRAB_DP = 18f
private const val WAVEFORM_ANALYSIS_BUCKETS = 1024

private data class WaveformAnalysisState(
    val loading: Boolean = false,
    val peaks: WaveformAnalyzer.Peaks? = null,
)

@Composable
fun WaveformScreen(
    controller: MediaController?,
    repository: LibraryRepository,
    onBack: () -> Unit,
    modifier: Modifier = Modifier,
    peaks: FloatArray? = null,
    peaksLoading: Boolean = false,
) {
    val colors = LocalSkinColors.current
    val context = LocalContext.current
    val playerState by rememberPlayerState(controller)
    val libraryDurations = remember(repository) {
        repository.loadLocalTracks().associate { it.id to it.durationMs }
    }
    val durationMs = playerState.durationMs.takeIf { it > 0L }
        ?: libraryDurations[playerState.mediaId].takeIf { it != null && it > 0L }
        ?: 0L

    val useInternalAnalysis = peaks == null && !peaksLoading
    val analysis by produceState<WaveformAnalysisState>(
        initialValue = WaveformAnalysisState(),
        playerState.uri,
        context,
        useInternalAnalysis,
    ) {
        value = WaveformAnalysisState()
        if (!useInternalAnalysis) return@produceState
        val uri = playerState.uri
            .takeIf { it.isNotBlank() }
            ?.let { runCatching { Uri.parse(it) }.getOrNull() }
            ?: return@produceState
        if (!WaveformAnalyzer.isLocalUri(uri)) return@produceState
        value = WaveformAnalysisState(loading = true)
        val decoded = withContext(Dispatchers.IO) {
            runCatching {
                WaveformAnalyzer.analyze(context, uri, WAVEFORM_ANALYSIS_BUCKETS)
            }.getOrNull()
        }
        value = WaveformAnalysisState(loading = false, peaks = decoded)
    }
    val decodedPeaks = peaks ?: analysis.peaks?.buckets
    val syntheticSeed = remember(playerState.mediaId, durationMs) {
        waveformSeed(playerState.mediaId, durationMs)
    }
    val syntheticPeaks = remember(durationMs, syntheticSeed) {
        WaveformAnalyzer.renderSynthetic(durationMs, WAVEFORM_ANALYSIS_BUCKETS, syntheticSeed)
    }
    val waveformPeaks = decodedPeaks ?: syntheticPeaks
    val waveformLoading = peaksLoading || (peaks == null && analysis.loading)

    var zoomIndex by remember { mutableStateOf(0) }
    var scrollOffsetPx by remember { mutableStateOf(0f) }
    var viewportPx by remember { mutableStateOf(1f) }
    var loopA by remember { mutableStateOf<Long?>(null) }
    var loopB by remember { mutableStateOf<Long?>(null) }
    val zoom = ZOOM_LEVELS[zoomIndex]
    val maxScrollPx = ((zoom - 1) * viewportPx).coerceAtLeast(0f)
    val scrollPx = scrollOffsetPx.coerceIn(0f, maxScrollPx)
    val visibleDurationMs = durationMs / zoom
    val visibleStartMs = (scrollPx / (viewportPx * zoom)) * durationMs
    val textMeasurer = rememberTextMeasurer()

    fun seekTo(ms: Long) {
        if (durationMs <= 0L) return
        controller?.seekTo(ms.coerceIn(0L, durationMs))
    }

    fun timeToX(ms: Long): Float =
        ((ms - visibleStartMs) / visibleDurationMs.toFloat()) * viewportPx

    fun xToTime(x: Float): Long =
        (visibleStartMs + (x / viewportPx) * visibleDurationMs).toLong().coerceIn(0L, durationMs)

    fun setZoom(nextIndex: Int) {
        val clamped = nextIndex.coerceIn(0, ZOOM_LEVELS.lastIndex)
        val oldZoom = ZOOM_LEVELS[zoomIndex]
        val newZoom = ZOOM_LEVELS[clamped]
        val centerFraction = ((scrollPx + viewportPx / 2f) / (viewportPx * oldZoom)).coerceIn(0f, 1f)
        zoomIndex = clamped
        scrollOffsetPx = (centerFraction * viewportPx * newZoom - viewportPx / 2f)
            .coerceIn(0f, ((newZoom - 1) * viewportPx).coerceAtLeast(0f))
    }

    LaunchedEffect(playerState.mediaId, playerState.uri) {
        loopA = null
        loopB = null
        scrollOffsetPx = 0f
        zoomIndex = 0
    }

    LaunchedEffect(controller, playerState.isPlaying, durationMs, zoom, loopA, loopB) {
        if (!playerState.isPlaying || durationMs <= 0L) return@LaunchedEffect
        while (isActive) {
            delay(LOOP_WATCH_INTERVAL_MS)
            val ctrl = controller ?: break
            val position = ctrl.currentPosition.coerceAtLeast(0L)
            val a = loopA
            val b = loopB
            if (a != null && b != null && b > a && position >= b) {
                ctrl.seekTo(a)
            }
            if (zoom > 1 && viewportPx > 0f) {
                val start = (scrollOffsetPx / (viewportPx * zoom)) * durationMs
                val x = ((position - start) / (durationMs / zoom)) * viewportPx
                if (x < 0f || x > viewportPx) {
                    scrollOffsetPx = (
                        (position.toFloat() / durationMs) * viewportPx * zoom - viewportPx / 2f
                        ).coerceIn(0f, (zoom - 1) * viewportPx)
                }
            }
        }
    }

    val seekAtX = rememberUpdatedState { x: Float -> seekTo(xToTime(x)) }
    val panBy = rememberUpdatedState { dx: Float ->
        scrollOffsetPx = (scrollOffsetPx - dx).coerceIn(0f, maxScrollPx)
    }
    val playheadX = rememberUpdatedState { timeToX(playerState.positionMs) }

    val startA = loopA
    val endB = loopB
    val loopStatus = when {
        startA != null && endB != null && endB > startA ->
            "LOOP A-B  ${formatDuration(startA)} - ${formatDuration(endB)}"
        startA != null -> "LOOP A  ${formatDuration(startA)}  (set B)"
        else -> "LOOP OFF"
    }
    val headerStatus = buildString {
        append(if (playerState.isPlaying) "PLAY" else "PAUSED")
        append("  ${formatDuration(playerState.positionMs)} / ${formatDuration(durationMs)}")
        append("  ZOOM ${zoom}x")
        append("  $loopStatus")
        if (waveformLoading) append("  ANALYZING")
    }

    Column(
        modifier = modifier
            .fillMaxSize()
            .verticalScroll(rememberScrollState())
            .background(colors.chrome)
            .padding(12.dp),
        verticalArrangement = Arrangement.spacedBy(10.dp),
    ) {
        Row(
            modifier = Modifier.fillMaxWidth(),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            WinampBevelButton(
                label = "Back",
                onClick = onBack,
                icon = Icons.AutoMirrored.Filled.ArrowBack,
            )
            Text(
                text = "WAVEFORM TIMELINE",
                style = MaterialTheme.typography.titleMedium,
                color = colors.text,
                letterSpacing = 2.sp,
            )
        }

        LcdPanel(
            title = playerState.title.ifBlank { "No track loaded" },
            subtitle = listOf(playerState.artist, playerState.album)
                .filter { it.isNotBlank() }
                .joinToString(" — "),
            status = headerStatus,
            marquee = playerState.title.length > 26,
        )

        Box(
            modifier = Modifier
                .fillMaxWidth()
                .border(2.dp, colors.bevel_dark, RoundedCornerShape(3.dp))
                .background(colors.lcd_bg)
                .onSizeChanged { viewportPx = it.width.toFloat().coerceAtLeast(1f) }
                .pointerInput(Unit) {
                    val slop = WAVEFORM_CLICK_SLOP_DP.dp.toPx()
                    val grabRadius = PLAYHEAD_GRAB_DP.dp.toPx()
                    awaitEachGesture {
                        val down = awaitFirstDown(requireUnconsumed = false)
                        val startX = down.position.x
                        val scrubbing = abs(startX - playheadX.value()) <= grabRadius
                        var lastX = startX
                        var dragging = false
                        do {
                            val event = awaitPointerEvent()
                            val change = event.changes.firstOrNull() ?: break
                            val x = change.position.x
                            if (!dragging && abs(x - startX) > slop) dragging = true
                            if (dragging) {
                                if (scrubbing) seekAtX.value(x) else panBy.value(x - lastX)
                                change.consume()
                            }
                            lastX = x
                        } while (event.changes.any { it.pressed })
                        if (!dragging) seekAtX.value(startX)
                    }
                },
        ) {
            WaveformCanvas(
                state = playerState,
                durationMs = durationMs,
                zoom = zoom,
                visibleStartMs = visibleStartMs,
                visibleDurationMs = visibleDurationMs,
                loopA = loopA,
                loopB = loopB,
                peaks = waveformPeaks,
                textMeasurer = textMeasurer,
                modifier = Modifier.fillMaxWidth(),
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
                label = "-5s",
                onClick = { seekTo(playerState.positionMs - SCRUB_STEP_MS) },
                enabled = durationMs > 0L,
            )
            WinampBevelButton(
                label = if (playerState.isPlaying) "Pause" else "Play",
                onClick = { if (playerState.isPlaying) controller?.pause() else controller?.play() },
                active = playerState.isPlaying,
                icon = if (playerState.isPlaying) Icons.Filled.Pause else Icons.Filled.PlayArrow,
            )
            WinampBevelButton(
                label = "+5s",
                onClick = { seekTo(playerState.positionMs + SCRUB_STEP_MS) },
                enabled = durationMs > 0L,
            )
            WinampBevelButton(
                label = "Set A",
                onClick = {
                    val pos = playerState.positionMs.coerceIn(0L, durationMs)
                    loopA = pos
                    val currentB = loopB
                    if (currentB != null && currentB <= pos) loopB = null
                },
                active = loopA != null,
                enabled = durationMs > 0L,
            )
            WinampBevelButton(
                label = "Set B",
                onClick = {
                    val pos = playerState.positionMs.coerceIn(0L, durationMs)
                    val a = loopA ?: 0L
                    loopA = a
                    if (pos > a) loopB = pos
                },
                active = loopB != null,
                enabled = durationMs > 0L,
            )
            WinampBevelButton(
                label = "Clear Loop",
                onClick = { loopA = null; loopB = null },
                enabled = loopA != null || loopB != null,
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
                label = "Zoom -",
                onClick = { setZoom(zoomIndex - 1) },
                enabled = zoomIndex > 0,
            )
            ZOOM_LEVELS.forEachIndexed { index, level ->
                WinampBevelButton(
                    label = "${level}x",
                    onClick = { setZoom(index) },
                    active = zoomIndex == index,
                )
            }
            WinampBevelButton(
                label = "Zoom +",
                onClick = { setZoom(zoomIndex + 1) },
                enabled = zoomIndex < ZOOM_LEVELS.lastIndex,
            )
            if (zoom > 1) {
                WinampBevelButton(
                    label = "Reset View",
                    onClick = { scrollOffsetPx = 0f },
                )
            }
        }

        Surface(
            modifier = Modifier.fillMaxWidth(),
            color = colors.panel,
            border = BorderStroke(1.dp, colors.bevel_dark),
            shape = RoundedCornerShape(3.dp),
        ) {
            Text(
                text = "Click or drag the playhead to seek. Drag the waveform to scroll when zoomed. $loopStatus",
                color = colors.text,
                style = MaterialTheme.typography.bodySmall,
                modifier = Modifier.padding(10.dp),
            )
        }
    }
}

@Composable
private fun WaveformCanvas(
    state: PlayerSnapshot,
    durationMs: Long,
    zoom: Int,
    visibleStartMs: Float,
    visibleDurationMs: Long,
    loopA: Long?,
    loopB: Long?,
    peaks: FloatArray,
    textMeasurer: TextMeasurer,
    modifier: Modifier = Modifier,
) {
    val colors = LocalSkinColors.current
    Canvas(modifier = modifier.height(184.dp)) {
        val rulerHeight = 24.dp.toPx()
        val waveTop = rulerHeight
        val waveHeight = size.height - rulerHeight
        val centerY = waveTop + waveHeight / 2f
        val teal = Color(
            red = (colors.lcd_fg.red * 0.25f).coerceAtMost(1f),
            green = (colors.lcd_fg.green * 0.85f + 0.1f).coerceAtMost(1f),
            blue = (colors.lcd_fg.blue * 0.4f + 0.45f).coerceAtMost(1f),
            alpha = colors.lcd_fg.alpha,
        )
        val playedBrush = Brush.verticalGradient(
            listOf(colors.lcd_fg, teal, colors.lcd_fg),
            startY = waveTop,
            endY = waveTop + waveHeight,
        )
        val unplayedBrush = Brush.verticalGradient(
            listOf(
                colors.lcd_fg.copy(alpha = 0.42f),
                teal.copy(alpha = 0.42f),
                colors.lcd_fg.copy(alpha = 0.42f),
            ),
            startY = waveTop,
            endY = waveTop + waveHeight,
        )
        val tickStyle = TextStyle(
            color = colors.lcd_fg.copy(alpha = 0.8f),
            fontFamily = FontFamily.Monospace,
            fontSize = 10.sp,
        )
        val labelStyle = TextStyle(
            color = colors.lcd_fg,
            fontFamily = FontFamily.Monospace,
            fontSize = 11.sp,
        )
        val blueFill = Color(0xFF2E7CF6).copy(alpha = 0.24f)
        val blueLine = Color(0xFF66B2FF)

        fun timeToX(ms: Long): Float =
            ((ms - visibleStartMs) / visibleDurationMs.toFloat()) * size.width

        drawRect(colors.lcd_bg)
        drawLine(
            color = colors.lcd_fg.copy(alpha = 0.35f),
            start = Offset(0f, rulerHeight),
            end = Offset(size.width, rulerHeight),
            strokeWidth = 1.dp.toPx(),
        )
        drawLine(
            color = colors.lcd_fg.copy(alpha = 0.25f),
            start = Offset(0f, centerY),
            end = Offset(size.width, centerY),
            strokeWidth = 1.dp.toPx(),
        )

        if (durationMs <= 0L || visibleDurationMs <= 0L) {
            val text = "LOAD A TRACK TO VIEW WAVEFORM"
            val layout = textMeasurer.measure(text, labelStyle)
            drawText(
                textMeasurer,
                text,
                topLeft = Offset(
                    (size.width - layout.size.width) / 2f,
                    centerY - layout.size.height / 2f,
                ),
                style = labelStyle,
            )
            return@Canvas
        }

        val targetTickPx = 90.dp.toPx()
        val step = RULER_STEPS_SECONDS.firstOrNull {
            it >= (visibleDurationMs / 1000.0) * (targetTickPx / size.width)
        } ?: RULER_STEPS_SECONDS.last()
        val firstTick = ceil(visibleStartMs / 1000.0 / step) * step
        var tickSeconds = firstTick
        while (tickSeconds * 1000.0 <= visibleStartMs + visibleDurationMs) {
            val ms = (tickSeconds * 1000.0).toLong()
            val x = timeToX(ms)
            drawLine(
                color = colors.lcd_fg.copy(alpha = 0.65f),
                start = Offset(x, rulerHeight - 7.dp.toPx()),
                end = Offset(x, rulerHeight),
                strokeWidth = 1.dp.toPx(),
            )
            drawLine(
                color = colors.lcd_fg.copy(alpha = 0.12f),
                start = Offset(x, rulerHeight),
                end = Offset(x, size.height),
                strokeWidth = 1.dp.toPx(),
            )
            val label = formatDuration(ms)
            if (x + 4.dp.toPx() < size.width - 28.dp.toPx()) {
                drawText(
                    textMeasurer,
                    label,
                    topLeft = Offset(x + 3.dp.toPx(), 4.dp.toPx()),
                    style = tickStyle,
                )
            }
            tickSeconds += step
        }

        val pitch = 3.5.dp.toPx()
        val barWidth = (pitch * 0.68f).coerceAtLeast(1f)
        val barCount = ceil(size.width / pitch).toInt().coerceAtLeast(1)
        val maxHalfHeight = waveHeight / 2f - 4.dp.toPx()
        val durationFloat = durationMs.toFloat()

        for (i in 0 until barCount) {
            val x = i * pitch
            val timeMs = visibleStartMs + (x / size.width) * visibleDurationMs
            if (timeMs < 0f || timeMs > durationFloat) continue
            val endMs = (visibleStartMs + ((x + pitch) / size.width) * visibleDurationMs)
                .coerceAtMost(durationFloat)
            val amplitude = peakForTimeRange(peaks, durationMs, timeMs, endMs)
            val half = (amplitude * maxHalfHeight).coerceAtLeast(1.dp.toPx())
            drawRect(
                brush = if (timeMs <= state.positionMs.toFloat()) playedBrush else unplayedBrush,
                topLeft = Offset(x, centerY - half),
                size = Size(barWidth, half * 2f),
            )
        }

        val a = loopA
        val b = loopB
        if (a != null && b != null && b > a) {
            val left = timeToX(a).coerceIn(0f, size.width)
            val right = timeToX(b).coerceIn(0f, size.width)
            drawRect(
                color = blueFill,
                topLeft = Offset(left, rulerHeight),
                size = Size((right - left).coerceAtLeast(0f), waveHeight),
            )
            drawLine(blueLine, Offset(left, 0f), Offset(left, size.height), 1.5.dp.toPx())
            drawLine(blueLine, Offset(right, 0f), Offset(right, size.height), 1.5.dp.toPx())
            drawText(textMeasurer, "A", Offset(left + 3.dp.toPx(), 4.dp.toPx()), style = tickStyle.copy(color = blueLine))
            drawText(textMeasurer, "B", Offset(right + 3.dp.toPx(), 4.dp.toPx()), style = tickStyle.copy(color = blueLine))
        } else if (a != null) {
            val left = timeToX(a).coerceIn(0f, size.width)
            drawLine(blueLine, Offset(left, 0f), Offset(left, size.height), 1.5.dp.toPx())
            drawText(textMeasurer, "A", Offset(left + 3.dp.toPx(), 4.dp.toPx()), style = tickStyle.copy(color = blueLine))
        }

        val playheadX = timeToX(state.positionMs).coerceIn(0f, size.width)
        drawLine(
            color = colors.lcd_fg,
            start = Offset(playheadX, 0f),
            end = Offset(playheadX, size.height),
            strokeWidth = 2.dp.toPx(),
        )
        val handle = Path().apply {
            moveTo(playheadX, rulerHeight)
            lineTo(playheadX - 6.dp.toPx(), 2.dp.toPx())
            lineTo(playheadX + 6.dp.toPx(), 2.dp.toPx())
            close()
        }
        drawPath(handle, color = colors.lcd_fg)
        val positionLabel = formatDuration(state.positionMs)
        val labelLayout = textMeasurer.measure(positionLabel, labelStyle)
        val labelX = (playheadX + 8.dp.toPx()).coerceAtMost(
            (size.width - labelLayout.size.width - 2.dp.toPx()).coerceAtLeast(0f),
        )
        drawText(
            textMeasurer,
            positionLabel,
            topLeft = Offset(labelX, 4.dp.toPx()),
            style = labelStyle,
        )
        drawText(
            textMeasurer,
            "${zoom}x",
            topLeft = Offset(size.width - 36.dp.toPx(), size.height - 18.dp.toPx()),
            style = tickStyle,
        )
    }
}

private val FNV_OFFSET_BASIS = 0xcbf29ce484222325uL.toLong()
private val GOLDEN_RATIO_64 = 0x9E3779B97F4A7C15uL.toLong()

private fun waveformSeed(mediaId: String, durationMs: Long): Long {
    var hash = FNV_OFFSET_BASIS
    for (byte in mediaId.toByteArray(Charsets.UTF_8)) {
        hash = (hash xor (byte.toLong() and 0xffL)) * 0x100000001b3L
    }
    return hash xor (durationMs * GOLDEN_RATIO_64)
}

private fun peakForTimeRange(
    peaks: FloatArray,
    durationMs: Long,
    startMs: Float,
    endMs: Float,
): Float {
    if (peaks.isEmpty() || durationMs <= 0L) return 0f
    val duration = durationMs.toFloat()
    val startRatio = (startMs / duration).coerceIn(0f, 1f)
    val endRatio = (endMs / duration).coerceIn(0f, 1f)
    val lastIndex = peaks.lastIndex
    val first = (startRatio * peaks.size).toInt().coerceIn(0, lastIndex)
    val last = (endRatio * peaks.size).toInt().coerceIn(first, lastIndex)
    var maxPeak = 0f
    for (index in first..last) {
        val value = peaks[index]
        if (value > maxPeak) maxPeak = value
    }
    return maxPeak.coerceIn(0f, 1f)
}
