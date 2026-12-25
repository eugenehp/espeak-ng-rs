// Java bindings for espeak-ng-rs through its C ABI, with the Foreign Function
// & Memory API (Java 22+): no JNI, no native glue to compile.
//
// The tests load libespeak_ng_rs from ../target/release (build it with
// `cargo build --release -p espeak-ng-ffi` in bindings/); applications point
// the `espeakng.library` system property at their copy, or put it on
// java.library.path.
plugins {
    `java-library`
    `maven-publish`
}

group = "io.github.eugenehp"
version = "0.4.0"

java {
    withSourcesJar()
    withJavadocJar()
}

// Java 22 bytecode and API (the FFM API is final from 22), from any newer JDK.
tasks.withType<JavaCompile>().configureEach { options.release = 22 }

repositories { mavenCentral() }

dependencies {
    testImplementation(platform("org.junit:junit-bom:5.13.4"))
    testImplementation("org.junit.jupiter:junit-jupiter")
    testRuntimeOnly("org.junit.platform:junit-platform-launcher")
}

tasks.jar {
    manifest { attributes("Enable-Native-Access" to "ALL-UNNAMED") }
}

tasks.test {
    useJUnitPlatform()
    jvmArgs("--enable-native-access=ALL-UNNAMED")
    systemProperty("java.library.path", file("../target/release").absolutePath)
    testLogging { events("passed", "failed"); exceptionFormat = org.gradle.api.tasks.testing.logging.TestExceptionFormat.FULL }
}

publishing {
    publications {
        create<MavenPublication>("maven") {
            artifactId = "espeak-ng"
            from(components["java"])
            pom {
                name = "espeak-ng"
                description = "eSpeak NG text-to-speech in pure Rust: text to IPA and 16-bit PCM"
                url = "https://github.com/eugenehp/espeak-ng-rs"
                licenses {
                    license { name = "MIT"; url = "https://opensource.org/license/mit" }
                    license { name = "Apache-2.0"; url = "https://www.apache.org/licenses/LICENSE-2.0" }
                }
            }
        }
    }
}
