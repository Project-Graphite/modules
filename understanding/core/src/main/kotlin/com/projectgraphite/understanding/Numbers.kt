package com.projectgraphite.understanding

private val ones = ("zero one two three four five six seven eight nine ten eleven twelve thirteen fourteen fifteen sixteen seventeen " +
    "eighteen nineteen").split(' ').withIndex().associate { (value, word) -> word to value }
private val tens = "twenty thirty forty fifty sixty seventy eighty ninety".split(' ').withIndex().associate { (value, word) -> word to (value + 2) * 10 }
private val shares = mapOf("half" to 50, "quarter" to 25, "third" to 33, "quarters" to 75, "maximum" to 100, "max" to 100, "full" to 100)
private val pieces = Regex("\\d+(?:[.,]\\d+)?|[a-z]+")

internal fun numbersIn(text: String): List<Double> {
    val found = mutableListOf<Double>()
    var sum = 0
    var open = false
    fun end() {
        if (open) found += sum.toDouble()
        sum = 0
        open = false
    }
    for (piece in pieces.findAll(text.lowercase()).map(MatchResult::value)) {
        val one = ones[piece]
        val ten = tens[piece]
        when {
            piece[0].isDigit() -> {
                end()
                found += piece.replace(',', '.').toDouble()
            }
            one != null -> {
                if (open && (sum % 10 != 0 || one > 9 && sum % 100 != 0 || sum == 0)) end()
                sum += one
                open = true
            }
            ten != null -> {
                if (open && sum % 100 != 0) end()
                sum += ten
                open = true
            }
            piece == "hundred" -> {
                sum = (if (sum == 0) 1 else sum) * 100
                open = true
            }
            piece == "thousand" -> {
                sum = (if (sum == 0) 1 else sum) * 1_000
                open = true
            }
            piece != "and" || !open -> end()
        }
        shares[piece]?.let { found += it.toDouble() }
    }
    end()
    return found
}
