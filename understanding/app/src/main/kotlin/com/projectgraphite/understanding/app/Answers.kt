package com.projectgraphite.understanding.app

import com.projectgraphite.understanding.Request as Asked
import java.io.IOException
import kotlinx.serialization.Serializable
import kotlinx.serialization.json.Json

private val names = Regex("[a-z0-9-]{1,40}")

@Serializable
private data class Problem(val problem: String)

@Serializable
private data class Said(val text: String)

fun problem(text: String) = Json.encodeToString(Problem(text))

class Answers(private val mind: Mind) {
    fun answer(request: Request): Reply = try {
        val path = request.path
        val name = path.getOrNull(1) ?: request.asked["for"]
        require(name == null || names.matches(name)) { "Name must use lowercase letters, digits and hyphens" }
        when (path.firstOrNull()) {
            null -> if (request.method == "GET") Reply(200, Json.encodeToString(mind.state())) else none
            "commands" -> if (path.size == 2) commands(request, path[1]) else none
            "skills" -> if (path.size == 2) skills(request, path[1]) else none
            "wake" -> if (request.method == "POST" && path.size == 1) done(mind::wake) else none
            "questions" -> questions(request, path.drop(1))
            "look" -> if (request.method == "POST" && path.size == 1) Reply(200, Json.encodeToString(mind.look(request.asked["for"], request.body))) else none
            else -> none
        }
    } catch (wrong: IllegalArgumentException) {
        Reply(400, problem(wrong.message.orEmpty()))
    } catch (broken: IOException) {
        Reply(503, problem(broken.message.orEmpty()))
    }

    private fun commands(request: Request, name: String): Reply = when (request.method) {
        "PUT" -> Reply(200, Json.encodeToString(mind.teach(name, json(request))))
        "GET" -> mind.lesson(name)?.let { Reply(200, Json.encodeToString(it)) } ?: none
        "POST" -> mind.understand(name, Json.decodeFromString<Said>(json(request).decodeToString()).text)
            ?.let { Reply(200, Json.encodeToString(it)) }
            ?: unknown(mind.lesson(name), "Command set not found")
        "DELETE" -> done { mind.forgetCommands(name) }
        else -> none
    }

    private fun skills(request: Request, name: String): Reply = when (request.method) {
        "PUT" -> Reply(200, Json.encodeToString(mind.teachSkills(name, json(request))))
        "GET" -> mind.skillLesson(name)?.let { Reply(200, Json.encodeToString(it)) } ?: none
        "POST" -> mind.understand(name, Json.decodeFromString<Asked>(json(request).decodeToString()))
            ?.let { Reply(200, Json.encodeToString(it)) }
            ?: unknown(mind.skillLesson(name), "Skill set not found")
        "DELETE" -> done { mind.forgetSkills(name) }
        else -> none
    }

    private fun unknown(lesson: Lesson?, missing: String) = if (lesson == null) Reply(404, problem(missing)) else Reply(409, problem("Model is still training"))

    private fun questions(request: Request, path: List<String>): Reply = when {
        request.method == "PUT" && path.size == 1 -> done { mind.ask(path[0], json(request)) }
        request.method == "GET" && path.size == 1 -> mind.asked(path[0])?.let { Reply(200, it) } ?: none
        request.method == "DELETE" && path.size == 1 -> done { mind.forgetQuestions(path[0]) }
        request.method == "POST" && path.size == 3 -> if (mind.show(path[0], path[1], path[2], request.body)) Reply(200, "{}") else none
        request.method == "DELETE" && path.size == 3 -> done { mind.forgetShown(path[0], path[1], path[2]) }
        else -> none
    }

    private fun json(request: Request): ByteArray {
        require(request.kind == "application/json") { "Send application/json" }
        return request.body
    }

    private fun done(work: () -> Unit): Reply {
        work()
        return Reply(200, "{}")
    }

    private companion object {
        val none = Reply(404, problem("Not found"))
    }
}
