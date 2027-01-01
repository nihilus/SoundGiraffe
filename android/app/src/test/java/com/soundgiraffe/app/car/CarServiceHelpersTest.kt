package com.soundgiraffe.app.car

import com.soundgiraffe.app.data.SyncConfig
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class CarServiceHelpersTest {
    @Test
    fun lyricDisplayLinesStripsTimestampsAndBoundsRows() {
        val lrc = """
            [00:01.00]First line
            [00:02.00]
            [00:03.00]Second line
        """.trimIndent()
        assertEquals(listOf("First line", "Second line"), lyricDisplayLines(lrc, maxRows = 10))
        assertEquals(listOf("First line"), lyricDisplayLines(lrc, maxRows = 1))
        assertTrue(lyricDisplayLines(null, maxRows = 10).isEmpty())
    }

    @Test
    fun lyricDisplayLinesWrapsLongLines() {
        val lyrics = "word ".repeat(40).trim()
        val lines = lyricDisplayLines(lyrics, maxRows = 10, maxLineChars = 20)
        assertTrue(lines.size > 1)
        assertTrue(lines.all { it.length <= 20 })
        assertEquals("word ".repeat(40).trim().replace(Regex("\\s+"), " "), lines.joinToString(" "))
    }

    @Test
    fun syncConfigValidationGuardsHostPortAndToken() {
        assertNotNull(syncConfigProblem(SyncConfig(host = "", port = 4783, token = "t")))
        assertNotNull(syncConfigProblem(SyncConfig(host = "desktop", port = 0, token = "t")))
        assertNotNull(syncConfigProblem(SyncConfig(host = "desktop", port = 4783, token = "")))
        assertNull(syncConfigProblem(SyncConfig(host = "desktop", port = 4783, token = "t")))
    }

    @Test
    fun syncStatusSummaryShowsConfiguredStateWithoutTokenValue() {
        val missing = syncStatusSummary(SyncConfig(host = "", port = 4783, token = ""))
        assertTrue(missing.contains("not set"))
        assertTrue(missing.contains("token missing"))

        val configured = syncStatusSummary(SyncConfig(host = "desktop.local", port = 5000, token = "secret"))
        assertTrue(configured.contains("desktop.local"))
        assertTrue(configured.contains("5000"))
        assertTrue(configured.contains("token configured"))
        assertTrue(!configured.contains("secret"))
    }
}
