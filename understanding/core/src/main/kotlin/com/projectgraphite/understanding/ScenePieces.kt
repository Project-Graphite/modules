package com.projectgraphite.understanding

private const val START = "<|startoftext|>"
private const val END = "<|endoftext|>"
private const val MOST_PIECES = 77
private val parts = Regex("'s|'t|'re|'ve|'m|'ll|'d|\\p{L}+|\\p{N}|[^\\s\\p{L}\\p{N}]+")

private val letters: Map<Byte, Char> = buildMap {
    val shown = ('!'..'~') + ('¡'..'¬') + ('®'..'ÿ')
    shown.forEach { put(it.code.toByte(), it) }
    (0..255).filter { it.toChar() !in shown }.forEachIndexed { index, value -> put(value.toByte(), (256 + index).toChar()) }
}

internal class ScenePieces(private val ids: Map<String, Int>, merges: Sequence<String>) {
    private val ranks = merges.filter { ' ' in it && !it.startsWith("#version") }.withIndex().associate { (rank, pair) -> pair to rank }

    fun split(sentence: String): LongArray {
        val pieces = parts.findAll(sentence.lowercase()).flatMap { pieces(it.value) }.take(MOST_PIECES - 2).toList()
        return (listOf(START) + pieces + END).map { ids.getValue(it).toLong() }.toLongArray()
    }

    private fun pieces(part: String): List<String> {
        var pieces = part.toByteArray().map { letters.getValue(it).toString() }
        pieces = pieces.dropLast(1) + (pieces.last() + "</w>")
        while (pieces.size > 1) {
            val at = (0 until pieces.size - 1).minBy { ranks["${pieces[it]} ${pieces[it + 1]}"] ?: Int.MAX_VALUE }
            if ("${pieces[at]} ${pieces[at + 1]}" !in ranks) break
            pieces = pieces.subList(0, at) + (pieces[at] + pieces[at + 1]) + pieces.subList(at + 2, pieces.size)
        }
        return pieces
    }
}
