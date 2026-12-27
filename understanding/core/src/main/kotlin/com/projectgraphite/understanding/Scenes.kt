package com.projectgraphite.understanding

import ai.onnxruntime.OnnxTensor
import java.nio.ByteBuffer
import java.nio.FloatBuffer
import java.nio.LongBuffer
import kotlinx.serialization.Serializable

private const val SIDE = 224L
private const val WARMTH = 100f
private const val ENOUGH = 3
private const val ROUNDS = 200
private val middle = floatArrayOf(0.48145466f, 0.4578275f, 0.40821073f)
private val spread = floatArrayOf(0.26862954f, 0.26130258f, 0.27577711f)

@Serializable
data class Answer(val answer: String, val sure: Float)

class Shown(val question: String, val answer: String, val view: FloatArray)

class Scenes(model: ByteBuffer, vocabulary: Map<String, Int>, merges: Sequence<String>, threads: Int) : AutoCloseable {
    private val pieces = ScenePieces(vocabulary, merges)
    private val session = session(model, threads)
    private val silence = pieces.split("")
    private val darkness = FloatBuffer.allocate((3 * SIDE * SIDE).toInt())

    fun view(picture: Picture): FloatArray = run("image_embeds", silence, picture.square(SIDE.toInt(), middle, spread))

    fun learn(questions: Map<String, Map<String, List<String>>>, shown: List<Shown>): KnownQuestions =
        KnownQuestions(questions.map { (question, answers) ->
            val names = answers.keys.toList()
            val words = answers.values.map { sentences ->
                sentences.map { run("text_embeds", pieces.split(it), darkness) }.takeIf { it.isNotEmpty() }?.let { average(it).toUnit() }
            }
            val pictures = shown.filter { it.question == question && it.answer in names }
            val taught = names.all { name -> pictures.count { it.answer == name } >= ENOUGH }
            KnownQuestion(
                question,
                names,
                words.filterNotNull().takeIf { it.size == names.size },
                if (taught) Chooser.learn(names, pictures.map(Shown::view), IntArray(pictures.size) { names.indexOf(pictures[it].answer) }, ROUNDS) else null,
            )
        })

    @Synchronized
    private fun run(output: String, words: LongArray, pixels: FloatBuffer): FloatArray {
        val size = longArrayOf(1, words.size.toLong())
        val inputs = mapOf(
            "input_ids" to OnnxTensor.createTensor(runtime, LongBuffer.wrap(words), size),
            "attention_mask" to OnnxTensor.createTensor(runtime, LongBuffer.wrap(LongArray(words.size) { 1 }), size),
            "pixel_values" to OnnxTensor.createTensor(runtime, pixels.duplicate(), longArrayOf(1, 3, SIDE, SIDE)),
        )
        try {
            return session.run(inputs, setOf(output)).use { result ->
                val values = (result[0] as OnnxTensor).floatBuffer
                FloatArray(values.remaining()).also(values::get).toUnit()
            }
        } finally {
            inputs.values.forEach(OnnxTensor::close)
        }
    }

    override fun close() = session.close()
}

class KnownQuestions internal constructor(private val questions: List<KnownQuestion>) {
    fun answer(view: FloatArray): Map<String, Answer> = questions.mapNotNull { question -> question.answer(view)?.let { question.name to it } }.toMap()
}

internal class KnownQuestion(
    val name: String,
    private val answers: List<String>,
    private val words: List<FloatArray>?,
    private val chooser: Chooser?,
) {
    fun answer(view: FloatArray): Answer? {
        if (words == null && chooser == null) return null
        val scores = FloatArray(answers.size)
        words?.forEachIndexed { index, meaning -> scores[index] += WARMTH * (meaning dot view) }
        chooser?.logs(view)?.forEachIndexed { index, log -> scores[index] += log }
        toChances(scores)
        val best = scores.indices.maxBy(scores::get)
        return Answer(answers[best], scores[best])
    }
}
