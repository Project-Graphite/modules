package com.projectgraphite.understanding

import kotlinx.serialization.json.Json
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Test

class PiecesTest {
    private val words = WordPieces(file("words.txt").readLines().asSequence())
    private val scenes = ScenePieces(Json.decodeFromString(file("scenes-vocab.json").readText()), file("scenes-merges.txt").readLines().asSequence())

    @Test
    fun wordsSplitAsTheModelLearnedThem() {
        assertArrayEquals(longArrayOf(101, 2735, 2009, 2039, 1010, 3531, 999, 102), words.split("Turn it up, please!").ids)
        assertArrayEquals(longArrayOf(101, 7668, 4895, 26746, 3085, 1020, 1024, 2382, 102), words.split("café unmuteable 6:30").ids)
    }

    @Test
    fun everyPieceKnowsItsWord() {
        val split = words.split(" Turn it  up, please! ")
        assertEquals(listOf("Turn", "it", "up,", "please!"), split.words)
        assertArrayEquals(intArrayOf(-1, 0, 1, 2, 2, 3, 3, -1), split.owners)
    }

    @Test
    fun aLongSentenceIsCutShort() {
        assertEquals(128, words.split("word ".repeat(500)).ids.size)
        assertEquals(77, scenes.split("word ".repeat(500)).size)
    }

    @Test
    fun sceneSentencesSplitAsTheModelLearnedThem() {
        assertArrayEquals(longArrayOf(49406, 320, 2533, 5050, 320, 1951, 49407), scenes.split("a person holding a phone"))
        assertArrayEquals(
            longArrayOf(49406, 585, 568, 274, 334, 262, 6716, 267, 15304, 268, 788, 256, 49407),
            scenes.split("It's 3 o'clock, café-time!"),
        )
    }
}
