package com.projectgraphite.understanding

import java.io.File
import kotlinx.serialization.json.Json

fun main(arguments: Array<String>) {
    sentences().use { sentences ->
        val started = System.nanoTime()
        val known = sentences.learn(Json.decodeFromString(File(arguments[0]).readText()))
        println("learned in ${(System.nanoTime() - started) / 1_000_000} ms")
        val asked = File(arguments[1]).readLines().filter(String::isNotBlank).map(::Asked)
        val before = System.nanoTime()
        val meanings = asked.map { known.understand(it.sentence) }
        println("each sentence took ${(System.nanoTime() - before) / 1_000_000f / asked.size} ms")
        val real = asked.indices.filter { asked[it].command != "-" }
        val chosen = meanings.map { meaning -> meaning.guesses.firstOrNull()?.takeIf { it.sure > meaning.nothing } }
        println("first guess right ${real.count { chosen[it]?.command == asked[it].command }} of ${real.size}, among three ${real.count { at -> meanings[at].guesses.any { it.command == asked[at].command } }}")
        for (limit in listOf(0.4f, 0.5f, 0.6f, 0.7f, 0.8f, 0.9f)) {
            val sure = chosen.map { guess -> guess?.takeIf { it.sure >= limit } }
            println(
                "from $limit: right ${real.count { sure[it]?.command == asked[it].command }}, " +
                    "wrong ${real.count { sure[it] != null && sure[it]?.command != asked[it].command }}, " +
                    "started by mistake ${asked.indices.count { asked[it].command == "-" && sure[it] != null }} of ${asked.size - real.size}",
            )
        }
        val valued = real.filter { asked[it].values.isNotEmpty() && chosen[it]?.command == asked[it].command }
        println("values right ${valued.count { chosen[it]?.values == asked[it].values }} of ${valued.size}")
        asked.indices.forEach { at ->
            val guess = chosen[at]
            if ((guess?.command ?: "-") != asked[at].command || (at in valued && guess?.values != asked[at].values)) {
                println("  ${asked[at].sentence} -> ${guess?.command ?: "-"} ${guess?.sure ?: ""} ${guess?.values ?: ""}, not ${asked[at].command} ${asked[at].values}")
            }
        }
    }
}

private class Asked(line: String) {
    val command = line.substringBefore('|')
    val sentence = line.substringAfter('|').substringBefore('=')
    val values = line.substringAfter('=', "").split(',').filter(String::isNotEmpty).associate { it.substringBefore(':') to it.substringAfter(':') }
}
