package com.projectgraphite.understanding

import java.io.IOException
import java.net.HttpURLConnection
import java.net.URI
import kotlin.math.exp
import kotlinx.serialization.SerialName
import kotlinx.serialization.Serializable
import kotlinx.serialization.json.Json

private const val MOST_PIECES = 96
private const val PATIENCE_MS = 30_000
private val lenient = Json { ignoreUnknownKeys = true }

@Serializable
private data class Ask(
    val prompt: String,
    val grammar: String,
    @SerialName("n_predict") val most: Int = MOST_PIECES,
    @SerialName("n_probs") val chances: Int = 1,
    val temperature: Float = 0f,
    @SerialName("cache_prompt") val keeps: Boolean = true,
)

@Serializable
private data class Piece(val token: String, val logprob: Float)

@Serializable
private data class Reply(val content: String, @SerialName("completion_probabilities") val pieces: List<Piece> = emptyList())

class Talk(private val port: Int, private val key: String = "") : Talker {
    private val always = Json { encodeDefaults = true }

    override fun answer(prompt: String, grammar: String): Told {
        val whole = "<|startoftext|><|im_start|>system\n$SYSTEM<|im_end|>\n<|im_start|>user\n$prompt<|im_end|>\n<|im_start|>assistant\n"
        val line = URI("http://127.0.0.1:$port/completion").toURL().openConnection() as HttpURLConnection
        line.readTimeout = PATIENCE_MS
        line.doOutput = true
        line.setRequestProperty("Content-Type", "application/json")
        line.setRequestProperty("Authorization", "Bearer $key")
        line.outputStream.use { it.write(always.encodeToString(Ask(whole, grammar)).toByteArray()) }
        if (line.responseCode != HttpURLConnection.HTTP_OK) {
            throw IOException("The language model answered ${line.responseCode}: ${line.errorStream?.use { it.readBytes().decodeToString() }}")
        }
        val reply = lenient.decodeFromString<Reply>(line.inputStream.use { it.readBytes().decodeToString() })
        return Told(reply.content.trim(), exp(chosen(reply.pieces).sumOf { it.logprob.toDouble() }).toFloat())
    }

    private fun chosen(pieces: List<Piece>): List<Piece> {
        val before = pieces.runningFold("") { said, piece -> said + piece.token }
        return pieces.filterIndexed { at, _ -> ' ' !in before[at].substringAfterLast(APART).trimStart() }
    }
}
