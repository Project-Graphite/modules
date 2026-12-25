package com.projectgraphite.understanding

import java.io.DataInputStream
import java.io.DataOutputStream
import java.util.stream.IntStream
import kotlin.math.exp
import kotlin.math.ln
import kotlin.math.pow
import kotlin.math.sqrt

private const val PARTS = 16

internal class Chooser(
    val options: List<String>,
    private val middle: FloatArray,
    private val weights: FloatArray,
    private val bias: FloatArray,
) {
    fun chances(vector: FloatArray): FloatArray = FloatArray(options.size).also { score(centred(vector, middle), weights, bias, it) }

    fun logs(vector: FloatArray): FloatArray = chances(vector).also { chances ->
        for (index in chances.indices) chances[index] = ln(chances[index].coerceAtLeast(1e-9f))
    }

    fun save(to: DataOutputStream) {
        to.writeInt(options.size)
        options.forEach(to::writeUTF)
        for (values in listOf(middle, weights, bias)) {
            to.writeInt(values.size)
            values.forEach(to::writeFloat)
        }
    }

    companion object {
        fun load(from: DataInputStream): Chooser {
            val options = List(from.readInt()) { from.readUTF() }
            fun values() = FloatArray(from.readInt()) { from.readFloat() }
            return Chooser(options, values(), values(), values())
        }

        fun learn(options: List<String>, vectors: List<FloatArray>, answers: IntArray, rounds: Int): Chooser {
            val middle = average(vectors)
            val inputs = vectors.map { centred(it, middle) }
            val count = options.size
            val size = middle.size
            val often = IntArray(count).also { often -> answers.forEach { often[it]++ } }
            val worth = FloatArray(count) { if (often[it] == 0) 0f else 1f / (often[it] * often.count { times -> times > 0 }) }
            val weights = FloatArray(size * count)
            val bias = FloatArray(count)
            val speed = FloatArray(weights.size)
            val spread = FloatArray(weights.size)
            val slopes = List(PARTS) { FloatArray(weights.size) }
            val leans = List(PARTS) { FloatArray(count) }
            for (round in 1..rounds) {
                IntStream.range(0, PARTS).parallel().forEach { part ->
                    val slope = slopes[part].apply { fill(0f) }
                    val lean = leans[part].apply { fill(0f) }
                    val miss = FloatArray(count)
                    for (row in part until inputs.size step PARTS) {
                        val input = inputs[row]
                        score(input, weights, bias, miss)
                        miss[answers[row]] -= 1f
                        for (option in 0 until count) {
                            miss[option] *= worth[answers[row]]
                            lean[option] += miss[option]
                        }
                        for (index in 0 until size) {
                            val value = input[index]
                            val at = index * count
                            for (option in 0 until count) slope[at + option] += value * miss[option]
                        }
                    }
                }
                val fast = 1f - 0.9f.pow(round)
                val slow = 1f - 0.999f.pow(round)
                IntStream.range(0, PARTS).parallel().forEach { part ->
                    for (at in weights.size / PARTS * part until if (part == PARTS - 1) weights.size else weights.size / PARTS * (part + 1)) {
                        var slope = 1e-5f * weights[at]
                        for (each in slopes) slope += each[at]
                        speed[at] = 0.9f * speed[at] + 0.1f * slope
                        spread[at] = 0.999f * spread[at] + 0.001f * slope * slope
                        weights[at] -= 0.1f * (speed[at] / fast) / (sqrt(spread[at] / slow) + 1e-8f)
                    }
                }
                for (lean in leans) for (option in 0 until count) bias[option] -= 0.5f * lean[option]
            }
            return Chooser(options, middle, weights, bias)
        }

        private fun centred(vector: FloatArray, middle: FloatArray) =
            FloatArray(vector.size) { vector[it] - middle[it] }.toUnit()

        private fun score(input: FloatArray, weights: FloatArray, bias: FloatArray, into: FloatArray) {
            bias.copyInto(into)
            for (index in input.indices) {
                val value = input[index]
                val at = index * into.size
                for (option in into.indices) into[option] += value * weights[at + option]
            }
            toChances(into)
        }
    }
}

internal fun toChances(scores: FloatArray) {
    val most = scores.max()
    var sum = 0f
    for (index in scores.indices) {
        scores[index] = exp(scores[index] - most)
        sum += scores[index]
    }
    for (index in scores.indices) scores[index] /= sum
}
