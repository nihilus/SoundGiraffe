package com.soundgiraffe.app

import com.soundgiraffe.app.data.LrcParser
import com.soundgiraffe.app.data.LyricLine
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class LrcParserTest {
    @Test
    fun parsesMinutesSecondsFormats() {
        val lrc = """
            [00:01]whole
            [00:02.5]tenths
            [00:03.25]hundredths
            [00:04.123]millis
            [01:02:03.456]hours
        """.trimIndent()
        assertEquals(
            listOf(
                LyricLine(1_000L, "whole"),
                LyricLine(2_500L, "tenths"),
                LyricLine(3_250L, "hundredths"),
                LyricLine(4_123L, "millis"),
                LyricLine(3_723_456L, "hours"),
            ),
            LrcParser.parse(lrc),
        )
    }

    @Test
    fun multipleTimestampsOnOneLine() {
        val lrc = "[00:05.00][00:20.00]Chorus"
        assertEquals(
            listOf(
                LyricLine(5_000L, "Chorus"),
                LyricLine(20_000L, "Chorus"),
            ),
            LrcParser.parse(lrc),
        )
    }

    @Test
    fun ignoresMetadataTagsAndBom() {
        val lrc = "\uFEFF[ar:Artist]\n[ti:Title]\n[offset:+500]\n[00:10.00]Hello\n"
        assertEquals(listOf(LyricLine(10_000L, "Hello")), LrcParser.parse(lrc))
    }

    @Test
    fun malformedTimestampsIgnoredAndBlankLinesStripped() {
        val lrc = """
            [bad]text
            [00:aa]also bad
            [00:12.1234]too many digits
            [00:13.]empty frac
            [00:14.00]
            [00:15.00]   Good   
            []  
        """.trimIndent()
        assertEquals(listOf(LyricLine(15_000L, "Good")), LrcParser.parse(lrc))
    }

    @Test
    fun stableSortPreservesOriginalOrderForEqualTimes() {
        val lrc = "[00:02.00]second\n[00:01.00]first\n[00:01.00]first again"
        assertEquals(
            listOf(
                LyricLine(1_000L, "first"),
                LyricLine(1_000L, "first again"),
                LyricLine(2_000L, "second"),
            ),
            LrcParser.parse(lrc),
        )
    }

    @Test
    fun emptyInputParsesToEmptyList() {
        assertEquals(emptyList<LyricLine>(), LrcParser.parse(""))
        assertEquals(emptyList<LyricLine>(), LrcParser.parse("\n  \n"))
    }

    @Test
    fun activeLineIndexBeforeFirstAndEmpty() {
        val lines = listOf(LyricLine(1_000L, "a"), LyricLine(2_000L, "b"))
        assertNull(LrcParser.activeLineIndex(emptyList(), 0L))
        assertNull(LrcParser.activeLineIndex(lines, 999L))
    }

    @Test
    fun activeLineIndexAtFirstBetweenAndAfter() {
        val lines = listOf(
            LyricLine(1_000L, "a"),
            LyricLine(2_000L, "b"),
            LyricLine(3_000L, "c"),
        )
        assertEquals(0, LrcParser.activeLineIndex(lines, 1_000L))
        assertEquals(0, LrcParser.activeLineIndex(lines, 1_999L))
        assertEquals(1, LrcParser.activeLineIndex(lines, 2_000L))
        assertEquals(2, LrcParser.activeLineIndex(lines, 9_999L))
    }

    @Test
    fun activeLineIndexEqualTimesPicksLast() {
        val lines = listOf(
            LyricLine(1_000L, "a"),
            LyricLine(1_000L, "b"),
            LyricLine(2_000L, "c"),
        )
        assertEquals(1, LrcParser.activeLineIndex(lines, 1_000L))
    }

    @Test
    fun activeLineMatchesIndex() {
        val lines = listOf(LyricLine(1_000L, "a"), LyricLine(2_000L, "b"))
        assertEquals(1, LrcParser.activeLine(lines, 2_500L))
        assertNull(LrcParser.activeLine(lines, 500L))
    }

    @Test
    fun plainTextStripsTimestampsAndMetadata() {
        val lrc = "\uFEFF[ar:Artist]\n[ti:Title]\n[00:01.00][00:02.00]Hello\n\n[00:03.50]World\n[offset:0]"
        assertEquals("Hello\nWorld", LrcParser.plainText(lrc))
    }

    @Test
    fun plainTextPreservesNonTagTextAndBracketsMidLine() {
        val lrc = "Intro\n  [00:01.00]  [Chorus] Line  \nno tags [here]"
        assertEquals("Intro\nLine\nno tags [here]", LrcParser.plainText(lrc))
    }

    @Test
    fun plainTextEmptyInput() {
        assertEquals("", LrcParser.plainText(""))
        assertEquals("", LrcParser.plainText("[00:01.00]\n[ar:Artist]"))
    }
}
