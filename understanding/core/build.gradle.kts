import org.jetbrains.kotlin.gradle.dsl.JvmTarget

plugins {
    alias(libs.plugins.kotlin.jvm)
    alias(libs.plugins.kotlin.serialization)
}

kotlin {
    compilerOptions {
        jvmTarget = JvmTarget.JVM_17
    }
}

java {
    sourceCompatibility = JavaVersion.VERSION_17
    targetCompatibility = JavaVersion.VERSION_17
}

dependencies {
    compileOnly(libs.onnxruntime)
    api(libs.kotlinx.serialization.json)
    testImplementation(libs.onnxruntime)
    testImplementation(libs.junit)
}

val models = rootProject.layout.projectDirectory.dir("models")

tasks.test {
    dependsOn(":fetchModels")
    systemProperty("models", models.asFile.path)
}

tasks.register<JavaExec>("measure") {
    dependsOn(":fetchModels")
    classpath = sourceSets.test.get().runtimeClasspath
    mainClass = "com.projectgraphite.understanding.MeasureKt"
    systemProperty("models", providers.gradleProperty("models").getOrElse(models.asFile.path))
    args(listOf("commands", "sentences").mapNotNull { providers.gradleProperty(it).orNull })
}

tasks.register<JavaExec>("measureSkills") {
    dependsOn(":fetchModels")
    classpath = sourceSets.test.get().runtimeClasspath
    mainClass = "com.projectgraphite.understanding.MeasureSkillsKt"
    systemProperty("models", providers.gradleProperty("models").getOrElse(models.asFile.path))
    args(listOf("skills", "requests", "answers", "port").mapNotNull { providers.gradleProperty(it).orNull })
}
