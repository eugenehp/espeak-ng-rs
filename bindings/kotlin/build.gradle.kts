// Kotlin extensions over the Java binding (../java): properties for the
// speech parameters, a Flow for streaming, and string-indexed word events.
plugins {
    kotlin("jvm") version "2.4.0"
    `maven-publish`
}

group = "io.github.eugenehp"
version = "0.4.0"

repositories { mavenCentral() }

dependencies {
    api("io.github.eugenehp:espeak-ng:0.4.0")
    api("org.jetbrains.kotlinx:kotlinx-coroutines-core:1.10.2")
    testImplementation(kotlin("test"))
}

kotlin {
    compilerOptions { jvmTarget = org.jetbrains.kotlin.gradle.dsl.JvmTarget.JVM_22 }
}
tasks.withType<JavaCompile>().configureEach { options.release = 22 }

tasks.test {
    useJUnitPlatform()
    jvmArgs("--enable-native-access=ALL-UNNAMED")
    systemProperty("java.library.path", file("../target/release").absolutePath)
    testLogging { events("passed", "failed"); exceptionFormat = org.gradle.api.tasks.testing.logging.TestExceptionFormat.FULL }
}

publishing {
    publications {
        create<MavenPublication>("maven") {
            artifactId = "espeak-ng-kotlin"
            from(components["java"])
        }
    }
}
