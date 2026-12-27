import java.net.URI
import java.nio.ByteBuffer
import java.nio.ByteOrder
import java.security.MessageDigest
import javax.inject.Inject

plugins {
    alias(libs.plugins.android.application) apply false
    alias(libs.plugins.kotlin.jvm) apply false
    alias(libs.plugins.kotlin.serialization) apply false
}

abstract class Fetch : DefaultTask() {
    @get:InputFile
    abstract val list: RegularFileProperty

    @get:OutputDirectory
    abstract val folder: DirectoryProperty

    protected fun fetch(line: String, into: File): File {
        val (name, hash, address) = line.split(" ")
        val file = File(into, name)
        if (file.exists() && hash == digest(file)) return file
        val part = File(file.path + ".part")
        URI(address).toURL().openStream().use { from -> part.outputStream().use(from::copyTo) }
        check(hash == digest(part)) { "$name is not the file ${list.get().asFile.name} names" }
        file.delete()
        check(part.renameTo(file)) { "$name could not be put in place" }
        return file
    }

    private fun digest(file: File): String {
        val hash = MessageDigest.getInstance("SHA-256")
        file.inputStream().use { from ->
            val block = ByteArray(1 shl 16)
            while (true) {
                val read = from.read(block)
                if (read < 0) break
                hash.update(block, 0, read)
            }
        }
        return hash.digest().joinToString("") { "%02x".format(it) }
    }
}

abstract class FetchModels : Fetch() {
    @TaskAction
    fun fetch() = list.get().asFile.readLines().filter(String::isNotBlank).forEach { fetch(it, folder.get().asFile) }
}

abstract class FetchEngine : Fetch() {
    @get:Inject
    abstract val archives: ArchiveOperations

    @TaskAction
    fun fetch() {
        val packed = fetch(list.get().asFile.readText().trim(), temporaryDir)
        val into = folder.dir("arm64-v8a").get().asFile.apply { deleteRecursively() }.apply { mkdirs() }
        archives.tarTree(packed).files.filter { it.name == PROGRAM || it.name.startsWith("libggml") && "rpc" !in it.name || it.name in needed }.forEach {
            File(into, if (it.name == PROGRAM) "lib$PROGRAM.so" else it.name).writeBytes(withoutDebugging(it.readBytes()))
        }
        packed.delete()
    }

    private fun withoutDebugging(elf: ByteArray): ByteArray {
        val from = ByteBuffer.wrap(elf).order(ByteOrder.LITTLE_ENDIAN)
        val names = from.getShort(NAMES_AT).toInt()
        val sections = List(from.getShort(SECTIONS_AT).toInt()) { from.getLong(TABLE_AT).toInt() + it * SECTION }
        val loaded = sections.withIndex().filter { (index, at) -> index == 0 || from.getLong(at + 8) and LOADED != 0L }
        check(loaded.last().index == loaded.size - 1) { "What is loaded is not in one piece" }
        val end = loaded.maxOf { (_, at) -> from.getLong(at + 24) + if (from.getInt(at + 4) == EMPTY) 0 else from.getLong(at + 32) }.toInt()
        val spelled = from.getLong(sections[names] + 32).toInt()
        val table = (end + spelled + 7) / 8 * 8
        val to = ByteBuffer.allocate(table + (loaded.size + 1) * SECTION).order(ByteOrder.LITTLE_ENDIAN)
        to.put(elf, 0, end).put(elf, from.getLong(sections[names] + 24).toInt(), spelled)
        loaded.forEachIndexed { index, (_, at) -> to.position(table + index * SECTION).put(elf, at, SECTION) }
        to.position(table + loaded.size * SECTION).put(elf, sections[names], SECTION)
        to.putLong(table + loaded.size * SECTION + 24, end.toLong())
        to.putLong(TABLE_AT, table.toLong()).putShort(SECTIONS_AT, (loaded.size + 1).toShort()).putShort(NAMES_AT, loaded.size.toShort())
        return to.array()
    }

    private companion object {
        const val PROGRAM = "llama-server"
        const val TABLE_AT = 0x28
        const val SECTIONS_AT = 0x3c
        const val NAMES_AT = 0x3e
        const val SECTION = 64
        const val LOADED = 2L
        const val EMPTY = 8
        val needed = setOf("libllama.so", "libllama-common.so", "libmtmd.so", "libllama-server-impl.so")
    }
}

tasks.register<FetchModels>("fetchModels") {
    list = layout.projectDirectory.file("models.txt")
    folder = layout.projectDirectory.dir("models")
}

tasks.register<FetchEngine>("fetchEngine") {
    list = layout.projectDirectory.file("engine.txt")
    folder = layout.projectDirectory.dir("engine")
}
