package com.projectgraphite.understanding

import java.io.ByteArrayInputStream
import java.io.ByteArrayOutputStream
import java.io.DataInputStream
import java.io.DataOutputStream
import org.junit.AfterClass
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class SentencesTest {
    @Test
    fun aSentenceNobodyWroteDownIsUnderstood() {
        assertEquals("louder", best("i can barely hear the music").command)
        assertEquals("quieter", best("that is far too loud for me").command)
        assertEquals("lights", best("it is so dark in here switch the lamp on").command)
    }

    @Test
    fun oppositesAreToldApartByTheirWord() {
        assertEquals("left", best("could you put this on the left side of my screen").command)
        assertEquals("right", best("could you put this on the right side of my screen").command)
    }

    @Test
    fun anExampleIsAlwaysItsCommand() = assertEquals(Guess("louder", 1f), best("Turn it up!"))

    @Test
    fun valuesComeOutAsTheyWereSaid() {
        assertEquals(mapOf("app" to "Paint"), best("Could you open Paint, please?").values)
        assertEquals(mapOf("text" to "water the plants", "time" to "twenty minutes"), best("remind me in twenty minutes to water the plants").values)
    }

    @Test
    fun everydayTalkStartsNothing() {
        val meaning = known.understand("my sister is coming over for dinner")
        assertTrue(meaning.toString(), meaning.nothing > 0.5f)
        assertEquals(Meaning(1f, emptyList()), known.understand("  "))
    }

    @Test
    fun whatWasLearnedCanBeKept() {
        val kept = ByteArrayOutputStream().also { known.save(DataOutputStream(it)) }.toByteArray()
        val loaded = sentences.load(DataInputStream(ByteArrayInputStream(kept)))
        for (sentence in listOf("turn it up", "could you open paint", "i can barely hear the music")) {
            assertEquals(known.understand(sentence), loaded.understand(sentence))
        }
    }

    private fun best(sentence: String) = known.understand(sentence).guesses.first()

    private companion object {
        val sentences = sentences()
        val known = sentences.learn(
            Commands(
                mapOf(
                    "louder" to listOf("turn it up", "louder", "i can hardly hear a thing", "raise the volume", "it's too quiet"),
                    "quieter" to listOf("turn it down", "quieter", "it's too loud", "lower the volume", "this is way too noisy"),
                    "lights" to listOf("lights on", "turn on the lamp", "i can't see anything in this room", "make it brighter in here"),
                    "left" to listOf("window left", "snap it to the left half", "move this left", "i want this on the left"),
                    "right" to listOf("window right", "snap it to the right half", "move this right", "i want this on the right"),
                    "open" to listOf("open {app}", "start {app}", "can you open {app} please", "i need {app}"),
                    "remind" to listOf("remind me to {text} in {time}", "in {time} remind me to {text}", "remind me in {time} to {text}"),
                ),
                mapOf("app" to listOf("spotify", "google chrome", "word")),
            ),
        )

        @JvmStatic
        @AfterClass
        fun close() = sentences.close()
    }
}
