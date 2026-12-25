plugins {
    id("com.android.application") version "8.9.2" apply false
    kotlin("multiplatform") version "2.1.21"
    kotlin("plugin.compose") version "2.1.21"
    kotlin("plugin.serialization") version "2.1.21"
    id("org.jetbrains.compose") version "1.8.2"
    id("org.openapi.generator") version "7.13.0"
}

openApiGenerate {
    generatorName.set("kotlin")
    inputSpec.set(file("../../docs/mobile-api.yaml").absolutePath)
    outputDir.set(layout.buildDirectory.dir("api").get().asFile.absolutePath)
    modelPackage.set("parlour.api")
    library.set("multiplatform")
    globalProperties.set(mapOf("models" to "", "modelDocs" to "false", "modelTests" to "false"))
    configOptions.set(mapOf("dateLibrary" to "string", "sourceFolder" to "src/commonMain/kotlin"))
}

kotlin {
    jvm()
    if (System.getProperty("os.name").startsWith("Mac")) {
        listOf(iosArm64(), iosSimulatorArm64()).forEach {
            it.binaries.framework { baseName = "ParlourSpike"; isStatic = true }
        }
    }
    sourceSets {
        commonMain {
            kotlin.srcDir(tasks.openApiGenerate.map { file("${it.outputDir.get()}/src/commonMain/kotlin") })
            dependencies {
                implementation(compose.material3)
                // Compose 1.8.2's own.
                implementation("org.jetbrains.androidx.lifecycle:lifecycle-runtime-compose:2.8.4")
                implementation("org.jetbrains.kotlinx:kotlinx-serialization-json:1.8.1")
                // The last release for Kotlin 2.1.
                implementation("fr.acinq.secp256k1:secp256k1-kmp:0.19.0")
            }
        }
        jvmMain.dependencies { implementation("fr.acinq.secp256k1:secp256k1-kmp-jni-jvm:0.19.0") }
        commonTest.dependencies {
            implementation(kotlin("test"))
            implementation("org.jetbrains.kotlinx:kotlinx-coroutines-test:1.10.2")
        }
    }
}
