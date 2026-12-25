package com.projectgraphite.understanding

import ai.onnxruntime.OnnxTensor
import java.nio.ByteBuffer
import kotlin.math.exp
import kotlinx.serialization.Serializable

private const val SIDE = 416L
private val black = FloatArray(3)
private val whole = FloatArray(3) { 1f }

@Serializable
data class Thing(val name: String, val sure: Float, val left: Float, val top: Float, val right: Float, val bottom: Float)

class Things(model: ByteBuffer, threads: Int) : AutoCloseable {
    private val session = session(model, threads)

    @Synchronized
    fun find(picture: Picture, sure: Float = 0.5f): List<Thing> =
        OnnxTensor.createTensor(runtime, picture.square(SIDE.toInt(), black, whole), longArrayOf(1, 3, SIDE, SIDE)).use { pixels ->
            session.run(mapOf("pixel_values" to pixels)).use { result ->
                val scores = (result["logits"].get() as OnnxTensor).floatBuffer
                val places = (result["pred_boxes"].get() as OnnxTensor).floatBuffer
                (0 until places.remaining() / 4).mapNotNull { row ->
                    val kind = names.indices.maxBy { scores[row * names.size + it] }
                    val chance = 1f / (1f + exp(-scores[row * names.size + kind]))
                    if (chance < sure) return@mapNotNull null
                    val (x, y, width, height) = List(4) { places[row * 4 + it] }
                    Thing(names[kind], chance, x - width / 2, y - height / 2, x + width / 2, y + height / 2)
                }.sortedByDescending(Thing::sure)
            }
        }

    override fun close() = session.close()

    companion object {
        val names = listOf(
            "person", "bicycle", "car", "motorbike", "aeroplane", "bus", "train", "truck", "boat", "traffic light", "fire hydrant",
            "stop sign", "parking meter", "bench", "bird", "cat", "dog", "horse", "sheep", "cow", "elephant", "bear", "zebra", "giraffe",
            "backpack", "umbrella", "handbag", "tie", "suitcase", "frisbee", "skis", "snowboard", "ball", "kite", "baseball bat",
            "baseball glove", "skateboard", "surfboard", "tennis racket", "bottle", "wine glass", "cup", "fork", "knife", "spoon", "bowl",
            "banana", "apple", "sandwich", "orange", "broccoli", "carrot", "hot dog", "pizza", "donut", "cake", "chair", "sofa", "plant",
            "bed", "table", "toilet", "screen", "laptop", "mouse", "remote", "keyboard", "phone", "microwave", "oven", "toaster", "sink",
            "fridge", "book", "clock", "vase", "scissors", "teddy bear", "hair dryer", "toothbrush",
        )
    }
}
