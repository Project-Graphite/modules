package com.projectgraphite.understanding

import java.io.DataInputStream
import java.io.DataOutputStream
import java.io.File
import kotlinx.serialization.Serializable
import kotlinx.serialization.json.Json

@Serializable
private class Row(val listed: List<String>, val scores: List<Float>, val understood: Understood)

fun main(arguments: Array<String>) {
    val (skills, asked, answers, port) = arguments
    sentences().use { sentences ->
        val started = System.nanoTime()
        val kept = File("$skills.views")
        val views = if (kept.exists()) DataInputStream(kept.inputStream().buffered()).use(KnownSkills::load) else emptyMap()
        val known = sentences.prepare(Json.decodeFromString(File(skills).readText()), views)
        DataOutputStream(kept.outputStream().buffered()).use(known::save)
        println("prepared in ${(System.nanoTime() - started) / 1_000_000} ms")
        val talk = if (port == "0") Talker { _, _ -> Told("none", 0f) } else Talk(port.toInt())
        val requests = File(asked).readLines().filter(String::isNotBlank).map { Json.decodeFromString<Request>(it) }
        val before = System.nanoTime()
        File(answers).writeText(requests.joinToString("\n") { Json.encodeToString(Row(known.listed(it).map(Skill::id), known.scored(it, it.text).take(10).map { near -> near.second }, known.understand(it, talk))) })
        println("each request took ${(System.nanoTime() - before) / 1_000_000 / requests.size} ms")
    }
}
