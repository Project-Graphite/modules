import java.net.URI
import java.security.MessageDigest

plugins {
    alias(libs.plugins.android.application) apply false
    alias(libs.plugins.kotlin.jvm) apply false
    alias(libs.plugins.kotlin.serialization) apply false
}

abstract class FetchModels : DefaultTask() {
    @get:InputFile
    abstract val list: RegularFileProperty

    @get:OutputDirectory
    abstract val folder: DirectoryProperty

    @TaskAction
    fun fetch() {
        list.get().asFile.readLines().filter(String::isNotBlank).forEach { line ->
            val (name, hash, address) = line.split(" ")
            val file = folder.file(name).get().asFile
            if (file.exists() && hash == digest(file)) return@forEach
            val part = File(file.path + ".part")
            URI(address).toURL().openStream().use { from -> part.outputStream().use(from::copyTo) }
            check(hash == digest(part)) { "$name is not the file models.txt names" }
            file.delete()
            check(part.renameTo(file)) { "$name could not be put in place" }
        }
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

tasks.register<FetchModels>("fetchModels") {
    list = layout.projectDirectory.file("models.txt")
    folder = layout.projectDirectory.dir("models")
}
