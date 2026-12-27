package com.projectgraphite.understanding

import ai.onnxruntime.OnnxTensor
import java.nio.ByteBuffer
import java.nio.LongBuffer

internal class Reading(val words: List<String>, val meaning: FloatArray, val hints: List<FloatArray>)

internal class WordModel(model: ByteBuffer, vocabulary: Sequence<String>, threads: Int) : AutoCloseable {
    private val pieces = WordPieces(vocabulary)
    private val session = session(model, threads)

    fun read(sentence: String): Reading {
        val split = pieces.split(sentence)
        val count = split.ids.size
        val states = run(split.ids)
        val size = states.size / count
        val meaning = FloatArray(size)
        val hints = List(split.words.size) { FloatArray(size) }
        for (piece in 0 until count) {
            val from = piece * size
            for (index in 0 until size) meaning[index] += states[from + index]
            val hint = hints.getOrNull(split.owners[piece]) ?: continue
            for (index in 0 until size) hint[index] += states[from + index]
        }
        hints.forEach { it.toUnit() }
        return Reading(split.words, meaning.toUnit(), hints)
    }

    private fun run(ids: LongArray): FloatArray {
        val inputs = mapOf(
            "input_ids" to tensor(ids),
            "attention_mask" to tensor(LongArray(ids.size) { 1 }),
            "token_type_ids" to tensor(LongArray(ids.size)),
        )
        try {
            return session.run(inputs).use { result ->
                val states = (result[0] as OnnxTensor).floatBuffer
                FloatArray(states.remaining()).also(states::get)
            }
        } finally {
            inputs.values.forEach(OnnxTensor::close)
        }
    }

    private fun tensor(values: LongArray) =
        OnnxTensor.createTensor(runtime, LongBuffer.wrap(values), longArrayOf(1, values.size.toLong()))

    override fun close() = session.close()
}
