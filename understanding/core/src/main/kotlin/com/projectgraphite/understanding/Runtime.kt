package com.projectgraphite.understanding

import ai.onnxruntime.OrtEnvironment
import ai.onnxruntime.OrtSession
import java.nio.ByteBuffer
import kotlin.math.sqrt

internal val runtime: OrtEnvironment by lazy { OrtEnvironment.getEnvironment() }

internal fun session(model: ByteBuffer, threads: Int): OrtSession = OrtSession.SessionOptions().use { options ->
    options.setIntraOpNumThreads(threads)
    options.setOptimizationLevel(OrtSession.SessionOptions.OptLevel.ALL_OPT)
    options.addConfigEntry("session.force_spinning_stop", "1")
    runtime.createSession(model, options)
}

internal fun FloatArray.toUnit(): FloatArray {
    var sum = 0f
    for (value in this) sum += value * value
    val length = sqrt(sum).coerceAtLeast(1e-9f)
    for (index in indices) this[index] /= length
    return this
}

internal infix fun FloatArray.dot(other: FloatArray): Float {
    var sum = 0f
    for (index in indices) sum += this[index] * other[index]
    return sum
}

internal fun average(vectors: List<FloatArray>): FloatArray {
    val sum = FloatArray(vectors.first().size)
    for (vector in vectors) for (index in sum.indices) sum[index] += vector[index]
    for (index in sum.indices) sum[index] /= vectors.size
    return sum
}
