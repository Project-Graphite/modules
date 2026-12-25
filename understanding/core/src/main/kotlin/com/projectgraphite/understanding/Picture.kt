package com.projectgraphite.understanding

import java.nio.ByteBuffer
import java.nio.ByteOrder
import java.nio.FloatBuffer

class Picture(val width: Int, val height: Int, private val pixels: IntArray) {
    internal fun square(side: Int, middle: FloatArray, spread: FloatArray): FloatBuffer {
        val planes = ByteBuffer.allocateDirect(3 * side * side * Float.SIZE_BYTES).order(ByteOrder.nativeOrder()).asFloatBuffer()
        val columns = IntArray(side + 1) { it * width / side }
        for (y in 0 until side) {
            val top = y * height / side
            val bottom = ((y + 1) * height / side).coerceAtLeast(top + 1)
            for (x in 0 until side) {
                val left = columns[x]
                val right = columns[x + 1].coerceAtLeast(left + 1)
                var red = 0
                var green = 0
                var blue = 0
                for (row in top until bottom) for (column in left until right) {
                    val pixel = pixels[row * width + column]
                    red += pixel shr 16 and 255
                    green += pixel shr 8 and 255
                    blue += pixel and 255
                }
                val whole = 255f * (bottom - top) * (right - left)
                val at = y * side + x
                planes.put(at, (red / whole - middle[0]) / spread[0])
                planes.put(side * side + at, (green / whole - middle[1]) / spread[1])
                planes.put(2 * side * side + at, (blue / whole - middle[2]) / spread[2])
            }
        }
        return planes
    }
}
