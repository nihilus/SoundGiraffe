package com.soundgiraffe.app.ui.theme

import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.LinearEasing
import androidx.compose.animation.core.RepeatMode
import androidx.compose.animation.core.animateDpAsState
import androidx.compose.animation.core.animateFloat
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.infiniteRepeatable
import androidx.compose.animation.core.rememberInfiniteTransition
import androidx.compose.animation.core.tween
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.collectIsHoveredAsState
import androidx.compose.foundation.interaction.collectIsPressedAsState
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Star
import androidx.compose.material.icons.outlined.StarBorder
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Shapes
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Shadow
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.lerp
import androidx.compose.ui.graphics.luminance
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.soundgiraffe.app.data.AudioVisualizer
import com.soundgiraffe.app.data.SkinPalette
import kotlinx.coroutines.delay
import kotlinx.coroutines.isActive
import kotlin.math.cos
import kotlin.math.sin

data class SkinColors(
    val chrome: Color,
    val panel: Color,
    val raised: Color,
    val lcd_bg: Color,
    val lcd_fg: Color,
    val accent: Color,
    val text: Color,
    val bevel_light: Color,
    val bevel_dark: Color,
    val gold: Color = Color(0xFFF5B544),
    val outline: Color = bevel_dark,
    val onAccent: Color = Color.White,
    val isDark: Boolean = true,
    val squared: Boolean = false,
    val displayName: String = "SoundGiraffe",
    val header: Color = chrome,
    val spectrum: List<Color> = listOf(accent, lcd_fg),
)

const val SKIN_FOLLOW_OS = "MODERN"
const val SKIN_MODERN_LIGHT = "MODERN_LIGHT"
const val SKIN_MODERN_DARK = "MODERN_DARK"
const val SKIN_CHROME = "CHROME"
const val SKIN_WINAMP_CLASSIC = "WINAMP_CLASSIC"
const val SKIN_WINAMP_MIDNIGHT = "WINAMP_MIDNIGHT"
const val SKIN_XMMS = "XMMS"
const val SKIN_AUDACITY = "AUDACITY"
const val SKIN_CUSTOM = "CUSTOM"

/** Labels and stored mode values shown in Settings. */
fun skinOptions(): List<Pair<String, String>> = listOf(
    "Follow OS" to SKIN_FOLLOW_OS,
    "Modern Light" to SKIN_MODERN_LIGHT,
    "Modern Dark" to SKIN_MODERN_DARK,
    "Chrome" to SKIN_CHROME,
    "Winamp Classic" to SKIN_WINAMP_CLASSIC,
    "Winamp Midnight" to SKIN_WINAMP_MIDNIGHT,
    "XMMS" to SKIN_XMMS,
    "Audacity" to SKIN_AUDACITY,
    "Custom from sync" to SKIN_CUSTOM,
)

val LocalSkinColors = staticCompositionLocalOf { chromeColors() }

private fun hexColor(value: String, fallback: Color): Color = try {
    val hex = value.trim().trimStart('#')
    if (hex.length == 6) Color(0xFF000000L or hex.toLong(16)) else fallback
} catch (_: Exception) {
    fallback
}

private val WINAMP_SPECTRUM = listOf(
    Color(0xFF35FF35),
    Color(0xFFFFFF33),
    Color(0xFFFFA020),
    Color(0xFFFF3B30),
)

private fun fromPalette(
    p: SkinPalette,
    header: Color = hexColor(p.chrome, Color(0xFF6E727A)),
    spectrum: List<Color> = emptyList(),
): SkinColors {
    val accent = hexColor(p.accent, Color(0xFF7AD86E))
    val bevelLight = hexColor(p.bevel_light, Color(0xFFB4BAC2))
    val bevelDark = hexColor(p.bevel_dark, Color(0xFF363940))
    val text = hexColor(p.text, Color(0xFFF2F2EE))
    val lcdFg = hexColor(p.lcd_fg, Color(0xFF5BEB5B))
    return SkinColors(
        chrome = hexColor(p.chrome, Color(0xFF6E727A)),
        panel = hexColor(p.panel, Color(0xFF5A5E66)),
        raised = hexColor(p.raised, Color(0xFF8A8F98)),
        lcd_bg = hexColor(p.lcd_bg, Color(0xFF0A120A)),
        lcd_fg = lcdFg,
        accent = accent,
        text = text,
        bevel_light = bevelLight,
        bevel_dark = bevelDark,
        gold = Color(0xFFF5B544),
        outline = if (p.dark) bevelLight.copy(alpha = 0.28f) else bevelDark.copy(alpha = 0.45f),
        onAccent = if (accent.luminance() > 0.52f) Color(0xFF07111C) else Color.White,
        isDark = p.dark,
        squared = true,
        displayName = p.name,
        header = header,
        spectrum = spectrum.ifEmpty { listOf(lcdFg, accent) },
    )
}

/** Original chrome look shared with the desktop palette defaults. */
private fun chromeColors(): SkinColors = fromPalette(SkinPalette(), spectrum = WINAMP_SPECTRUM)

/** Winamp Classic 2.x: dark slate-indigo chassis, black-green playlist and pure black green LCD. */
private fun winampClassicColors(): SkinColors = fromPalette(
    SkinPalette(
        name = "Winamp Classic",
        dark = true,
        chrome = "#242B40",
        panel = "#0C130E",
        raised = "#17231A",
        lcd_bg = "#000000",
        lcd_fg = "#00FF00",
        accent = "#00FF00",
        text = "#EAF2EA",
        bevel_light = "#8C97B8",
        bevel_dark = "#070A12",
    ),
    header = Color(0xFF343E5C),
    spectrum = WINAMP_SPECTRUM,
)

/** Winamp Midnight: deep blue-slate Winamp chassis with mint LCD and a cool spectrum. */
private fun winampMidnightColors(): SkinColors = fromPalette(
    SkinPalette(
        name = "Winamp Midnight",
        dark = true,
        chrome = "#2E3540",
        panel = "#202732",
        raised = "#3A4350",
        lcd_bg = "#08100B",
        lcd_fg = "#62F2A2",
        accent = "#6EC2FF",
        text = "#E6EDF5",
        bevel_light = "#626F80",
        bevel_dark = "#12161D",
    ),
    header = Color(0xFF252D3A),
    spectrum = listOf(Color(0xFF62F2A2), Color(0xFF8CE0FF), Color(0xFFC6A0FF)),
)

/** XMMS: charcoal graphite chassis, blue-slate titlebar and black teal-green LCD. */
private fun xmmsColors(): SkinColors = fromPalette(
    SkinPalette(
        name = "XMMS",
        dark = true,
        chrome = "#3D464D",
        panel = "#2B3238",
        raised = "#4C5760",
        lcd_bg = "#000000",
        lcd_fg = "#33FF66",
        accent = "#33FF66",
        text = "#DCE6EC",
        bevel_light = "#7C8D9A",
        bevel_dark = "#171B1F",
    ),
    header = Color(0xFF3E4F66),
    spectrum = listOf(Color(0xFF33FF66), Color(0xFF66FFB2), Color(0xFF2CC9A8)),
)

/** Audacity 3.x/Classic: neutral gray toolbar, blue accent and dark waveform/peak panel. */
private fun audacityColors(): SkinColors = fromPalette(
    SkinPalette(
        name = "Audacity",
        dark = false,
        chrome = "#D9DDE3",
        panel = "#B9C0C9",
        raised = "#E6E9EE",
        lcd_bg = "#1E2430",
        lcd_fg = "#5CE65C",
        accent = "#4A6FA5",
        text = "#1A2029",
        bevel_light = "#FFFFFF",
        bevel_dark = "#6A7078",
    ),
    header = Color(0xFFD9DDE3),
    spectrum = listOf(Color(0xFFB6FFD9), Color(0xFF5CE65C), Color(0xFF2BB7A8)),
)

private fun modernLightColors(): SkinColors = SkinColors(
    chrome = Color(0xFFE8EEF6),
    panel = Color(0xFFF2F5FA),
    raised = Color(0xFFFFFFFF),
    lcd_bg = Color(0xFF0B1526),
    lcd_fg = Color(0xFF6EC8FF),
    accent = Color(0xFF1F6FEB),
    text = Color(0xFF152033),
    bevel_light = Color(0xFFFFFFFF),
    bevel_dark = Color(0xFFC5D0E0),
    gold = Color(0xFFE09A2B),
    outline = Color(0xFFD6DFEC),
    onAccent = Color.White,
    isDark = false,
    squared = false,
    displayName = "Modern Light",
    header = Color(0xFFFFFFFF),
    spectrum = listOf(Color(0xFFE09A2B), Color(0xFF6EC8FF), Color(0xFF1F6FEB)),
)

private fun modernDarkColors(): SkinColors = SkinColors(
    chrome = Color(0xFF1B232D),
    panel = Color(0xFF151A20),
    raised = Color(0xFF232C37),
    lcd_bg = Color(0xFF0B1118),
    lcd_fg = Color(0xFF6EC8FF),
    accent = Color(0xFF4EA1FF),
    text = Color(0xFFEFF3F8),
    bevel_light = Color(0xFF3C4B5D),
    bevel_dark = Color(0xFF0C1015),
    gold = Color(0xFFF5B544),
    outline = Color(0xFF34404F),
    onAccent = Color(0xFF06101F),
    isDark = true,
    squared = false,
    displayName = "Modern Dark",
    header = Color(0xFF1F2935),
    spectrum = listOf(Color(0xFFF5B544), Color(0xFF6EC8FF), Color(0xFF4EA1FF)),
)

private fun isDarkSkin(mode: String, custom: SkinPalette, systemDark: Boolean): Boolean =
    when (normalizeMode(mode)) {
        SKIN_MODERN_DARK, SKIN_WINAMP_CLASSIC, SKIN_WINAMP_MIDNIGHT, SKIN_XMMS -> true
        SKIN_MODERN_LIGHT, SKIN_CHROME, SKIN_AUDACITY -> false
        SKIN_CUSTOM -> custom.dark
        else -> systemDark
    }

private fun normalizeMode(mode: String): String = mode.trim().uppercase().replace('-', '_')

@Composable
fun rememberSkinColors(mode: String, custom: SkinPalette): SkinColors {
    val darkTheme = isSystemInDarkTheme()
    return remember(mode, custom, darkTheme) {
        when (val key = normalizeMode(mode)) {
            SKIN_CHROME, "WINAMP" -> chromeColors()
            SKIN_WINAMP_CLASSIC -> winampClassicColors()
            SKIN_WINAMP_MIDNIGHT -> winampMidnightColors()
            SKIN_XMMS -> xmmsColors()
            SKIN_AUDACITY -> audacityColors()
            SKIN_MODERN_LIGHT -> modernLightColors()
            SKIN_MODERN_DARK -> modernDarkColors()
            SKIN_CUSTOM, SKIN_FOLLOW_OS, "MODERN", "" -> {
                if (key == SKIN_CUSTOM) fromPalette(custom)
                else if (darkTheme) modernDarkColors() else modernLightColors()
            }
            else -> if (key.contains("CLASSIC")) winampClassicColors()
            else if (key.contains("MIDNIGHT")) winampMidnightColors()
            else if (key.contains("XMMS")) xmmsColors()
            else if (key.contains("AUDACITY")) audacityColors()
            else fromPalette(custom)
        }
    }
}

@Composable
fun SkinTheme(
    mode: String,
    custom: SkinPalette,
    content: @Composable () -> Unit,
) {
    val colors = rememberSkinColors(mode, custom)
    val dark = isDarkSkin(mode, custom, isSystemInDarkTheme())
    val scheme = if (dark) {
        darkColorScheme(
            primary = colors.accent,
            onPrimary = colors.onAccent,
            primaryContainer = lerp(colors.panel, colors.accent, 0.30f),
            onPrimaryContainer = colors.text,
            secondary = colors.gold,
            onSecondary = Color(0xFF1D1403),
            secondaryContainer = lerp(colors.panel, colors.gold, 0.26f),
            onSecondaryContainer = colors.text,
            tertiary = colors.lcd_fg,
            onTertiary = colors.lcd_bg,
            background = colors.panel,
            onBackground = colors.text,
            surface = colors.raised,
            onSurface = colors.text,
            surfaceVariant = colors.chrome,
            onSurfaceVariant = colors.text.copy(alpha = 0.72f),
            outline = colors.outline,
            outlineVariant = colors.outline.copy(alpha = 0.55f),
            error = Color(0xFFFF6B6B),
            onError = Color(0xFF1A0505),
        )
    } else {
        lightColorScheme(
            primary = colors.accent,
            onPrimary = colors.onAccent,
            primaryContainer = lerp(colors.raised, colors.accent, 0.13f),
            onPrimaryContainer = colors.text,
            secondary = Color(0xFFB27412),
            onSecondary = Color.White,
            secondaryContainer = lerp(colors.raised, colors.gold, 0.20f),
            onSecondaryContainer = colors.text,
            tertiary = colors.lcd_fg,
            onTertiary = colors.lcd_bg,
            background = colors.panel,
            onBackground = colors.text,
            surface = colors.raised,
            onSurface = colors.text,
            surfaceVariant = colors.chrome,
            onSurfaceVariant = colors.text.copy(alpha = 0.72f),
            outline = colors.outline,
            outlineVariant = colors.outline.copy(alpha = 0.55f),
            error = Color(0xFFB3261E),
            onError = Color.White,
        )
    }
    val radius = if (colors.squared) 3.dp else 16.dp
    val shapes = Shapes(
        extraSmall = RoundedCornerShape(if (colors.squared) 2.dp else 8.dp),
        small = RoundedCornerShape(if (colors.squared) 3.dp else 12.dp),
        medium = RoundedCornerShape(radius),
        large = RoundedCornerShape(if (colors.squared) 3.dp else 20.dp),
        extraLarge = RoundedCornerShape(if (colors.squared) 3.dp else 26.dp),
    )
    CompositionLocalProvider(LocalSkinColors provides colors) {
        MaterialTheme(colorScheme = scheme, shapes = shapes, content = content)
    }
}

/** Green-on-black LCD display with an optional scrolling marquee title. */
@Composable
fun LcdPanel(
    title: String,
    subtitle: String = "",
    status: String = "",
    modifier: Modifier = Modifier,
    marquee: Boolean = false,
    readout: String = "",
) {
    val colors = LocalSkinColors.current
    val transition = rememberInfiniteTransition(label = "lcdMarquee")
    val progress by transition.animateFloat(
        initialValue = 0f,
        targetValue = 1f,
        animationSpec = infiniteRepeatable(
            animation = tween(
                durationMillis = (title.length * 180).coerceAtLeast(7000),
                easing = LinearEasing,
            ),
            repeatMode = RepeatMode.Restart,
        ),
        label = "lcdMarqueeProgress",
    )
    val shape = RoundedCornerShape(8.dp)
    val glowAlpha = if (colors.squared) 0.55f else 0.38f
    val titleStyle = TextStyle(
        fontFamily = FontFamily.Monospace,
        fontWeight = FontWeight.Bold,
        fontSize = 20.sp,
        letterSpacing = 0.5.sp,
        shadow = Shadow(
            color = colors.lcd_fg.copy(alpha = glowAlpha),
            blurRadius = if (colors.squared) 6f else 10f,
        ),
    )
    Box(
        modifier = modifier
            .fillMaxWidth()
            .border(
                width = 1.dp,
                brush = Brush.verticalGradient(
                    listOf(
                        colors.bevel_light.copy(alpha = if (colors.isDark) 0.34f else 0.92f),
                        colors.bevel_dark.copy(alpha = if (colors.isDark) 0.92f else 0.78f),
                    )
                ),
                shape = shape,
            )
            .clip(shape)
            .drawBehind {
                drawRect(
                    brush = Brush.verticalGradient(
                        listOf(lerp(colors.lcd_bg, colors.accent, 0.08f), colors.lcd_bg)
                    )
                )
                drawRect(
                    brush = Brush.radialGradient(
                        colors = listOf(colors.lcd_fg.copy(alpha = 0.13f), Color.Transparent),
                        center = Offset(size.width * 0.92f, 0f),
                        radius = size.width * 0.85f,
                    )
                )
                val scanStep = 4.dp.toPx()
                var y = 0f
                while (y < size.height) {
                    drawLine(
                        color = colors.lcd_fg.copy(alpha = 0.035f),
                        start = Offset(0f, y),
                        end = Offset(size.width, y),
                        strokeWidth = 1f,
                    )
                    y += scanStep
                }
                val inset = 1.5.dp.toPx()
                val corner = 6.5.dp.toPx()
                drawRoundRect(
                    color = Color.White.copy(alpha = if (colors.isDark) 0.07f else 0.20f),
                    topLeft = Offset(inset, inset),
                    size = Size(size.width - inset * 2, size.height - inset * 2),
                    cornerRadius = CornerRadius(corner, corner),
                    style = Stroke(width = 1.dp.toPx()),
                )
            }
            .padding(horizontal = 12.dp, vertical = 10.dp)
            .clipToBounds(),
    ) {
        Column {
            BoxWithConstraints(Modifier.fillMaxWidth()) {
                val textWidth = (title.length * 12).dp
                val travel = maxWidth + textWidth
                Text(
                    text = title.ifBlank { "SoundGiraffe" },
                    color = colors.lcd_fg,
                    style = titleStyle,
                    maxLines = 1,
                    overflow = TextOverflow.Clip,
                    textAlign = if (marquee || title.length <= 24) TextAlign.Start else TextAlign.Center,
                    modifier = if (marquee) Modifier.offset(x = maxWidth - travel * progress)
                    else Modifier.fillMaxWidth(),
                )
            }
            if (subtitle.isNotBlank()) {
                Text(
                    text = subtitle,
                    color = colors.lcd_fg.copy(alpha = 0.78f),
                    fontFamily = FontFamily.Monospace,
                    fontSize = 12.sp,
                    letterSpacing = 0.3.sp,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
            }
            if (status.isNotBlank() || readout.isNotBlank()) {
                Row(
                    modifier = Modifier.fillMaxWidth().padding(top = 4.dp),
                    horizontalArrangement = Arrangement.SpaceBetween,
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    if (status.isNotBlank()) {
                        Text(
                            text = status,
                            color = colors.accent,
                            fontFamily = FontFamily.Monospace,
                            fontSize = 11.sp,
                            letterSpacing = 0.4.sp,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                            modifier = Modifier.weight(1f),
                        )
                    }
                    if (readout.isNotBlank()) {
                        Text(
                            text = readout.uppercase(),
                            color = colors.lcd_fg.copy(alpha = 0.68f),
                            fontFamily = FontFamily.Monospace,
                            fontSize = 9.sp,
                            letterSpacing = 0.8.sp,
                            maxLines = 1,
                            modifier = Modifier.padding(start = 8.dp),
                        )
                    }
                }
            }
        }
    }
}

/** Bevelled metal button in the Winamp chrome style. */
@Composable
fun WinampBevelButton(
    label: String,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    enabled: Boolean = true,
    active: Boolean = false,
    icon: ImageVector? = null,
) {
    val colors = LocalSkinColors.current
    val interactionSource = remember { MutableInteractionSource() }
    val pressed by interactionSource.collectIsPressedAsState()
    val hovered by interactionSource.collectIsHoveredAsState()
    val shape = RoundedCornerShape(if (colors.squared) 2.dp else 8.dp)
    val targetContainer = when {
        !enabled -> colors.chrome.copy(alpha = 0.55f)
        colors.squared -> when {
            pressed || active -> colors.panel
            hovered -> lerp(colors.raised, colors.bevel_light, 0.22f)
            else -> colors.raised
        }
        active -> when {
            pressed -> lerp(colors.accent, Color.Black, 0.12f)
            hovered -> lerp(colors.accent, Color.White, 0.10f)
            else -> colors.accent
        }
        pressed -> lerp(colors.raised, colors.accent, 0.18f)
        hovered -> lerp(colors.raised, colors.accent, 0.08f)
        else -> colors.raised
    }
    val container by animateColorAsState(targetContainer, label = "bevelContainer")
    val content = when {
        !enabled -> colors.text.copy(alpha = 0.38f)
        active && !colors.squared -> colors.onAccent
        else -> colors.text
    }
    val border = if (colors.squared) {
        val light = if (enabled) colors.bevel_light.copy(alpha = 0.92f) else colors.bevel_light.copy(alpha = 0.4f)
        val dark = if (enabled) colors.bevel_dark.copy(alpha = 0.92f) else colors.bevel_dark.copy(alpha = 0.4f)
        BorderStroke(1.dp, Brush.linearGradient(listOf(light, dark)))
    } else {
        BorderStroke(
            1.dp,
            when {
                !enabled -> colors.outline.copy(alpha = 0.5f)
                active -> colors.accent
                else -> colors.outline
            },
        )
    }
    val elevation by animateDpAsState(
        targetValue = when {
            !enabled -> 0.dp
            colors.squared -> if (active || pressed) 0.dp else 2.dp
            pressed -> 1.dp
            hovered -> 3.dp
            else -> 1.dp
        },
        label = "bevelElevation",
    )
    val scale by animateFloatAsState(
        targetValue = if (pressed && enabled) 0.96f else 1f,
        label = "bevelScale",
    )
    Surface(
        onClick = onClick,
        enabled = enabled,
        shape = shape,
        color = container,
        contentColor = content,
        border = border,
        shadowElevation = elevation,
        interactionSource = interactionSource,
        modifier = modifier.graphicsLayer {
            scaleX = scale
            scaleY = scale
        },
    ) {
        Row(
            modifier = Modifier.padding(
                horizontal = if (colors.squared) 10.dp else 12.dp,
                vertical = if (colors.squared) 8.dp else 9.dp,
            ),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            if (icon != null) {
                Icon(
                    imageVector = icon,
                    contentDescription = label.ifBlank { null },
                    tint = content,
                    modifier = Modifier.size(18.dp),
                )
            }
            if (label.isNotBlank()) {
                if (icon != null) {
                    Box(Modifier.size(6.dp))
                }
                Text(
                    text = label,
                    color = content,
                    fontSize = 12.sp,
                    fontWeight = FontWeight.SemiBold,
                    letterSpacing = 0.2.sp,
                    maxLines = 1,
                )
            }
        }
    }
}

/** Five-star track rating; tapping a star sets the rating to 1..5, tapping the active star clears it. */
@Composable
fun StarRating(
    rating: Int,
    onRatingChange: (Int) -> Unit,
    modifier: Modifier = Modifier,
    starSize: Dp = 18.dp,
) {
    val colors = LocalSkinColors.current
    val touchSize = (starSize + 14.dp).coerceAtLeast(32.dp)
    Row(modifier = modifier, verticalAlignment = Alignment.CenterVertically) {
        for (index in 1..5) {
            val filled = index <= rating
            val tint by animateColorAsState(
                targetValue = if (filled) colors.gold else colors.gold.copy(alpha = 0.45f),
                label = "starTint",
            )
            IconButton(
                onClick = { onRatingChange(if (rating == index) 0 else index) },
                modifier = Modifier.size(touchSize),
            ) {
                Icon(
                    imageVector = if (filled) Icons.Filled.Star else Icons.Outlined.StarBorder,
                    contentDescription = "Rate $index stars",
                    tint = tint,
                    modifier = Modifier.size(starSize),
                )
            }
        }
    }
}

private const val SPECTRUM_WAVEFORM_POINTS = 128

private fun resampleBand(source: FloatArray, index: Int, count: Int): Float {
    if (source.isEmpty() || count <= 0) return 0f
    val start = (index * source.size / count).coerceIn(0, source.size - 1)
    val end = (((index + 1) * source.size / count).coerceAtLeast(start + 1)).coerceAtMost(source.size)
    var sum = 0f
    for (i in start until end) sum += source[i]
    return sum / (end - start).coerceAtLeast(1)
}

/** Winamp-style animated spectrum; live audio bands while playing with capture active,
 *  otherwise the sinusoidal idle animation. */
@Composable
fun SpectrumBars(
    modifier: Modifier = Modifier,
    playing: Boolean = true,
    barCount: Int = 20,
    height: Dp = 64.dp,
) {
    val colors = LocalSkinColors.current
    val safeBarCount = barCount.coerceAtLeast(0)
    val transition = rememberInfiniteTransition(label = "spectrum")
    val phase by transition.animateFloat(
        initialValue = 0f,
        targetValue = (2 * Math.PI).toFloat(),
        animationSpec = infiniteRepeatable(
            animation = tween(
                durationMillis = 1300,
                easing = LinearEasing,
            ),
            repeatMode = RepeatMode.Restart,
        ),
        label = "spectrumPhase",
    )
    val drift by transition.animateFloat(
        initialValue = 0f,
        targetValue = (2 * Math.PI).toFloat(),
        animationSpec = infiniteRepeatable(
            animation = tween(
                durationMillis = 3100,
                easing = LinearEasing,
            ),
            repeatMode = RepeatMode.Restart,
        ),
        label = "spectrumDrift",
    )
    val energy by animateFloatAsState(
        targetValue = if (playing) 1f else 0f,
        animationSpec = tween(durationMillis = 420),
        label = "spectrumEnergy",
    )
    var liveActive by remember { mutableStateOf(false) }
    var liveLevels by remember(safeBarCount) { mutableStateOf(FloatArray(safeBarCount)) }
    var liveWaveform by remember { mutableStateOf(FloatArray(SPECTRUM_WAVEFORM_POINTS)) }

    LaunchedEffect(playing, safeBarCount) {
        if (!playing || safeBarCount <= 0) {
            liveActive = false
            return@LaunchedEffect
        }
        val smoothed = FloatArray(safeBarCount)
        val wave = FloatArray(SPECTRUM_WAVEFORM_POINTS)
        while (isActive) {
            if (AudioVisualizer.active) {
                val liveBands = AudioVisualizer.bands()
                for (i in 0 until safeBarCount) {
                    val target = resampleBand(liveBands, i, safeBarCount).coerceIn(0f, 1f)
                    val previous = smoothed[i]
                    val factor = if (target > previous) 0.70f else 0.35f
                    smoothed[i] = (previous + (target - previous) * factor).coerceIn(0f, 1f)
                }
                liveLevels = smoothed.copyOf()
                val rawWave = AudioVisualizer.waveform(SPECTRUM_WAVEFORM_POINTS)
                for (i in 0 until SPECTRUM_WAVEFORM_POINTS) {
                    val target = rawWave.getOrElse(i) { 0f }.coerceIn(-1f, 1f)
                    wave[i] = (wave[i] + (target - wave[i]) * 0.5f).coerceIn(-1f, 1f)
                }
                liveWaveform = wave.copyOf()
                liveActive = true
            } else {
                liveActive = false
            }
            delay(50L)
        }
    }

    val useLive = playing && liveActive && liveLevels.size == safeBarCount
    val levels = if (useLive) {
        liveLevels
    } else {
        FloatArray(safeBarCount) { i ->
            val resting = 0.06f + 0.03f * sin(i * 0.7f)
            val x = if (safeBarCount > 0) i.toFloat() / safeBarCount else 0f
            val envelope = 0.35f + 0.65f * sin(x * Math.PI.toFloat()).coerceAtLeast(0f)
            val wave = 0.5f + 0.5f * sin(phase + i * 0.65f) * (0.6f + 0.4f * cos(drift + i * 0.37f))
            val animated = 0.08f + envelope * wave * 0.88f
            (resting + energy * (animated - resting)).coerceIn(0.04f, 1f)
        }
    }
    val shape = RoundedCornerShape(if (colors.squared) 4.dp else 12.dp)
    val barColors = colors.spectrum.ifEmpty {
        if (colors.squared) listOf(colors.lcd_fg, colors.accent)
        else listOf(colors.gold, colors.lcd_fg, colors.accent)
    }
    Box(
        modifier = modifier
            .fillMaxWidth()
            .clip(shape)
            .background(colors.lcd_bg)
            .drawBehind {
                drawRect(
                    brush = Brush.radialGradient(
                        colors = listOf(colors.accent.copy(alpha = 0.14f), Color.Transparent),
                        center = Offset(size.width * 0.5f, size.height),
                        radius = size.width * 0.65f,
                    )
                )
            }
            .border(1.dp, colors.outline.copy(alpha = if (colors.isDark) 0.8f else 0.65f), shape)
            .padding(horizontal = 10.dp, vertical = 8.dp),
    ) {
        Canvas(Modifier.fillMaxWidth().height(height)) {
            if (safeBarCount <= 0) return@Canvas
            val slot = size.width / safeBarCount
            val gap = slot * 0.30f
            val barWidth = (slot - gap).coerceAtLeast(1f)
            val radius = barWidth / 2f
            for (i in 0 until safeBarCount) {
                val level = levels.getOrElse(i) { 0f }.coerceIn(0f, 1f)
                val barHeight = (level * size.height).coerceAtLeast(barWidth)
                val left = i * slot + gap / 2f
                val top = size.height - barHeight
                drawRoundRect(
                    brush = Brush.verticalGradient(
                        colors = barColors,
                        startY = top,
                        endY = top + barHeight,
                    ),
                    topLeft = Offset(left, top),
                    size = Size(barWidth, barHeight),
                    cornerRadius = CornerRadius(radius, radius),
                )
            }
            if (useLive && liveWaveform.size > 1) {
                val centerY = size.height * 0.5f
                val amplitude = size.height * 0.34f
                val stepX = size.width / (liveWaveform.size - 1)
                val strokeWidth = 1.25.dp.toPx()
                val waveColor = colors.lcd_fg.copy(alpha = 0.38f)
                var previous = Offset(0f, centerY - liveWaveform[0].coerceIn(-1f, 1f) * amplitude)
                for (i in 1 until liveWaveform.size) {
                    val point = Offset(
                        i * stepX,
                        centerY - liveWaveform[i].coerceIn(-1f, 1f) * amplitude,
                    )
                    drawLine(
                        color = waveColor,
                        start = previous,
                        end = point,
                        strokeWidth = strokeWidth,
                    )
                    previous = point
                }
            }
        }
    }
}
