package com.soundgiraffe.app

import com.soundgiraffe.app.data.QueryParser
import com.soundgiraffe.app.data.QueryTerm
import com.soundgiraffe.app.data.Track
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class QueryParserTest {
    private val track = Track(
        id = "t1",
        title = "Karma Police",
        artist = "Radiohead",
        album = "OK Computer",
        genre = "Alternative",
        year = 1997,
        durationMs = 264_000L,
        rating = 5,
        playCount = 12,
        uri = "file:///music/karma.mp3",
        path = "/music/karma.mp3",
    )

    @Test
    fun emptyInputProducesNoTerms() {
        assertTrue(QueryParser.parse("").isEmpty())
        assertTrue(QueryParser.parse("   ").isEmpty())
    }

    @Test
    fun parsesFieldTermsAndIgnoresAnd() {
        assertEquals(
            listOf(
                QueryTerm("artist", ":", "Radiohead"),
                QueryTerm("title", ":", "Karma"),
            ),
            QueryParser.parse("artist:Radiohead AND title:Karma"),
        )
        assertEquals(
            listOf(QueryTerm("artist", ":", "radiohead")),
            QueryParser.parse("ARTIST:radiohead"),
        )
    }

    @Test
    fun parsesComparisonOperators() {
        assertEquals(
            listOf(
                QueryTerm("year", ">=", "1997"),
                QueryTerm("rating", "<=", "5"),
                QueryTerm("plays", ">", "10"),
                QueryTerm("duration_ms", "=", "264000"),
            ),
            QueryParser.parse("year>=1997 rating<=5 plays>10 duration_ms=264000"),
        )
        assertEquals(
            listOf(QueryTerm("artist", "=", "Radiohead")),
            QueryParser.parse("artist:=Radiohead"),
        )
    }

    @Test
    fun parsesQuotedValuesAndBarePhrases() {
        assertEquals(
            listOf(QueryTerm("artist", ":", "Radio Head")),
            QueryParser.parse("artist:\"Radio Head\""),
        )
        assertEquals(
            listOf(QueryTerm("title", "=", "Dark Side")),
            QueryParser.parse("title=\"Dark Side\""),
        )
        assertEquals(
            listOf(QueryTerm(null, ":", "hello world")),
            QueryParser.parse("\"hello world\""),
        )
        assertEquals(
            listOf(QueryTerm("title", ":", "a b")),
            QueryParser.parse("title:'a b'"),
        )
    }

    @Test
    fun quotedOperatorCharactersStayInValue() {
        assertEquals(
            listOf(QueryTerm(null, ":", "a>=b")),
            QueryParser.parse("\"a>=b\""),
        )
    }

    @Test
    fun emptyTermsMatchEverything() {
        assertTrue(QueryParser.matches(track, emptyList()))
    }

    @Test
    fun bareTermsSearchAllTextFieldsCaseInsensitively() {
        assertTrue(QueryParser.matches(track, QueryParser.parse("karma")))
        assertTrue(QueryParser.matches(track, QueryParser.parse("RADIOHEAD")))
        assertTrue(QueryParser.matches(track, QueryParser.parse("alternative")))
        assertFalse(QueryParser.matches(track, QueryParser.parse("jazz")))
    }

    @Test
    fun stringFieldsSupportContainsAndExactMatch() {
        assertTrue(QueryParser.matches(track, QueryParser.parse("artist:head")))
        assertTrue(QueryParser.matches(track, QueryParser.parse("artist=radiohead")))
        assertFalse(QueryParser.matches(track, QueryParser.parse("artist=radio")))
        assertTrue(QueryParser.matches(track, QueryParser.parse("path:/music/")))
        assertTrue(QueryParser.matches(track, QueryParser.parse("uri:karma.mp3")))
        assertTrue(QueryParser.matches(track, QueryParser.parse("id:t1")))
    }

    @Test
    fun numericFieldsCompareNumerically() {
        assertTrue(QueryParser.matches(track, QueryParser.parse("year>=1997")))
        assertFalse(QueryParser.matches(track, QueryParser.parse("year>1997")))
        assertTrue(QueryParser.matches(track, QueryParser.parse("rating<=5")))
        assertTrue(QueryParser.matches(track, QueryParser.parse("plays>=12")))
        assertTrue(QueryParser.matches(track, QueryParser.parse("play_count:12")))
        assertTrue(QueryParser.matches(track, QueryParser.parse("duration>=264000")))
        assertFalse(QueryParser.matches(track, QueryParser.parse("year>notanumber")))
    }

    @Test
    fun termsAreCombinedWithAndSemantics() {
        assertTrue(QueryParser.matches(track, QueryParser.parse("artist:Radiohead rating>=4")))
        assertFalse(QueryParser.matches(track, QueryParser.parse("artist:Radiohead year:1998")))
    }

    @Test
    fun unknownFieldsAndUnsupportedOperatorsDoNotMatch() {
        assertFalse(QueryParser.matches(track, QueryParser.parse("comment:hello")))
        assertFalse(QueryParser.matches(track, listOf(QueryTerm(null, ">", "karma"))))
    }
}
