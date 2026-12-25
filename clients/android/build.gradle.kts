plugins {
    id("com.android.application")
    kotlin("android")
    kotlin("plugin.compose")
    kotlin("plugin.serialization")
}

kotlin { compilerOptions.jvmTarget.set(org.jetbrains.kotlin.gradle.dsl.JvmTarget.JVM_17) }
android {
    namespace = "org.parlour.phone"
    testOptions.unitTests.isIncludeAndroidResources = true
    testOptions.unitTests.all {
        it.systemProperty("robolectric.dependency.repo.url", "https://repo.maven.apache.org/maven2")
        // The screens drawn in tests outgrow the default 512 MB.
        it.maxHeapSize = "1g"
    }
    compileSdk = 35
    buildFeatures.buildConfig = true
    flavorDimensions += "device"
    productFlavors {
        create("mobile") {
            dimension = "device"
            manifestPlaceholders["launcher"] = "LAUNCHER"
        }
        create("tv") {
            dimension = "device"
            applicationIdSuffix = ".tv"
            manifestPlaceholders["launcher"] = "LEANBACK_LAUNCHER"
        }
    }
    defaultConfig { minSdk = 26; targetSdk = 35; versionCode = 1; versionName = "0.1" }
    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
    sourceSets["main"].java.srcDirs("../spike/src/commonMain/kotlin", "../spike/build/api/src/commonMain/kotlin")
}
tasks.named("preBuild") { dependsOn(":openApiGenerate") }
configurations.matching { it.name.endsWith("DebugRuntimeClasspath") || it.name.endsWith("ReleaseRuntimeClasspath") }
    .configureEach { resolutionStrategy.activateDependencyLocking() }
dependencies {
    "tvImplementation"("androidx.tv:tv-material:1.0.0")
    testImplementation("org.robolectric:robolectric:4.14.1")
    testImplementation("androidx.compose.ui:ui-test-junit4:1.7.8")
    debugImplementation("androidx.compose.ui:ui-test-manifest:1.7.8")
    implementation("androidx.activity:activity-compose:1.10.1")
    implementation("androidx.compose.material3:material3:1.3.2")
    implementation("androidx.lifecycle:lifecycle-runtime-compose:2.8.7")
    implementation("androidx.security:security-crypto:1.1.0")
    implementation("androidx.media3:media3-exoplayer:1.6.1")
    implementation("androidx.media3:media3-exoplayer-hls:1.6.1")
    implementation("androidx.media3:media3-ui:1.6.1")
    implementation("androidx.media3:media3-session:1.6.1")
    implementation("org.jetbrains.kotlinx:kotlinx-serialization-json:1.8.1")
    implementation("com.squareup.okhttp3:okhttp:4.12.0")
    implementation("fr.acinq.secp256k1:secp256k1-kmp-jni-android:0.19.0")
    testImplementation("fr.acinq.secp256k1:secp256k1-kmp-jni-jvm:0.19.0")
}
