package com.soundgiraffe.app.data

import android.content.Context
import android.net.Uri
import android.provider.OpenableColumns
import java.io.ByteArrayInputStream
import java.io.ByteArrayOutputStream
import java.io.InputStream
import java.util.Locale
import java.util.zip.ZipInputStream

private const val MAX_WSZ_BYTES = 8 * 1024 * 1024
private const val MAX_ZIP_ENTRIES = 64
private const val MAX_ZIP_ENTRY_BYTES = 256 * 1024
private const val MAX_ZIP_TOTAL_BYTES = 2 * 1024 * 1024

/** Parses Winamp `.wsz`/`.zip` classic skin metadata into a [SkinPalette]. */
object WszSkinCodec {
    fun parseWsz(bytes: ByteArray, fallbackName: String): SkinPalette? {
        if (bytes.size < 4 || bytes.size > MAX_WSZ_BYTES) return null
        val metadata = readMetadataEntries(bytes) ?: return null
        val palette = MutablePalette(SkinPalette().copy(name = cleanFallbackName(fallbackName)))
        var colorsChanged = false

        metadata["PLEDIT.TXT"]?.let { entry ->
            if (applyPledit(decodeText(entry), palette)) colorsChanged = true
        }
        metadata["SKIN.INI"]?.let { entry ->
            if (applyIni(decodeText(entry), palette)) colorsChanged = true
        }
        metadata["SKIN.XML"]?.let { entry ->
            if (applySkinXml(decodeText(entry), palette)) colorsChanged = true
        }
        val built = palette.toPalette()
        return if (colorsChanged) built.copy(dark = isDarkBrightness(built)) else built
    }

    fun loadWsz(context: Context, uri: Uri): SkinPalette? {
        val fallbackName = displayName(context, uri)
        val bytes = try {
            val stream = context.contentResolver.openInputStream(uri) ?: return null
            readBounded(stream, MAX_WSZ_BYTES) ?: return null
        } catch (_: Exception) {
            return null
        }
        return parseWsz(bytes, fallbackName)
    }
}

fun parseWsz(bytes: ByteArray, fallbackName: String): SkinPalette? =
    WszSkinCodec.parseWsz(bytes, fallbackName)

fun loadWsz(context: Context, uri: Uri): SkinPalette? =
    WszSkinCodec.loadWsz(context, uri)

private fun readMetadataEntries(bytes: ByteArray): Map<String, ByteArray>? {
    val metadata = LinkedHashMap<String, ByteArray>()
    var entryCount = 0
    var totalBytes = 0
    try {
        ZipInputStream(ByteArrayInputStream(bytes)).use { zip ->
            while (true) {
                val entry = zip.nextEntry ?: break
                entryCount++
                if (entryCount > MAX_ZIP_ENTRIES) return null
                val normalizedName = entry.name.replace('\\', '/')
                val basename = normalizedName.substringAfterLast('/').uppercase(Locale.ROOT)
                val isDirectory = entry.isDirectory || normalizedName.endsWith("/")
                val keep = !isDirectory && isMetadataFile(basename)
                val out = if (keep) ByteArrayOutputStream() else null
                val buffer = ByteArray(8192)
                var entryBytes = 0
                while (true) {
                    val read = zip.read(buffer)
                    if (read < 0) break
                    entryBytes += read
                    if (entryBytes > MAX_ZIP_ENTRY_BYTES) return null
                    totalBytes += read
                    if (totalBytes > MAX_ZIP_TOTAL_BYTES) return null
                    out?.write(buffer, 0, read)
                }
                if (out != null) metadata[basename] = out.toByteArray()
                zip.closeEntry()
            }
        }
    } catch (_: Exception) {
        return null
    }
    if (entryCount == 0) return null
    return metadata
}

private fun isMetadataFile(basename: String): Boolean =
    basename == "SKIN.XML" ||
        basename == "SKIN.INI" ||
        basename == "PLEDIT.TXT" ||
        basename.endsWith(".SGSKIN") ||
        basename.endsWith(".JSON")

private fun cleanFallbackName(fallbackName: String): String {
    val basename = fallbackName.trim()
        .replace('\\', '/')
        .substringAfterLast('/')
    val dot = basename.lastIndexOf('.')
    val stem = if (dot > 0) basename.substring(0, dot) else basename
    return stem.trim().ifEmpty { SkinPalette().name }
}

private fun decodeText(bytes: ByteArray): String {
    if (bytes.size >= 3 &&
        (bytes[0].toInt() and 0xff) == 0xEF &&
        (bytes[1].toInt() and 0xff) == 0xBB &&
        (bytes[2].toInt() and 0xff) == 0xBF
    ) {
        return String(bytes, 3, bytes.size - 3, Charsets.UTF_8)
    }
    if (bytes.size >= 2) {
        val b0 = bytes[0].toInt() and 0xff
        val b1 = bytes[1].toInt() and 0xff
        if (b0 == 0xFF && b1 == 0xFE) return String(bytes, 2, bytes.size - 2, Charsets.UTF_16LE)
        if (b0 == 0xFE && b1 == 0xFF) return String(bytes, 2, bytes.size - 2, Charsets.UTF_16BE)
    }
    return String(bytes, Charsets.UTF_8)
}

private fun applyPledit(text: String, palette: MutablePalette): Boolean {
    val colors = LinkedHashMap<String, String>()
    var inTextSection = false
    for (rawLine in text.lineSequence()) {
        val line = rawLine.removePrefix("\uFEFF").trim()
        if (line.isEmpty() || line.startsWith(";")) continue
        if (line.startsWith("[") && line.endsWith("]")) {
            inTextSection = line.substring(1, line.length - 1).trim().equals("Text", ignoreCase = true)
            continue
        }
        if (!inTextSection) continue
        val split = line.indexOf('=')
        if (split <= 0) continue
        val key = normalizedKey(line.substring(0, split))
        val value = line.substring(split + 1).substringBefore(';').trim()
        if (key.isNotEmpty() && value.isNotEmpty()) colors[key] = value
    }
    var changed = false
    val normal = normalizeColor(colors["normal"])
    val current = normalizeColor(colors["current"])
    val selected = normalizeColor(colors["selected"])
    val normalBg = normalizeColor(colors["normalbg"])
    val selectedBg = normalizeColor(colors["selectedbg"])
    if (normal != null) {
        palette.text = normal
        palette.lcd_fg = normal
        changed = true
    }
    if (current != null) {
        palette.accent = current
        changed = true
    } else if (selected != null) {
        palette.accent = selected
        changed = true
    }
    if (normalBg != null) {
        palette.lcd_bg = normalBg
        palette.chrome = normalBg
        palette.panel = normalBg
        changed = true
    }
    if (selectedBg != null) {
        palette.raised = selectedBg
        changed = true
    }
    if (changed) {
        if (normalBg != null) {
            palette.bevel_light = mixHex(palette.panel, "#FFFFFF", 0.35)
            palette.bevel_dark = mixHex(palette.panel, "#000000", 0.35)
        }
        if (normalBg != null && selectedBg == null) {
            palette.raised = mixHex(palette.panel, "#FFFFFF", 0.14)
        }
        if (normalBg == null && selectedBg != null) {
            palette.panel = mixHex(selectedBg, "#000000", 0.45)
            palette.chrome = mixHex(selectedBg, "#000000", 0.55)
        }
    }
    return changed
}

private fun applyIni(text: String, palette: MutablePalette): Boolean {
    var changed = false
    for (rawLine in text.lineSequence()) {
        val line = rawLine.removePrefix("\uFEFF").trim()
        if (line.isEmpty() ||
            line.startsWith(";") ||
            line.startsWith("#") ||
            line.startsWith("[") ||
            line.startsWith("<")
        ) {
            continue
        }
        val split = line.indexOf('=')
        if (split <= 0) continue
        val key = line.substring(0, split).trim()
        val value = line.substring(split + 1).trim().trim('"', '\'')
        when (normalizedKey(key)) {
            "name" -> if (value.isNotEmpty()) palette.name = unescapeXml(value)
            "author" -> if (value.isNotEmpty()) palette.author = unescapeXml(value)
            "dark" -> parseDarkFlag(value)?.let { palette.dark = it }
            else -> if (applyXmlColor(palette, key, value)) changed = true
        }
    }
    return changed
}

private fun applySkinXml(text: String, palette: MutablePalette): Boolean {
    val withoutComments = Regex("<!--.*?-->", RegexOption.DOT_MATCHES_ALL).replace(text, "")
    val lower = withoutComments.lowercase(Locale.ROOT)
    val tagRegex = Regex("""<\s*([A-Za-z_][\w:.-]*)([^>]*)>""", RegexOption.DOT_MATCHES_ALL)
    var changed = false
    for (match in tagRegex.findAll(withoutComments)) {
        val rawTagName = match.groupValues[1]
        val tagName = rawTagName.substringAfterLast(':').lowercase(Locale.ROOT)
        val attrs = parseAttributes(match.groupValues[2])
        val selfClosing = match.groupValues[2].trimEnd().endsWith("/")
        val body = if (selfClosing) {
            ""
        } else {
            val closeToken = "</${rawTagName.lowercase(Locale.ROOT)}"
            val closeStart = lower.indexOf(closeToken, match.range.last + 1)
            if (closeStart >= 0) withoutComments.substring(match.range.last + 1, closeStart) else ""
        }
        when (tagName) {
            "skininfo", "skin" -> {
                attrs["name"]?.trim()?.takeIf { it.isNotEmpty() }?.let {
                    palette.name = unescapeXml(it)
                }
                attrs["author"]?.trim()?.takeIf { it.isNotEmpty() }?.let {
                    palette.author = unescapeXml(it)
                }
                attrs["dark"]?.let { parseDarkFlag(it)?.let { dark -> palette.dark = dark } }
            }
            "name" -> {
                val value = (attrs["value"] ?: body.trim()).trim().trim('"', '\'')
                if (value.isNotEmpty()) palette.name = unescapeXml(value)
            }
            "author" -> {
                val value = (attrs["value"] ?: body.trim()).trim().trim('"', '\'')
                if (value.isNotEmpty()) palette.author = unescapeXml(value)
            }
            "dark" -> {
                val value = attrs["value"] ?: attrs["enabled"] ?: body.trim()
                parseDarkFlag(value)?.let { palette.dark = it }
            }
            "color", "colour" -> {
                val key = firstAttribute(attrs, "key", "name", "id")
                val value = firstAttribute(attrs, "value", "color", "rgb")
                    ?: extractHex(body)
                    ?: extractHex(match.value)
                if (key != null && value != null) {
                    if (applyXmlColor(palette, key, value)) changed = true
                }
            }
            else -> {
                val field = fieldForKey(tagName)
                if (field != null) {
                    val value = firstAttribute(attrs, "value", "color", "rgb")
                        ?: extractHex(body)
                        ?: extractHex(match.value)
                    if (value != null) {
                        val hex = normalizeColor(value)
                        if (hex != null) {
                            setField(palette, field, hex)
                            changed = true
                        }
                    }
                }
            }
        }
    }
    return changed
}

private fun applyXmlColor(palette: MutablePalette, key: String, rawValue: String): Boolean {
    val hex = normalizeColor(rawValue) ?: return false
    val normalized = normalizedKey(key)
    return when (normalized) {
        "normal" -> {
            palette.text = hex
            palette.lcd_fg = hex
            true
        }
        "current" -> {
            palette.accent = hex
            true
        }
        "selected" -> {
            palette.accent = hex
            true
        }
        "normalbg" -> {
            palette.lcd_bg = hex
            true
        }
        "selectedbg" -> {
            palette.raised = hex
            true
        }
        else -> {
            val field = fieldForKey(normalized) ?: return false
            setField(palette, field, hex)
            true
        }
    }
}

private fun normalizedKey(key: String): String =
    key.trim().lowercase(Locale.ROOT).filter { it.isLetterOrDigit() }

private fun fieldForKey(normalized: String): PaletteField? = when (normalized) {
    "chrome" -> PaletteField.CHROME
    "panel" -> PaletteField.PANEL
    "raised" -> PaletteField.RAISED
    "lcdbg", "lcdbackground", "lcd", "display", "displaybg" -> PaletteField.LCD_BG
    "lcdfg", "lcdforeground", "foreground" -> PaletteField.LCD_FG
    "accent", "highlight" -> PaletteField.ACCENT
    "text" -> PaletteField.TEXT
    "bevellight", "bevelhighlight", "buttonlight" -> PaletteField.BEVEL_LIGHT
    "beveldark", "bevelshadow", "buttonshadow" -> PaletteField.BEVEL_DARK
    else -> null
}

private enum class PaletteField {
    CHROME, PANEL, RAISED, LCD_BG, LCD_FG, ACCENT, TEXT, BEVEL_LIGHT, BEVEL_DARK
}

private fun setField(palette: MutablePalette, field: PaletteField, hex: String) {
    when (field) {
        PaletteField.CHROME -> palette.chrome = hex
        PaletteField.PANEL -> palette.panel = hex
        PaletteField.RAISED -> palette.raised = hex
        PaletteField.LCD_BG -> palette.lcd_bg = hex
        PaletteField.LCD_FG -> palette.lcd_fg = hex
        PaletteField.ACCENT -> palette.accent = hex
        PaletteField.TEXT -> palette.text = hex
        PaletteField.BEVEL_LIGHT -> palette.bevel_light = hex
        PaletteField.BEVEL_DARK -> palette.bevel_dark = hex
    }
}

private class MutablePalette(initial: SkinPalette) {
    var name: String = initial.name
    var author: String = initial.author
    var dark: Boolean = initial.dark
    var chrome: String = initial.chrome
    var panel: String = initial.panel
    var raised: String = initial.raised
    var lcd_bg: String = initial.lcd_bg
    var lcd_fg: String = initial.lcd_fg
    var accent: String = initial.accent
    var text: String = initial.text
    var bevel_light: String = initial.bevel_light
    var bevel_dark: String = initial.bevel_dark

    fun toPalette(): SkinPalette = SkinPalette(
        name = name,
        author = author,
        dark = dark,
        chrome = chrome,
        panel = panel,
        raised = raised,
        lcd_bg = lcd_bg,
        lcd_fg = lcd_fg,
        accent = accent,
        text = text,
        bevel_light = bevel_light,
        bevel_dark = bevel_dark,
    )
}

private fun parseAttributes(text: String): Map<String, String> {
    val attrs = LinkedHashMap<String, String>()
    val regex = Regex("""([A-Za-z_:][\w:.-]*)\s*=\s*(?:"([^"]*)"|'([^']*)')""")
    for (match in regex.findAll(text)) {
        val name = match.groupValues[1].lowercase(Locale.ROOT)
        val value = match.groups[2]?.value ?: match.groups[3]?.value ?: ""
        attrs.putIfAbsent(name, unescapeXml(value))
    }
    return attrs
}

private fun firstAttribute(attrs: Map<String, String>, vararg names: String): String? {
    for (name in names) {
        val value = attrs[name]
        if (!value.isNullOrBlank()) return value
    }
    return null
}

private fun normalizeColor(raw: String?): String? {
    if (raw == null) return null
    val trimmed = raw.trim().trim('"', '\'')
    if (trimmed.isEmpty()) return null
    val prefixed = Regex("""#[0-9a-fA-F]{6}(?![0-9a-fA-F])""").find(trimmed)
    if (prefixed != null) return prefixed.value
    val bare = Regex("""^#?([0-9a-fA-F]{6})$""").matchEntire(trimmed)
    if (bare != null) return "#${bare.groupValues[1]}"
    val short = Regex("""#([0-9a-fA-F]{3})(?![0-9a-fA-F])""").find(trimmed)
    if (short != null) {
        val s = short.groupValues[1]
        return "#${s[0]}${s[0]}${s[1]}${s[1]}${s[2]}${s[2]}"
    }
    return null
}

private fun extractHex(text: String): String? {
    val match = Regex("""#[0-9a-fA-F]{6}(?![0-9a-fA-F])""").find(text) ?: return null
    return match.value
}

private fun parseDarkFlag(raw: String): Boolean? = when (
    unescapeXml(raw).trim().trim('"', '\'').lowercase(Locale.ROOT)
) {
    "true", "1", "yes", "on", "dark" -> true
    "false", "0", "no", "off", "light" -> false
    else -> null
}

private fun unescapeXml(text: String): String = text
    .replace("&lt;", "<")
    .replace("&gt;", ">")
    .replace("&quot;", "\"")
    .replace("&apos;", "'")
    .replace("&#39;", "'")
    .replace("&amp;", "&")

private data class Rgb(val r: Int, val g: Int, val b: Int) {
    val brightness: Double
        get() = (0.299 * r + 0.587 * g + 0.114 * b) / 255.0
}

private fun parseRgb(hex: String): Rgb? {
    val normalized = normalizeColor(hex) ?: return null
    val digits = normalized.removePrefix("#")
    return try {
        Rgb(
            r = digits.substring(0, 2).toInt(16),
            g = digits.substring(2, 4).toInt(16),
            b = digits.substring(4, 6).toInt(16),
        )
    } catch (_: Exception) {
        null
    }
}

private fun mixHex(base: String, other: String, amount: Double): String {
    val a = parseRgb(base) ?: return base
    val b = parseRgb(other) ?: return base
    val t = amount.coerceIn(0.0, 1.0)
    val r = (a.r + (b.r - a.r) * t).toInt().coerceIn(0, 255)
    val g = (a.g + (b.g - a.g) * t).toInt().coerceIn(0, 255)
    val bl = (a.b + (b.b - a.b) * t).toInt().coerceIn(0, 255)
    return String.format(Locale.ROOT, "#%02X%02X%02X", r, g, bl)
}

private fun isDarkBrightness(palette: SkinPalette): Boolean {
    val samples = listOfNotNull(parseRgb(palette.chrome), parseRgb(palette.panel))
    if (samples.isEmpty()) return palette.dark
    return samples.sumOf { it.brightness } / samples.size < 0.5
}

private fun displayName(context: Context, uri: Uri): String {
    try {
        context.contentResolver.query(
            uri,
            arrayOf(OpenableColumns.DISPLAY_NAME),
            null,
            null,
            null,
        )?.use { cursor ->
            if (cursor.moveToFirst()) {
                val column = cursor.getColumnIndex(OpenableColumns.DISPLAY_NAME)
                if (column >= 0) {
                    val value = cursor.getString(column)
                    if (!value.isNullOrBlank()) return value
                }
            }
        }
    } catch (_: Exception) {
    }
    return uri.lastPathSegment
        ?.substringAfterLast('/')
        ?.substringAfterLast(':')
        .orEmpty()
        .ifBlank { "Winamp Skin" }
}

private fun readBounded(stream: InputStream, maxBytes: Int): ByteArray? = try {
    stream.use { input ->
        val out = ByteArrayOutputStream()
        val buffer = ByteArray(8192)
        var total = 0
        while (true) {
            val read = input.read(buffer)
            if (read < 0) break
            total += read
            if (total > maxBytes) return@use null
            out.write(buffer, 0, read)
        }
        out.toByteArray()
    }
} catch (_: Exception) {
    null
}
