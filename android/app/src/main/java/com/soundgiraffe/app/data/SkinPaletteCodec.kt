package com.soundgiraffe.app.data

import org.json.JSONObject

/** Reads and writes the desktop `.sgskin` JSON palette format. */
object SkinPaletteCodec {
    fun parse(json: String): SkinPalette? {
        val obj = try {
            JSONObject(json)
        } catch (_: Exception) {
            return null
        }
        val name = (obj.opt("name") as? String)?.trim().orEmpty()
        if (name.isEmpty()) return null
        val author = (obj.opt("author") as? String) ?: ""
        val dark = obj.optBoolean("dark", false)
        val chrome = parseColor(obj, "chrome") ?: return null
        val panel = parseColor(obj, "panel") ?: return null
        val raised = parseColor(obj, "raised") ?: return null
        val lcdBg = parseColor(obj, "lcd_bg") ?: return null
        val lcdFg = parseColor(obj, "lcd_fg") ?: return null
        val accent = parseColor(obj, "accent") ?: return null
        val text = parseColor(obj, "text") ?: return null
        val bevelLight = parseColor(obj, "bevel_light") ?: return null
        val bevelDark = parseColor(obj, "bevel_dark") ?: return null
        return SkinPalette(
            name = name,
            author = author,
            dark = dark,
            chrome = chrome,
            panel = panel,
            raised = raised,
            lcd_bg = lcdBg,
            lcd_fg = lcdFg,
            accent = accent,
            text = text,
            bevel_light = bevelLight,
            bevel_dark = bevelDark,
        )
    }

    fun toJson(p: SkinPalette): String = JSONObject()
        .put("name", p.name)
        .put("author", p.author)
        .put("dark", p.dark)
        .put("chrome", p.chrome)
        .put("panel", p.panel)
        .put("raised", p.raised)
        .put("lcd_bg", p.lcd_bg)
        .put("lcd_fg", p.lcd_fg)
        .put("accent", p.accent)
        .put("text", p.text)
        .put("bevel_light", p.bevel_light)
        .put("bevel_dark", p.bevel_dark)
        .toString()

    private fun parseColor(obj: JSONObject, key: String): String? {
        val raw = (obj.opt(key) as? String)?.trim() ?: return null
        val hex = raw.trimStart('#')
        if (hex.length != 6) return null
        if (hex.any { !it.isHexDigit() }) return null
        return "#$hex"
    }

    private fun Char.isHexDigit(): Boolean =
        this in '0'..'9' || this in 'a'..'f' || this in 'A'..'F'
}
