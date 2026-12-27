package com.projectgraphite.understanding

internal const val TEXT = "text"
internal const val NAME = "name"
internal const val UNDO = "undo"
private const val MOST_STEPS = 4
private val steady = listOf(0, 1, 2, 5, 10, 20, 25, 50, 75, 100, 120, 360)
private val edges = Regex("^[^\\p{L}\\p{N}]+|[^\\p{L}\\p{N}%°]+$")

internal class Grammar(private val asked: Request, private val list: List<Skill>) {
    private val rules = linkedMapOf<String, String>()

    init {
        val steps = list.mapIndexed { index, skill -> step(index + 1, skill) }
        rules["step"] = steps.joinToString(" | ")
        val more = "step" + " (\" ; \" step".repeat(MOST_STEPS - 1) + ")?".repeat(MOST_STEPS - 1)
        rules["root"] = when {
            asked.only.isNotEmpty() -> "step"
            asked.before != null -> "\"none\" | \"$UNDO\" | $more"
            else -> "\"none\" | $more"
        }
    }

    override fun toString() = rules.entries.joinToString("\n", postfix = "\n") { (name, rule) -> "$name ::= $rule" }

    private fun step(number: Int, skill: Skill): String {
        val values = skill.values.filterNot(Value::silent)
        for (at in values.indices.reversed()) {
            val later = (at + 1 until values.size).joinToString(" | ") { "s$number-$it" }
            rules["s$number-$at"] = "${literal(values[at].key + "=")} ${rule(values[at])}" + if (later.isEmpty()) "" else " (\", \" ($later))?"
        }
        val first = values.indices.joinToString(" | ") { "s$number-$it" }
        return literal(number.toString()) + if (first.isEmpty()) "" else " (\" \" ($first))?"
    }

    private fun rule(value: Value): String = when (value.`is`) {
        "choice" -> value.choices.joinToString(" | ", "(", ")", transform = ::literal)
        "number" -> "number".also { rules.getOrPut(it) { numbers() } }
        "length" -> "length".also { rules.getOrPut(it) { "${rule(Value(""))} | \"-\"? ${amounts()} \" \" (\"seconds\" | \"minutes\" | \"hours\")" } }
        "clock" -> "clock".also { rules.getOrPut(it) { "${rule(Value(""))} | [0-2] [0-9] \":\" [0-5] [0-9]" } }
        else -> "words".also { rules.getOrPut(it, ::words) }
    }

    private fun amounts() = (heard() + 0.0).joinToString(" | ", "(", ")") { literal(shown(it)) }

    private fun numbers() = "\"-\"? " + (heard() + steady.map(Int::toDouble) + 0.5).distinct().joinToString(" | ", "(", ")") { literal(shown(it)) }

    private fun heard() = (numbersIn(asked.text) + asked.before?.let { numbersIn(it.said) + it.steps.flatMap { step -> step.with.values.flatMap(::numbersIn) } }.orEmpty()).distinct()

    private fun words(): String {
        val starts = asked.sentences().flatMapIndexed { line, sentence ->
            val words = sentence.split(Regex("\\s+")).filter { edges.replace(it, "").isNotEmpty() }
            for (at in words.indices.reversed()) {
                val bare = edges.replace(words[at], "")
                val after = words[at].substringAfter(bare)
                val next = if (at == words.lastIndex) "" else " (${if (after.isEmpty()) "" else "${literal(after)}? "}\" \" w$line-${at + 1})?"
                rules["w$line-$at"] = anyCase(bare) + next
            }
            words.indices.map { "w$line-$it" }
        }
        return starts.joinToString(" | ").ifEmpty { "\"-\"" }
    }
}

private fun shown(number: Double) = if (number % 1 == 0.0) number.toLong().toString() else number.toString()

private fun literal(text: String) = "\"${text.replace("\\", "\\\\").replace("\"", "\\\"")}\""

private fun anyCase(word: String) = word.map { letter ->
    val (small, large) = letter.lowercaseChar() to letter.uppercaseChar()
    if (small == large) literal(letter.toString()) else "[$small$large]"
}.joinToString(" ")
