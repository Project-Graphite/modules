package com.projectgraphite.understanding

import java.text.Normalizer

private val space = Regex("\\s+")
private val accents = Regex("\\p{Mn}+")
private const val MOST_PIECES = 128

internal class Pieces(val words: List<String>, val ids: LongArray, val owners: IntArray)

internal class WordPieces(vocabulary: Sequence<String>) {
    private val ids = vocabulary.withIndex().associate { (index, piece) -> piece to index.toLong() }
    private val unknown = ids.getValue("[UNK]")

    fun split(sentence: String): Pieces {
        val words = sentence.trim().split(space).filter(String::isNotEmpty)
        val found = arrayListOf(ids.getValue("[CLS]"))
        val owners = arrayListOf(-1)
        words.forEachIndexed { index, word ->
            for (part in parts(plain(word))) for (piece in pieces(part)) {
                if (found.size == MOST_PIECES - 1) return@forEachIndexed
                found += piece
                owners += index
            }
        }
        found += ids.getValue("[SEP]")
        owners += -1
        return Pieces(words, found.toLongArray(), owners.toIntArray())
    }

    private fun pieces(part: String): List<Long> {
        val found = ArrayList<Long>()
        var start = 0
        while (start < part.length) {
            var end = part.length
            while (end > start && (if (start == 0) "" else "##") + part.substring(start, end) !in ids) end--
            if (end == start) return listOf(unknown)
            found += ids.getValue((if (start == 0) "" else "##") + part.substring(start, end))
            start = end
        }
        return found
    }

    private fun parts(word: String): List<String> {
        val parts = ArrayList<String>()
        val part = StringBuilder()
        for (letter in word) {
            if (letter.isLetterOrDigit()) {
                part.append(letter)
                continue
            }
            if (part.isNotEmpty()) parts += part.toString()
            part.clear()
            parts += letter.toString()
        }
        if (part.isNotEmpty()) parts += part.toString()
        return parts
    }
}

internal fun plain(text: String) = Normalizer.normalize(text.lowercase(), Normalizer.Form.NFD).replace(accents, "")
