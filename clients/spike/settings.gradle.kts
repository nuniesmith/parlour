pluginManagement { repositories { gradlePluginPortal(); mavenCentral(); google() } }
dependencyResolutionManagement { repositories { mavenCentral(); google() } }
rootProject.name = "ParlourSpike"
if (System.getenv("ANDROID_HOME") != null) {
    include(":android", ":phone")
    project(":phone").projectDir = file("../android")
}
