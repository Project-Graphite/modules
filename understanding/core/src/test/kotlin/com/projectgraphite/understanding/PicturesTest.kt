package com.projectgraphite.understanding

import java.util.Random
import kotlinx.serialization.json.Json
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class PicturesTest {
    @Test
    fun aPictureShrinksToTheAverageOfItsPixels() {
        val halves = Picture(4, 2, IntArray(8) { if (it % 4 < 2) 0xFF0000 else 0x0000FF })
        val planes = halves.square(2, FloatArray(3), FloatArray(3) { 1f })
        assertEquals(listOf(1f, 0f, 1f, 0f, 0f, 0f, 0f, 0f, 0f, 1f, 0f, 1f), List(12) { planes[it] })
    }

    @Test
    fun anEmptyWallHasNoThings() = Things(model("things.onnx"), 4).use { things ->
        assertEquals(emptyList<Thing>(), things.find(plain(0x808080)))
    }

    @Test
    fun questionsAreAnsweredFromWords() = scenes().use { scenes ->
        val known = scenes.learn(mapOf("colour" to mapOf("red" to listOf("a red wall"), "blue" to listOf("a blue wall"))), emptyList())
        assertEquals("red", known.answer(scenes.view(plain(0xC02020))).getValue("colour").answer)
        assertEquals("blue", known.answer(scenes.view(plain(0x2020C0))).getValue("colour").answer)
    }

    @Test
    fun picturesTeachWhatWordsDoNotSay() = scenes().use { scenes ->
        val questions = mapOf("state" to mapOf("on" to emptyList(), "off" to emptyList<String>()))
        assertEquals(emptyMap<String, Answer>(), scenes.learn(questions, emptyList()).answer(scenes.view(plain(0))))
        val shown = List(3) { Shown("state", "on", scenes.view(noise(0xE0E0A0, it))) } + List(3) { Shown("state", "off", scenes.view(noise(0x202030, it))) }
        val answer = scenes.learn(questions, shown).answer(scenes.view(noise(0xE0E0A0, 9))).getValue("state")
        assertEquals("on", answer.answer)
        assertTrue(answer.toString(), answer.sure > 0.8f)
    }

    private fun plain(colour: Int) = Picture(320, 240, IntArray(320 * 240) { colour })

    private fun noise(colour: Int, seed: Int) = Random(seed.toLong()).let { random ->
        Picture(320, 240, IntArray(320 * 240) { colour + random.nextInt(24) * 0x010101 })
    }

    private fun scenes() = Scenes(
        model("scenes.onnx"),
        Json.decodeFromString(file("scenes-vocab.json").readText()),
        file("scenes-merges.txt").readLines().asSequence(),
        4,
    )
}
