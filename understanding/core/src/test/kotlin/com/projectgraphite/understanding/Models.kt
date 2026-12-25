package com.projectgraphite.understanding

import java.io.File
import java.io.RandomAccessFile
import java.nio.ByteBuffer
import java.nio.channels.FileChannel

internal fun file(name: String) = File(System.getProperty("models"), name)

internal fun model(name: String): ByteBuffer =
    RandomAccessFile(file(name), "r").use { it.channel.map(FileChannel.MapMode.READ_ONLY, 0, it.length()) }

internal fun sentences() = Sentences(model("words.onnx"), file("words.txt").useLines { it.toList() }.asSequence(), 4)
