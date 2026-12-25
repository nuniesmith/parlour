plugins {
    id("com.android.application")
    kotlin("android")
    kotlin("plugin.compose")
    kotlin("plugin.serialization")
}

kotlin { compilerOptions.jvmTarget.set(org.jetbrains.kotlin.gradle.dsl.JvmTarget.JVM_17) }

android {
    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
    namespace = "org.parlour.spike"
    compileSdk = 35
    defaultConfig { minSdk = 26; targetSdk = 35 }
    sourceSets["main"].java.srcDirs("../src/commonMain/kotlin", "../build/api/src/commonMain/kotlin")
    sourceSets["main"].res.srcDir("build/sample")
}

val sample by tasks.registering(Exec::class) {
    val wav = layout.buildDirectory.file("sample/raw/sample.wav").get().asFile
    outputs.file(wav)
    doFirst { wav.parentFile.mkdirs() }
    commandLine("ffmpeg", "-loglevel", "error", "-y", "-f", "lavfi", "-i", "sine=frequency=440:duration=60",
        "-af", "volume=0.15,tremolo=f=1", wav)
}
tasks.named("preBuild") { dependsOn(":openApiGenerate", sample) }

dependencies {
    implementation("androidx.activity:activity-compose:1.10.1")
    implementation("androidx.compose.material3:material3:1.3.2")
    implementation("androidx.media3:media3-exoplayer:1.6.1")
    implementation("androidx.media3:media3-session:1.6.1")
    implementation("org.jetbrains.kotlinx:kotlinx-serialization-json:1.8.1")
    implementation("fr.acinq.secp256k1:secp256k1-kmp-jni-android:0.19.0")
}
