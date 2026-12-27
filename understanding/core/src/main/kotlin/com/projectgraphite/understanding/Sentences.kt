package com.projectgraphite.understanding

import java.io.DataInputStream
import java.io.DataOutputStream
import java.nio.ByteBuffer
import kotlinx.serialization.Serializable

private const val NOTHING = ""
private const val FILLINGS = 3
private const val CLOSE = 0.62f
private const val WORTH_NAMING = 0.05f
private const val MOST_GUESSES = 3
private const val SPANS = 12
private const val COMMAND_ROUNDS = 300
private const val VALUE_ROUNDS = 150
private const val MARKS = 256
private const val SPREAD = -0x61c88647
private const val LITERAL = 0.5f

@Serializable
data class Commands(
    val commands: Map<String, List<String>>,
    val values: Map<String, List<String>> = emptyMap(),
    val nothing: List<String> = emptyList(),
)

@Serializable
data class Guess(val command: String, val sure: Float, val values: Map<String, String> = emptyMap())

@Serializable
data class Meaning(val nothing: Float, val guesses: List<Guess>)

class Sentences(model: ByteBuffer, vocabulary: Sequence<String>, threads: Int) : AutoCloseable {
    private val words = WordModel(model, vocabulary, threads)

    @Synchronized
    internal fun read(sentence: String) = words.read(sentence)

    fun learn(commands: Commands): KnownCommands {
        val examples = commands.commands.flatMap { (command, phrases) -> phrases.flatMap { filled(command, it, commands.values) } }
        val readings = examples.map { read(it.text) }
        val meanings = readings.map(Reading::meaning)
        val nothing = commands.nothing.map(::read) + everyday
            .map(::read)
            .filter { sentence -> meanings.none { it dot sentence.meaning > CLOSE } }
        val names = commands.commands.keys.toList() + NOTHING
        val chooser = Chooser.learn(
            names,
            (readings + nothing).map(::traits),
            IntArray(readings.size + nothing.size) { names.indexOf(examples.getOrNull(it)?.command ?: NOTHING) },
            COMMAND_ROUNDS,
        )
        val finders = examples.indices.groupBy { examples[it].command }.mapNotNull { (command, rows) ->
            val slots = rows.flatMap { examples[it].slots }.filter(String::isNotEmpty).distinct()
            if (slots.isEmpty()) return@mapNotNull null
            val kinds = listOf(NOTHING) + slots
            val asked = rows.filter { row -> examples[row].slots.any(String::isNotEmpty) }
            command to Chooser.learn(
                kinds,
                asked.flatMap { readings[it].hints },
                asked.flatMap { row -> examples[row].slots.map(kinds::indexOf) }.toIntArray(),
                VALUE_ROUNDS,
            )
        }.toMap()
        val fixed = examples.filter { example -> example.slots.all(String::isEmpty) }.associate { bare(it.text) to it.command }
        return KnownCommands(this, chooser, finders, fixed)
    }

    fun prepare(skills: Skills, known: Map<String, ByteArray> = emptyMap()): KnownSkills {
        val examples = skills.skills.flatMap(Skill::examples).distinct()
        return KnownSkills(this, skills.skills, examples.associateWith { known[it] ?: small(read(it).meaning) })
    }

    fun load(from: DataInputStream): KnownCommands {
        val chooser = Chooser.load(from)
        val finders = List(from.readInt()) { from.readUTF() to Chooser.load(from) }.toMap()
        return KnownCommands(this, chooser, finders, List(from.readInt()) { from.readUTF() to from.readUTF() }.toMap())
    }

    override fun close() = words.close()

    private companion object {
        val everyday = Sentences::class.java.getResourceAsStream("/everyday.txt")!!.bufferedReader().use { it.readLines() }
    }
}

class KnownCommands internal constructor(
    private val sentences: Sentences,
    private val chooser: Chooser,
    private val finders: Map<String, Chooser>,
    private val fixed: Map<String, String>,
) {
    fun understand(sentence: String): Meaning {
        fixed[bare(sentence)]?.let { return Meaning(0f, listOf(Guess(it, 1f))) }
        val reading = sentences.read(sentence)
        if (reading.words.isEmpty()) return Meaning(1f, emptyList())
        val chances = chooser.chances(traits(reading))
        val guesses = chances.indices
            .filter { chooser.options[it] != NOTHING && chances[it] >= WORTH_NAMING }
            .sortedByDescending(chances::get)
            .take(MOST_GUESSES)
            .map { Guess(chooser.options[it], chances[it], values(chooser.options[it], reading)) }
        return Meaning(chances[chooser.options.indexOf(NOTHING)], guesses)
    }

    fun save(to: DataOutputStream) {
        chooser.save(to)
        to.writeInt(finders.size)
        finders.forEach { (command, finder) ->
            to.writeUTF(command)
            finder.save(to)
        }
        to.writeInt(fixed.size)
        fixed.forEach { (phrase, command) ->
            to.writeUTF(phrase)
            to.writeUTF(command)
        }
    }

    private fun values(command: String, reading: Reading): Map<String, String> {
        val finder = finders[command] ?: return emptyMap()
        val logs = reading.hints.map(finder::logs)
        val spans = (1 until finder.options.size).map { slot -> spans(logs.map { it[slot] - it[0] }) }
        return best(spans, emptyList())?.second.orEmpty()
            .mapIndexed { index, span -> finder.options[index + 1] to trimmed(reading.words.subList(span.from, span.until).joinToString(" ")) }
            .filter { (_, value) -> value.isNotEmpty() }
            .toMap()
    }

    private fun best(left: List<List<Span>>, taken: List<Span>): Pair<Float, List<Span>>? {
        if (left.isEmpty()) return taken.sumOf { it.score.toDouble() }.toFloat() to taken
        return left.first()
            .filter { span -> taken.none { span.from < it.until && it.from < span.until } }
            .mapNotNull { best(left.drop(1), taken + it) }
            .maxByOrNull { it.first }
    }

    private fun spans(gains: List<Float>): List<Span> = gains.indices.flatMap { from ->
        gains.subList(from, gains.size).runningReduce(Float::plus).mapIndexed { length, score -> Span(from, from + length + 1, score) }
    }.sortedByDescending(Span::score).take(SPANS)
}

private fun traits(reading: Reading): FloatArray {
    val marks = FloatArray(MARKS)
    reading.words.map { trimmed(it.lowercase()) }.forEach { marks[Math.floorMod(it.hashCode() * SPREAD ushr 8, MARKS)] += 1f }
    return reading.meaning + marks.toUnit().map { it * LITERAL }
}

private class Span(val from: Int, val until: Int, val score: Float)

private class Example(val command: String, val text: String, val slots: List<String>)

private val slot = Regex("\\{(\\w+)\\}")
private val edges = Regex("^[^\\p{L}\\p{N}]+|[^\\p{L}\\p{N}%°+#)]+$")

private fun trimmed(text: String) = text.replace(edges, "")

private fun bare(text: String) = plain(text).split(' ').map(::trimmed).filter(String::isNotEmpty).joinToString(" ")

private fun filled(command: String, phrase: String, values: Map<String, List<String>>): List<Example> {
    val parts = phrase.trim().split(' ').filter(String::isNotEmpty)
    if (parts.none(slot::matches)) return listOf(Example(command, parts.joinToString(" "), parts.map { NOTHING }))
    return List(FILLINGS) { turn ->
        val words = ArrayList<String>()
        val slots = ArrayList<String>()
        parts.forEachIndexed { place, part ->
            val name = slot.matchEntire(part)?.groupValues?.get(1)
            val known = name?.let { values[it] ?: usual[it] ?: usual.getValue("text") }
            val put = known?.let { it[Math.floorMod(phrase.hashCode() + place + turn * (known.size / FILLINGS + 1), known.size)].split(' ') } ?: listOf(part)
            words += put
            slots += put.map { name ?: NOTHING }
        }
        Example(command, words.joinToString(" "), slots)
    }
}

private val usual = mapOf(
    "number" to listOf("40", "seventy", "a hundred", "twenty five", "5", "sixty", "30", "ninety"),
    "time" to listOf("ten minutes", "an hour", "45 minutes", "half an hour", "two hours", "ninety seconds", "5 minutes"),
    "clock" to listOf("seven", "half past eight", "6 30", "nine pm", "quarter to five", "noon", "7 am"),
    "text" to listOf(
        "call mum", "chocolate cake recipes", "the car needs new tyres", "best headphones under fifty", "good morning everyone",
        "buy bread and milk", "how to fix a leaking tap", "take the washing out", "jazz music", "the meeting is on tuesday at ten",
        "who won the match last night", "dear anna thanks for your letter", "feed the cat", "cheap hotels in paris",
        "what is the tallest mountain", "an idea for the garden", "i will be late today", "the door code is four one nine",
        "funny dog videos", "check the washing machine",
    ),
)
