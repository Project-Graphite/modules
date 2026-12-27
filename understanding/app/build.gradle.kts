plugins {
    alias(libs.plugins.android.application)
    alias(libs.plugins.kotlin.serialization)
}

val keystorePath: String? = System.getenv("ANDROID_KEYSTORE_PATH")?.takeIf { it.isNotBlank() }

android {
    namespace = "com.projectgraphite.understanding.app"
    compileSdk {
        version = release(37) { minorApiLevel = 1 }
    }

    defaultConfig {
        applicationId = "com.projectgraphite.understanding"
        minSdk = 28
        targetSdk = 37
        versionCode = 1_000
        versionName = "0.1.0"
        ndk { abiFilters += "arm64-v8a" }
    }

    signingConfigs {
        if (keystorePath != null) {
            create("release") {
                storeFile = file(keystorePath)
                storePassword = System.getenv("ANDROID_KEYSTORE_PASSWORD")
                keyAlias = System.getenv("ANDROID_KEY_ALIAS")
                keyPassword = System.getenv("ANDROID_KEY_PASSWORD")
            }
        }
    }

    buildTypes {
        release {
            isMinifyEnabled = true
            isShrinkResources = true
            proguardFiles(getDefaultProguardFile("proguard-android-optimize.txt"), "proguard-rules.pro")
            signingConfig = signingConfigs.findByName(if (hasProperty("debugKey")) "debug" else "release")
        }
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }

    sourceSets["main"].assets.srcDir(rootProject.layout.projectDirectory.dir("models"))
    sourceSets["main"].jniLibs.srcDir(rootProject.layout.projectDirectory.dir("engine"))

    androidResources {
        noCompress += listOf("onnx", "gguf")
    }

    packaging {
        jniLibs.useLegacyPackaging = true
    }
}

tasks.named("preBuild") { dependsOn(":fetchModels", ":fetchEngine") }

dependencies {
    implementation(project(":core"))
    implementation(libs.onnxruntime.android)
    testImplementation(libs.junit)
}
