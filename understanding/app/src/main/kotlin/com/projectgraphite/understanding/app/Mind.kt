package com.projectgraphite.understanding.app

import android.content.Context
import android.graphics.BitmapFactory
import android.os.SystemClock
import com.projectgraphite.understanding.Answer
import com.projectgraphite.understanding.Commands
import com.projectgraphite.understanding.KnownCommands
import com.projectgraphite.understanding.KnownQuestions
import com.projectgraphite.understanding.KnownSkills
import com.projectgraphite.understanding.Meaning
import com.projectgraphite.understanding.Picture
import com.projectgraphite.understanding.Request as Asked
import com.projectgraphite.understanding.Scenes
import com.projectgraphite.understanding.Sentences
import com.projectgraphite.understanding.Shown
import com.projectgraphite.understanding.Skills
import com.projectgraphite.understanding.Thing
import com.projectgraphite.understanding.Things
import com.projectgraphite.understanding.Understood
import java.io.DataInputStream
import java.io.DataOutputStream
import java.io.File
import java.io.FileInputStream
import java.nio.ByteBuffer
import java.nio.channels.FileChannel
import java.security.MessageDigest
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.Executors
import java.util.concurrent.TimeUnit
import kotlinx.serialization.Serializable
import kotlinx.serialization.json.Json

private const val THREADS = 4
private const val REST_MS = 5 * 60_000L
private const val LARGEST_SIDE = 1280

typealias Questions = Map<String, Map<String, List<String>>>

@Serializable
data class Lesson(val stamp: String, val ready: Boolean)

@Serializable
data class QuestionsState(val stamp: String, val shown: Map<String, Map<String, Int>>)

@Serializable
data class State(
    val version: Long,
    val commands: Map<String, Lesson>,
    val questions: Map<String, QuestionsState>,
    val skills: Map<String, Lesson>,
)

@Serializable
data class Look(val things: List<Thing>, val answers: Map<String, Answer> = emptyMap())

class Mind(private val context: Context, private val version: Long) : AutoCloseable {
    private val commandFolder = File(context.filesDir, "commands").apply { mkdirs() }
    private val questionFolder = File(context.filesDir, "questions").apply { mkdirs() }
    private val skillFolder = File(context.filesDir, "skills").apply { mkdirs() }
    private val sentences = Sentences(model("words.onnx"), lines("words.txt").asSequence(), THREADS)
    private val lessons = ConcurrentHashMap<String, Lesson>()
    private val commands = ConcurrentHashMap<String, KnownCommands>()
    private val questions = ConcurrentHashMap<String, KnownQuestions>()
    private val skillLessons = ConcurrentHashMap<String, Lesson>()
    private val skills = ConcurrentHashMap<String, KnownSkills>()
    private val language = Language(context)
    private val teacher = Executors.newSingleThreadExecutor()
    private val eyes = Any()
    private val clock = Executors.newSingleThreadScheduledExecutor()
    private var things: Things? = null
    private var scenes: Scenes? = null
    private var looked = 0L

    init {
        commandFolder.listFiles { file -> file.extension == "json" }.orEmpty().forEach { teach(it.nameWithoutExtension, it.readBytes()) }
        skillFolder.listFiles { file -> file.extension == "json" }.orEmpty().forEach { teachSkills(it.nameWithoutExtension, it.readBytes()) }
        clock.scheduleWithFixedDelay(::rest, 1, 1, TimeUnit.MINUTES)
    }

    fun state() = State(
        version,
        lessons.toMap(),
        questionFolder.listFiles { file -> file.extension == "json" }.orEmpty().associate { file ->
            val shown = shown(file.nameWithoutExtension)
            file.nameWithoutExtension to QuestionsState(
                stamp(file.readBytes()),
                shown.groupBy(Shown::question).mapValues { (_, pictures) -> pictures.groupingBy(Shown::answer).eachCount() },
            )
        },
        skillLessons.toMap(),
    )

    fun lesson(name: String) = lessons[name]

    fun teach(name: String, spec: ByteArray): Lesson {
        val stamp = stamp(spec)
        lessons[name]?.takeIf { it.stamp == stamp }?.let { return it }
        val asked = Json.decodeFromString<Commands>(spec.decodeToString())
        require(asked.commands.isNotEmpty() && asked.commands.values.none(List<String>::isEmpty)) { "Every command must have at least one example" }
        val known = File(commandFolder, "$name.$version-$stamp")
        if (known.exists()) {
            commands[name] = known.inputStream().buffered().use { sentences.load(DataInputStream(it)) }
            return Lesson(stamp, true).also { lessons[name] = it }
        }
        val lesson = Lesson(stamp, false)
        lessons[name] = lesson
        File(commandFolder, "$name.json").writeBytes(spec)
        teacher.execute {
            val learned = sentences.learn(asked)
            if (lessons[name]?.stamp != stamp) return@execute
            val part = File(commandFolder, "$name.part")
            part.outputStream().buffered().use { learned.save(DataOutputStream(it)) }
            commandFolder.listFiles { file -> file.nameWithoutExtension == name && file.extension != "json" && file != part }.orEmpty().forEach(File::delete)
            part.renameTo(known)
            commands[name] = learned
            lessons[name] = lesson.copy(ready = true)
        }
        return lesson
    }

    fun understand(name: String, text: String): Meaning? = commands[name]?.understand(text)

    fun forgetCommands(name: String) {
        lessons.remove(name)
        commands.remove(name)
        commandFolder.listFiles { file -> file.nameWithoutExtension == name }.orEmpty().forEach(File::delete)
    }

    fun skillLesson(name: String) = skillLessons[name]

    fun teachSkills(name: String, spec: ByteArray): Lesson {
        val stamp = stamp(spec)
        skillLessons[name]?.takeIf { it.stamp == stamp }?.let { return it }
        val asked = Json.decodeFromString<Skills>(spec.decodeToString())
        require(asked.skills.isNotEmpty()) { "At least one skill is required" }
        val lesson = Lesson(stamp, false)
        skillLessons[name] = lesson
        File(skillFolder, "$name.json").writeBytes(spec)
        teacher.execute {
            val known = File(skillFolder, "$name.$version")
            val learned = sentences.prepare(asked, if (known.exists()) DataInputStream(known.inputStream().buffered()).use(KnownSkills::load) else emptyMap())
            if (skillLessons[name]?.stamp != stamp) return@execute
            val part = File(skillFolder, "$name.part")
            DataOutputStream(part.outputStream().buffered()).use(learned::save)
            skillFolder.listFiles { file -> file.nameWithoutExtension == name && file.extension != "json" && file != part }.orEmpty().forEach(File::delete)
            part.renameTo(known)
            skills[name] = learned
            skillLessons[name] = lesson.copy(ready = true)
        }
        return lesson
    }

    fun understand(name: String, asked: Asked): Understood? = skills[name]?.understand(asked, language)

    fun wake() = language.wake()

    fun forgetSkills(name: String) {
        skillLessons.remove(name)
        skills.remove(name)
        skillFolder.listFiles { file -> file.nameWithoutExtension == name }.orEmpty().forEach(File::delete)
    }

    fun ask(name: String, spec: ByteArray) {
        val asked = Json.decodeFromString<Questions>(spec.decodeToString())
        require(asked.isNotEmpty() && asked.values.none { it.size < 2 }) { "Every question must have at least two answers" }
        synchronized(eyes) {
            File(questionFolder, "$name.json").writeBytes(spec)
            questions.remove(name)
        }
    }

    fun asked(name: String) = synchronized(eyes) { File(questionFolder, "$name.json").takeIf(File::exists)?.readText() }

    fun forgetQuestions(name: String) = synchronized(eyes) {
        questions.remove(name)
        questionFolder.listFiles { file -> file.nameWithoutExtension == name }.orEmpty().forEach(File::delete)
    }

    fun forgetShown(name: String, question: String, answer: String) = synchronized(eyes) {
        keep(name, shown(name).filterNot { it.question == question && it.answer == answer })
    }

    fun show(name: String, question: String, answer: String, picture: ByteArray) = synchronized(eyes) {
        val spec = File(questionFolder, "$name.json").takeIf(File::exists) ?: return@synchronized false
        if (Json.decodeFromString<Questions>(spec.readText())[question]?.containsKey(answer) != true) return@synchronized false
        keep(name, shown(name) + Shown(question, answer, scenes().view(open(picture))))
        true
    }

    fun look(name: String?, bytes: ByteArray): Look = synchronized(eyes) {
        val picture = open(bytes)
        looked = SystemClock.elapsedRealtime()
        val things = (things ?: Things(model("things.onnx"), THREADS).also { things = it }).find(picture)
        val known = name?.let { questions[it] ?: learn(it) } ?: return@synchronized Look(things)
        Look(things, known.answer(scenes().view(picture)))
    }

    override fun close() {
        clock.shutdownNow()
        teacher.shutdownNow()
        teacher.awaitTermination(5, TimeUnit.SECONDS)
        synchronized(eyes, ::shut)
        language.close()
        sentences.close()
    }

    private fun learn(name: String): KnownQuestions? {
        val spec = File(questionFolder, "$name.json").takeIf(File::exists) ?: return null
        return scenes().learn(Json.decodeFromString<Questions>(spec.readText()), shown(name)).also { questions[name] = it }
    }

    private fun scenes(): Scenes {
        looked = SystemClock.elapsedRealtime()
        return scenes ?: Scenes(
            model("scenes.onnx"),
            Json.decodeFromString(context.assets.open("scenes-vocab.json").bufferedReader().use { it.readText() }),
            lines("scenes-merges.txt").asSequence(),
            THREADS,
        ).also { scenes = it }
    }

    private fun rest() {
        language.rest(REST_MS)
        synchronized(eyes) { if (SystemClock.elapsedRealtime() - looked > REST_MS) shut() }
    }

    private fun shut() {
        things?.close()
        scenes?.close()
        things = null
        scenes = null
    }

    private fun shown(name: String): List<Shown> {
        val file = File(questionFolder, "$name.shown").takeIf(File::exists) ?: return emptyList()
        return DataInputStream(file.inputStream().buffered()).use { from ->
            List(from.readInt()) { Shown(from.readUTF(), from.readUTF(), FloatArray(from.readInt()) { from.readFloat() }) }
        }
    }

    private fun keep(name: String, shown: List<Shown>) {
        DataOutputStream(File(questionFolder, "$name.shown").outputStream().buffered()).use { to ->
            to.writeInt(shown.size)
            for (each in shown) {
                to.writeUTF(each.question)
                to.writeUTF(each.answer)
                to.writeInt(each.view.size)
                each.view.forEach(to::writeFloat)
            }
        }
        questions.remove(name)
    }

    private fun open(bytes: ByteArray): Picture {
        val options = BitmapFactory.Options().apply { inJustDecodeBounds = true }
        BitmapFactory.decodeByteArray(bytes, 0, bytes.size, options)
        options.inSampleSize = generateSequence(1) { it * 2 }.first { maxOf(options.outWidth, options.outHeight) / it <= LARGEST_SIDE }
        options.inJustDecodeBounds = false
        val bitmap = requireNotNull(BitmapFactory.decodeByteArray(bytes, 0, bytes.size, options)) { "Invalid image data" }
        val pixels = IntArray(bitmap.width * bitmap.height)
        bitmap.getPixels(pixels, 0, bitmap.width, 0, 0, bitmap.width, bitmap.height)
        return Picture(bitmap.width, bitmap.height, pixels).also { bitmap.recycle() }
    }

    private fun model(name: String): ByteBuffer = context.assets.openFd(name).use { asset ->
        FileInputStream(asset.fileDescriptor).channel.map(FileChannel.MapMode.READ_ONLY, asset.startOffset, asset.length)
    }

    private fun lines(name: String) = context.assets.open(name).bufferedReader().use { it.readLines() }
}

private fun stamp(bytes: ByteArray) = MessageDigest.getInstance("SHA-256").digest(bytes).joinToString("") { "%02x".format(it) }
