package com.projectgraphite.understanding.app

import java.net.InetAddress
import java.net.NetworkInterface
import java.net.ServerSocket
import java.net.Socket
import org.junit.Assert.assertEquals
import org.junit.Assume.assumeTrue
import org.junit.Test

class DoorTest {
    private val port = ServerSocket(0).use { it.localPort }

    @Test
    fun aRequestArrivesWhole() = Door(port, null, ::echo).use {
        assertEquals(
            "200 POST [look, a b] {for=desk} image/jpeg 3",
            say("POST /look/a%20b?for=desk HTTP/1.1\r\nHost: 127.0.0.1:$port\r\nContent-Type: image/jpeg; x=y\r\nContent-Length: 3\r\nConnection: close\r\n\r\nabc").single(),
        )
    }

    @Test
    fun oneConnectionCarriesManyRequests() = Door(port, null, ::echo).use {
        val one = "GET /one HTTP/1.1\r\nHost: localhost:$port\r\n\r\n"
        val two = "GET /two HTTP/1.1\r\nHost: localhost:$port\r\nConnection: close\r\n\r\n"
        assertEquals(listOf("200 GET [one] {}  0", "200 GET [two] {}  0"), say(one + two))
    }

    @Test
    fun aWebPageIsTurnedAway() = Door(port, null, ::echo).use {
        assertEquals(refused, say("GET / HTTP/1.1\r\nHost: 127.0.0.1:$port\r\nOrigin: https://example.com\r\n\r\n").single())
        assertEquals(refused, say("GET / HTTP/1.1\r\nHost: example.com:$port\r\n\r\n").single())
    }

    @Test
    fun anotherDeviceNeedsTheKey() {
        val address = NetworkInterface.getNetworkInterfaces().asSequence().filter { it.isUp && !it.isLoopback }
            .flatMap { it.inetAddresses.asSequence() }.firstOrNull { it.isSiteLocalAddress }
        assumeTrue("This computer has no network address", address != null)
        Door(port, "secret", ::echo).use {
            fun ask(line: String) = say("GET / HTTP/1.1\r\nHost: tablet:$port\r\nConnection: close\r\n$line\r\n", address!!).single()
            assertEquals(refused, ask(""))
            assertEquals(refused, ask("Authorization: Bearer wrong\r\n"))
            assertEquals("200 GET [] {}  0", ask("Authorization: Bearer secret\r\n"))
        }
    }

    @Test
    fun aHugeBodyIsRefused() = Door(port, null, ::echo).use {
        assertEquals("413 {\"problem\":\"Request body too large\"}", say("POST /look HTTP/1.1\r\nHost: localhost\r\nContent-Length: 999999999\r\n\r\n").single())
    }

    private fun echo(request: Request) = with(request) { Reply(200, "$method $path $asked $kind ${body.size}") }

    private fun say(text: String, address: InetAddress = InetAddress.getLoopbackAddress()): List<String> = Socket(address, port).use { socket ->
        socket.getOutputStream().write(text.toByteArray())
        val reply = socket.getInputStream().readBytes().decodeToString()
        Regex("HTTP/1.1 (\\d+) -\r\n.*?Content-Length: (\\d+)\r\n.*?\r\n\r\n", RegexOption.DOT_MATCHES_ALL).findAll(reply)
            .map { "${it.groupValues[1]} ${reply.substring(it.range.last + 1, it.range.last + 1 + it.groupValues[2].toInt())}" }
            .toList()
    }

    private companion object {
        const val refused = "403 {\"problem\":\"Not allowed\"}"
    }
}
