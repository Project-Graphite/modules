package com.projectgraphite.understanding

import java.io.DataInputStream
import java.io.DataOutputStream
import kotlinx.serialization.Serializable

const val SYSTEM = "You run a device for the person who talks to you. You get a list of what can be done, names that are known, " +
    "sometimes what was done before, and what was said. Answer with the number of what the person wants and its values, joined by ; " +
    "when it is more than one. Answer undo to take the last thing back, and none when nothing in the list is wanted."

private const val LISTED = 8
private const val LONGEST = 10
private const val MOST_PARTS = 3
private const val FROM_OTHERS = 3
private const val GAP = 0.2f
private const val CLEAR = 0.9f
private const val CLEAR_BY = 0.04f
private const val WHOLE = 4
private const val NAME_FITS = 0.08f
private const val NAME_MISSING = 0.12f
private const val NAME_HELPS = 0.04f
private const val FINE = 127f
internal const val APART = " ; "
private val joints = Regex("(?:,|\\b(?:and|then|plus|also)\\b)", RegexOption.IGNORE_CASE)
private val marks = Regex("\\[([a-z_]+):([^\\]]+)]")
private val answered = Regex("([a-z_]+)=(.*?)(?=, [a-z_]+=|$)")

@Serializable
data class Value(
    val key: String,
    val `is`: String = TEXT,
    val shape: String = "",
    val about: String = "",
    val kind: String = "",
    val needed: Boolean = false,
    val choices: List<String> = emptyList(),
) {
    internal val named get() = `is` == NAME
    internal val silent get() = shape.isEmpty()
}

@Serializable
data class Skill(val id: String, val means: String, val values: List<Value> = emptyList(), val say: List<String> = emptyList()) {
    internal val line get() = means.removeSuffix(".") + shapes()

    private fun shapes() = values.filterNot(Value::silent).joinToString { it.shape }.let { if (it.isEmpty()) "" else " ($it)" }

    internal fun done(with: Map<String, String>): String {
        val told = values.filter { !it.silent && it.key in with }.joinToString { "${it.key}=${with[it.key]}" }
        return means.removeSuffix(".") + if (told.isEmpty()) "" else " ($told)"
    }

    internal fun examples() = listOf(means) + say.map { example ->
        marks.replace(example) { mark -> values.find { it.key == mark.groupValues[1] }?.kind?.ifEmpty { null } ?: mark.groupValues[2] }
    }
}

@Serializable
data class Skills(val skills: List<Skill>)

@Serializable
data class Step(val id: String, val with: Map<String, String> = emptyMap())

@Serializable
data class Before(val said: String, val steps: List<Step>, val asked: String? = null)

@Serializable
data class Request(
    val text: String,
    val before: Before? = null,
    val known: Map<String, List<String>> = emptyMap(),
    val only: List<String> = emptyList(),
)

internal fun Request.sentences() = listOf(text) + before?.let { listOf(it.said) + it.steps.flatMap { step -> step.with.values } }.orEmpty()

@Serializable
data class Understood(val steps: List<Step> = emptyList(), val undo: Boolean = false, val near: List<String> = emptyList(), val sure: Float = 0f)

class Told(val text: String, val sure: Float)

fun interface Talker {
    fun answer(prompt: String, grammar: String): Told
}

class KnownSkills internal constructor(private val sentences: Sentences, skills: List<Skill>, private val views: Map<String, ByteArray>) {
    private val skills = skills.associateBy(Skill::id)
    private val examples = skills.map { skill -> skill to skill.examples().distinct().map(views::getValue) }

    fun understand(asked: Request, talker: Talker): Understood {
        clear(asked)?.let { return it }
        val list = listed(asked)
        val told = talker.answer(prompt(asked, list), Grammar(asked, list).toString())
        val near = list.map(Skill::id)
        if (told.text == UNDO) return Understood(undo = true, near = near, sure = told.sure)
        val steps = told.text.split(APART).mapNotNull { step ->
            val skill = step.trim().substringBefore(' ').toIntOrNull()?.let { list.getOrNull(it - 1) } ?: return@mapNotNull null
            val with = answered.findAll(step.substringAfter(' ', "")).associate { it.groupValues[1] to asSaid(it.groupValues[2], asked) }
            Step(skill.id, with + heard(skill, asked, with))
        }
        return Understood(steps, near = near, sure = told.sure)
    }

    fun prompt(asked: Request, list: List<Skill>): String {
        val kinds = list.flatMap(Skill::values).filter(Value::named).mapTo(mutableSetOf(), Value::kind)
        val known = asked.known.mapNotNull { (words, of) ->
            of.filter { it in kinds }.takeIf { it.isNotEmpty() }?.let { "$words = ${it.joinToString()}" }
        }
        return buildList {
            list.forEachIndexed { index, skill -> add("${index + 1} ${skill.line}") }
            if (known.isNotEmpty()) add("Known: ${known.joinToString(APART)}")
            asked.before?.let { add("Before: ${told(it)}") }
            add("Said: ${asked.text}")
        }.joinToString("\n")
    }

    fun listed(asked: Request): List<Skill> {
        if (asked.only.isNotEmpty()) return asked.only.mapNotNull(skills::get)
        val before = asked.before?.steps.orEmpty().mapNotNull { skills[it.id] }.distinct()
        val parts = asked.text.split(joints).filter(String::isNotBlank).takeIf { it.size > 1 }.orEmpty().take(MOST_PARTS)
        val others = parts + listOfNotNull(asked.before?.let { "${it.said} ${asked.text}" })
        return (before + near(asked, asked.text, LISTED) + others.flatMap { near(asked, it, FROM_OTHERS) }).distinct().take(LONGEST)
    }

    private fun clear(asked: Request): Understood? {
        val leansOnBefore = asked.before != null && asked.text.trim().count { it == ' ' } < WHOLE - 1
        if (leansOnBefore || asked.only.isNotEmpty() || joints in asked.text) return null
        val scored = scored(asked, asked.text)
        val (skill, score) = scored.first()
        if (score < CLEAR || !skill.values.all(Value::silent) || scored.drop(1).any { score - it.second < CLEAR_BY }) return null
        return Understood(listOf(Step(skill.id, heard(skill, asked, emptyMap()).toMap())), near = scored.take(LISTED).map { it.first.id }, sure = score.coerceAtMost(1f))
    }

    private fun near(asked: Request, text: String, most: Int): List<Skill> {
        val scored = scored(asked, text)
        return scored.take(most).filter { it.second >= scored.first().second - GAP }.map { it.first }
    }

    fun save(to: DataOutputStream) {
        to.writeInt(views.size)
        for ((sentence, view) in views) {
            to.writeUTF(sentence)
            to.writeInt(view.size)
            to.write(view)
        }
    }

    internal fun scored(asked: Request, text: String): List<Pair<Skill, Float>> {
        val have = asked.known.values.flatten().toSet()
        val masked = asked.known.entries.sortedByDescending { it.key.length }.fold(text) { text, (words, kinds) ->
            Regex("(?<!\\w)${Regex.escape(words)}(?!\\w)", RegexOption.IGNORE_CASE).replace(text) { kinds.first() }
        }
        val wanted = setOf(text, masked).map { sentences.read(it).meaning }
        return examples.map { (skill, views) ->
            val named = skill.values.filter(Value::named)
            val needs = named.filter(Value::needed)
            skill to views.maxOf { view -> wanted.maxOf { view dot it } } + when {
                needs.isNotEmpty() -> if (needs.any { it.kind in have }) NAME_FITS else -NAME_MISSING
                named.any { it.kind in have } -> NAME_HELPS
                else -> 0f
            }
        }.sortedByDescending { it.second }
    }

    private fun told(before: Before): String {
        val done = before.steps.mapNotNull { step -> skills[step.id]?.done(step.with) }.joinToString(APART)
        val asked = before.asked?.let { key -> skills[before.steps.firstOrNull()?.id]?.values?.find { it.key == key } }
        return "\"${before.said}\" -> ${if (asked == null) "" else "asked ${asked.about} for: "}$done"
    }

    private fun asSaid(value: String, asked: Request) = asked.sentences().firstNotNullOfOrNull { said -> said.indexOf(value, ignoreCase = true).takeIf { it >= 0 }?.let { said.substring(it, it + value.length) } } ?: value

    private fun heard(skill: Skill, asked: Request, with: Map<String, String>) = skill.values
        .filter { it.silent && it.named && it.key !in with }
        .mapNotNull { value -> asked.known.entries.find { value.kind in it.value }?.let { value.key to it.key } }

    companion object {
        fun load(from: DataInputStream): Map<String, ByteArray> =
            List(from.readInt()) { from.readUTF() to ByteArray(from.readInt()).also(from::readFully) }.toMap()
    }
}

internal fun small(view: FloatArray) = ByteArray(view.size) { Math.round(view[it] * FINE).toByte() }

private infix fun ByteArray.dot(other: FloatArray): Float {
    var sum = 0f
    for (index in indices) sum += this[index] * other[index]
    return sum / FINE
}
