package com.projectgraphite.understanding.app

import android.content.Context
import android.os.SystemClock
import com.projectgraphite.understanding.Talk
import com.projectgraphite.understanding.Talker
import com.projectgraphite.understanding.Told
import java.io.File
import java.io.IOException
import java.net.HttpURLConnection
import java.net.URL
import java.util.UUID
import java.util.concurrent.Executors

private const val PORT_INSIDE = 47891
private const val MODEL = "language.gguf"
private const val CONTEXT = 2048
private const val WRITERS = 4
private const val STARTING_MS = 30_000L
private const val LOOK_AGAIN_MS = 50L

class Language(private val context: Context) : Talker, AutoCloseable {
    private val key = UUID.randomUUID().toString()
    private val talk = Talk(PORT_INSIDE, key)
    private val starter = Executors.newSingleThreadExecutor()
    private val log = File(context.cacheDir, "language.log")
    private var process: Process? = null

    @Volatile
    private var asked = 0L

    init {
        starter.execute(::model)
    }

    fun wake() = starter.execute { synchronized(this, ::start) }

    @Synchronized
    override fun answer(prompt: String, grammar: String): Told {
        start()
        return talk.answer(prompt, grammar)
    }

    fun rest(after: Long) {
        if (SystemClock.elapsedRealtime() - asked > after) stop()
    }

    override fun close() {
        starter.shutdownNow()
        stop()
    }

    @Synchronized
    private fun stop() {
        process?.destroy()
        process = null
    }

    private fun start() {
        asked = SystemClock.elapsedRealtime()
        if (process?.isAlive == true) return
        val libraries = context.applicationInfo.nativeLibraryDir
        val builder = ProcessBuilder(
            "$libraries/libllama-server.so", "-m", model().path, "--host", "127.0.0.1", "--port", "$PORT_INSIDE", "-c", "$CONTEXT", "-np", "1",
            "-t", "$WRITERS", "-tb", "${Runtime.getRuntime().availableProcessors()}", "--no-webui",
        ).redirectErrorStream(true).redirectOutput(log)
        builder.environment() += mapOf("LD_LIBRARY_PATH" to libraries, "LLAMA_API_KEY" to key)
        val started = builder.start().also { process = it }
        while (!ready()) {
            if (!started.isAlive || SystemClock.elapsedRealtime() - asked > STARTING_MS) {
                stop()
                throw IOException("The language model did not start: ${log.readLines().lastOrNull()}")
            }
            Thread.sleep(LOOK_AGAIN_MS)
        }
        talk.answer("", "root ::= \"none\"")
    }

    private fun ready() = try {
        (URL("http://127.0.0.1:$PORT_INSIDE/health").openConnection() as HttpURLConnection).responseCode == HttpURLConnection.HTTP_OK
    } catch (_: IOException) {
        false
    }

    @Synchronized
    private fun model(): File {
        val model = File(context.filesDir, "${context.packageManager.getPackageInfo(context.packageName, 0).lastUpdateTime}-$MODEL")
        if (model.exists()) return model
        context.filesDir.listFiles { file -> file.name.endsWith(MODEL) }.orEmpty().forEach(File::delete)
        val part = File(context.filesDir, "$MODEL.part")
        context.assets.open(MODEL).use { from -> part.outputStream().use(from::copyTo) }
        check(part.renameTo(model)) { "The language model could not be put in place" }
        return model
    }
}
