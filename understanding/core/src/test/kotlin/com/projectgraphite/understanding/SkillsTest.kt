package com.projectgraphite.understanding

import org.junit.AfterClass
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class SkillsTest {
    private fun answering(text: String) = Talker { _, _ -> Told(text, 0.9f) }

    @Test
    fun aRequestIsPutAsTheModelLearnedIt() {
        val asked = Request(
            "Play it in the kitchen.",
            Before("put on some jazz", listOf(Step("play", mapOf("what" to "jazz"))), "room"),
            mapOf("kitchen" to listOf("room", "light")),
        )
        val list = listOf(play, dim, level).map { skill -> skills.skills.first { it.id == skill } }
        assertEquals(
            """
            1 Play music (what: text, room: room or none)
            2 Turn a light down (light: light, level: number)
            3 tell how loud the music is
            Known: kitchen = room, light
            Before: "put on some jazz" -> asked Where it plays for: Play music (what=jazz)
            Said: Play it in the kitchen.
            """.trimIndent(),
            known.prompt(asked, list),
        )
    }

    @Test
    fun theLikeliestSkillsAreListedFirst() {
        assertEquals(dim, known.listed(Request("make the lamp darker", known = mapOf("lamp" to listOf("light")))).first().id)
        assertEquals(level, known.listed(Request("how loud is it right now")).first().id)
        assertEquals(play, known.listed(Request("something else", Before("put on some jazz", listOf(Step(play))))).first().id)
        assertEquals(listOf(play), known.listed(Request("make the lamp darker", only = listOf(play))).map(Skill::id))
    }

    @Test
    fun anAnswerBecomesSteps() {
        val asked = Request("put on jazz in the kitchen and dim the lamp to twenty", known = mapOf("kitchen" to listOf("room"), "lamp" to listOf("light")))
        val list = known.listed(asked).map(Skill::id)
        val understood = known.understand(asked, answering("${list.indexOf(play) + 1} what=jazz, room=kitchen ; ${list.indexOf(dim) + 1} light=lamp, level=20"))
        assertEquals(listOf(Step(play, mapOf("what" to "jazz", "room" to "kitchen")), Step(dim, mapOf("light" to "lamp", "level" to "20"))), understood.steps)
        assertEquals(0.9f, understood.sure)
        assertEquals(mapOf("what" to "jazz"), known.understand(asked, answering("${list.indexOf(play) + 1} what=JazZ")).steps.single().with)
        assertTrue(known.understand(asked, answering("none")).steps.isEmpty())
        assertTrue(known.understand(asked, answering("undo")).undo)
    }

    @Test
    fun aNameTheModelIsNotAskedForIsAddedFromWhatWasHeard() {
        val asked = Request("how loud is the kitchen", known = mapOf("kitchen" to listOf("room")))
        val number = known.listed(asked).indexOfFirst { it.id == level } + 1
        assertEquals(listOf(Step(level, mapOf("room" to "kitchen"))), known.understand(asked, answering("$number")).steps)
    }

    @Test
    fun onlyWhatWasSaidCanBeAnswered() {
        val list = listOf(play, dim).map { skill -> skills.skills.first { it.id == skill } }
        val grammar = Grammar(Request("Dim it, to thirty five!"), list).toString().lines()
        assertTrue("root ::= \"none\" | step (\" ; \" step (\" ; \" step (\" ; \" step)?)?)?" in grammar)
        assertTrue("step ::= \"1\" (\" \" (s1-0 | s1-1))? | \"2\" (\" \" (s2-0 | s2-1))?" in grammar)
        assertTrue("s1-0 ::= \"what=\" words (\", \" (s1-1))?" in grammar)
        assertTrue("w0-1 ::= [iI] [tT] (\",\"? \" \" w0-2)?" in grammar)
        assertTrue("w0-4 ::= [fF] [iI] [vV] [eE]" in grammar)
        assertTrue(grammar.first { it.startsWith("number ::=") }.contains("\"35\""))
        assertFalse(grammar.any { "undo" in it })
        val again = Grammar(Request("more", Before("dim it", listOf(Step(dim)))), list).toString()
        assertTrue("\"none\" | \"undo\" | step" in again)
        assertTrue(Grammar(Request("more", only = listOf(dim)), list.drop(1)).toString().contains("root ::= step\n"))
    }

    @Test
    fun numbersAreHeardAsWordsToo() {
        for ((said, heard) in mapOf(
            "thirty five" to listOf(35.0),
            "a hundred and twenty" to listOf(120.0),
            "two hundred" to listOf(200.0),
            "from ten to 4.5" to listOf(10.0, 4.5),
            "seven thirty" to listOf(7.0, 30.0),
            "half" to listOf(50.0),
            "nothing at all" to emptyList(),
            "one two" to listOf(1.0, 2.0),
        )) assertEquals(said, heard, numbersIn(said))
    }

    private companion object {
        const val play = "play"
        const val dim = "dim"
        const val level = "?level"
        val skills = Skills(
            listOf(
                Skill(
                    play,
                    "Play music.",
                    listOf(Value("what", TEXT, "what: text", "What to play", needed = true), Value("room", NAME, "room: room or none", "Where it plays", "room")),
                    listOf("play some [what:jazz]", "put on [what:the radio] in the [room:kitchen]"),
                ),
                Skill(
                    dim,
                    "Turn a light down",
                    listOf(Value("light", NAME, "light: light", "Which light", "light", true), Value("level", "number", "level: number", "How bright")),
                    listOf("dim the [light:lamp]", "make the [light:bedroom] darker"),
                ),
                Skill(level, "tell how loud the music is", listOf(Value("room", NAME, kind = "room")), listOf("how loud is it", "what is the volume")),
            ),
        )
        val sentences = sentences()
        val known = sentences.prepare(skills)

        @JvmStatic
        @AfterClass
        fun end() = sentences.close()
    }
}
