package com.projectgraphite.understanding.app

import java.io.BufferedInputStream
import java.io.IOException
import java.io.InputStream
import java.net.InetAddress
import java.net.ServerSocket
import java.net.Socket
import java.net.SocketException
import java.net.URLDecoder
import java.security.MessageDigest
import java.util.concurrent.Executors

private const val MOST_BYTES = 8 shl 20
private const val MOST_LINE = 8 shl 10
private const val PATIENCE_MS = 60_000

class Request(val method: String, val path: List<String>, val asked: Map<String, String>, val kind: String, val body: ByteArray)

class Reply(val status: Int, val json: String)

class Door(port: Int, private val key: String?, private val answer: (Request) -> Reply) : AutoCloseable {
    private val socket = ServerSocket(port, 16, InetAddress.getByName(if (key == null) "127.0.0.1" else "0.0.0.0"))
    private val workers = Executors.newCachedThreadPool()

    init {
        workers.execute {
            try {
                while (true) {
                    val guest = socket.accept()
                    workers.execute { guest.use(::serve) }
                }
            } catch (broken: SocketException) {
                if (!socket.isClosed) throw broken
            }
        }
    }

    override fun close() {
        socket.close()
        workers.shutdownNow()
    }

    private fun serve(guest: Socket) {
        guest.soTimeout = PATIENCE_MS
        guest.tcpNoDelay = true
        val from = BufferedInputStream(guest.getInputStream())
        try {
            while (true) {
                val first = line(from)?.split(' ')?.takeIf { it.size == 3 } ?: return
                val headers = generateSequence { line(from)?.takeIf(String::isNotEmpty) }
                    .associate { it.substringBefore(':').trim().lowercase() to it.substringAfter(':').trim() }
                val length = headers["content-length"]?.toIntOrNull() ?: 0
                val reply = when {
                    length !in 0..MOST_BYTES -> Reply(413, problem("Request body too large"))
                    !welcome(guest, headers) -> Reply(403, problem("Not allowed"))
                    else -> {
                        if (headers["expect"] == "100-continue") guest.getOutputStream().write("HTTP/1.1 100 Continue\r\n\r\n".toByteArray())
                        answer(request(first[0], first[1], headers["content-type"].orEmpty(), body(from, length) ?: return))
                    }
                }
                val stays = reply.status != 413 && reply.status != 403 && !headers["connection"].equals("close", ignoreCase = true)
                val json = reply.json.toByteArray()
                val head = "HTTP/1.1 ${reply.status} -\r\nContent-Type: application/json\r\nContent-Length: ${json.size}\r\n" +
                    "Connection: ${if (stays) "keep-alive" else "close"}\r\n\r\n"
                guest.getOutputStream().write(head.toByteArray() + json)
                if (!stays) return
            }
        } catch (_: IOException) {
            return
        }
    }

    private fun welcome(guest: Socket, headers: Map<String, String>): Boolean {
        if ("origin" in headers) return false
        val host = headers["host"].orEmpty().substringBeforeLast(':')
        if (guest.inetAddress.isLoopbackAddress) return host == "127.0.0.1" || host == "localhost"
        val shown = headers["authorization"].orEmpty().removePrefix("Bearer ")
        return key != null && MessageDigest.isEqual(shown.toByteArray(), key.toByteArray())
    }

    private fun request(method: String, target: String, kind: String, body: ByteArray): Request {
        fun read(text: String) = URLDecoder.decode(text, "UTF-8")
        val asked = target.substringAfter('?', "").split('&').filter(String::isNotEmpty)
            .associate { read(it.substringBefore('=')) to read(it.substringAfter('=', "")) }
        return Request(method, target.substringBefore('?').split('/').filter(String::isNotEmpty).map(::read), asked, kind.substringBefore(';').trim(), body)
    }

    private fun body(from: InputStream, length: Int): ByteArray? {
        val body = ByteArray(length)
        var at = 0
        while (at < length) {
            val read = from.read(body, at, length - at)
            if (read < 0) return null
            at += read
        }
        return body
    }

    private fun line(from: InputStream): String? {
        val line = StringBuilder()
        while (line.length < MOST_LINE) {
            val letter = from.read()
            if (letter < 0) return null
            if (letter == '\n'.code) return line.toString().removeSuffix("\r")
            line.append(letter.toChar())
        }
        return null
    }
}
