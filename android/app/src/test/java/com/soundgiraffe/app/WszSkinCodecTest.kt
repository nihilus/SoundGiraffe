package com.soundgiraffe.app

import com.soundgiraffe.app.data.parseWsz
import java.io.ByteArrayOutputStream
import java.util.zip.ZipEntry
import java.util.zip.ZipOutputStream
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class WszSkinCodecTest {
    @Test
    fun parsesSkinXmlMetadataAndColors() {
        val xml = """
            <?xml version="1.0" encoding="UTF-8"?>
            <!-- <color key="accent" value="#000000"/> -->
            <skin>
              <name>Neon Skin</name>
              <author>Alice</author>
              <color key="chrome" value="#101418"/>
              <color key="panel" value="#161B22"/>
              <color key="raised" value="#21262D"/>
              <color key="lcd_bg" value="#000000"/>
              <color key="lcd_fg" value="#00FF00"/>
              <color key="accent" value="#FF00AA"/>
              <color key="text" value="#F0F0F0"/>
              <color key="bevel_light" value="#30363D"/>
              <color key="bevel_dark" value="#010409"/>
            </skin>
        """.trimIndent()
        val palette = parseWsz(zipOf("sub/SKIN.XML" to xml.toByteArray()), "fallback.wsz")
        assertNotNull(palette)
        palette!!
        assertEquals("Neon Skin", palette.name)
        assertEquals("Alice", palette.author)
        assertTrue(palette.dark)
        assertEquals("#101418", palette.chrome)
        assertEquals("#161B22", palette.panel)
        assertEquals("#21262D", palette.raised)
        assertEquals("#000000", palette.lcd_bg)
        assertEquals("#00FF00", palette.lcd_fg)
        assertEquals("#FF00AA", palette.accent)
        assertEquals("#F0F0F0", palette.text)
        assertEquals("#30363D", palette.bevel_light)
        assertEquals("#010409", palette.bevel_dark)
    }

    @Test
    fun parsesPleditTextSection() {
        val pledit = """
            [Playlist]
            Font=Arial
            [Text]
            Normal=#00FF00
            Current=#FFFFFF
            Selected=#00FF00
            NormalBG=#000000
            SelectedBG=#0000FF
        """.trimIndent()
        val palette = parseWsz(zipOf("PLEDIT.TXT" to pledit.toByteArray()), "Classic.wsz")
        assertNotNull(palette)
        palette!!
        assertEquals("Classic", palette.name)
        assertEquals("#00FF00", palette.text)
        assertEquals("#00FF00", palette.lcd_fg)
        assertEquals("#FFFFFF", palette.accent)
        assertEquals("#000000", palette.lcd_bg)
        assertEquals("#0000FF", palette.raised)
        assertTrue(palette.dark)
        assertNotNull(palette.bevel_light)
        assertNotNull(palette.bevel_dark)
    }

    @Test
    fun fallsBackToArchiveNameAndDefaultsWithoutMetadata() {
        val palette = parseWsz(
            zipOf("MAIN.BMP" to byteArrayOf(1, 2, 3, 4)),
            "path/My Cool Skin.wsz",
        )
        assertNotNull(palette)
        palette!!
        assertEquals("My Cool Skin", palette.name)
        assertEquals("#6E727A", palette.chrome)
        assertEquals("#0A120A", palette.lcd_bg)
        assertFalse(palette.dark)
    }

    @Test
    fun rejectsNonZipAndOversizedArchives() {
        assertNull(parseWsz(byteArrayOf(1, 2, 3, 4), "bad.wsz"))

        val tooManyEntries = zipOf(
            *(0 until 65).map { "f$it.bin" to byteArrayOf(1) }.toTypedArray(),
        )
        assertNull(parseWsz(tooManyEntries, "many.wsz"))

        val tooLargeEntry = zipOf("SKIN.XML" to ByteArray(300 * 1024) { 'a'.code.toByte() })
        assertNull(parseWsz(tooLargeEntry, "large.wsz"))

        val tooMuchTotal = zipOf(
            *(0 until 9).map { "f$it.bin" to ByteArray(250 * 1024) { 1 } }.toTypedArray(),
        )
        assertNull(parseWsz(tooMuchTotal, "bomb.wsz"))
    }

    private fun zipOf(vararg entries: Pair<String, ByteArray>): ByteArray {
        val out = ByteArrayOutputStream()
        ZipOutputStream(out).use { zip ->
            for ((name, bytes) in entries) {
                zip.putNextEntry(ZipEntry(name))
                zip.write(bytes)
                zip.closeEntry()
            }
        }
        return out.toByteArray()
    }
}
