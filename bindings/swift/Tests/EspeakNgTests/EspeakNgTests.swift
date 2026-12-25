import XCTest
@testable import EspeakNg

final class EspeakNgTests: XCTestCase {
    func testVersion() {
        XCTAssertEqual(EspeakNg.version, "0.4.0")
        XCTAssertTrue(EspeakNg.hasBundledData)
    }

    func testPhonemes() throws {
        let tts = try EspeakNg(voice: "en")
        XCTAssertEqual(try tts.textToPhonemes("hello world"), "həlˈəʊ wˈɜːld")
        try tts.setVoice("de")
        XCTAssertEqual(try tts.textToPhonemes("schön"), "ʃˈøːn")
    }

    func testParameters() throws {
        let tts = try EspeakNg()
        tts.rate = 220
        tts.pitch = 60
        XCTAssertEqual([tts.rate, tts.pitch, tts.volume], [220, 60, 100])
    }

    func testSynthAndStreaming() throws {
        let tts = try EspeakNg()
        let text = "One. Two, three. Four?"
        let pcm = try tts.synth(text)
        XCTAssertEqual(tts.sampleRate, 22050)
        XCTAssertGreaterThan(pcm.count, 5000)
        var streamed: [Int16] = []
        var chunks = 0
        XCTAssertTrue(try tts.synthStreaming(text) { c, _ in streamed += c; chunks += 1; return false })
        XCTAssertGreaterThan(chunks, 1)
        XCTAssertEqual(streamed, pcm)
        XCTAssertFalse(try tts.synthStreaming(text) { _, _ in true })
        struct Boom: Error {}
        XCTAssertThrowsError(try tts.synthStreaming(text) { _, _ in throw Boom() }) { XCTAssertTrue($0 is Boom) }
    }

    func testWordEvents() throws {
        let text = "Schöne Grüße aus Köln."
        let (_, words) = try EspeakNg(voice: "de").synthWithWordEvents(text)
        XCTAssertEqual(words.map { $0.text(in: text) }, ["Schöne", "Grüße", "aus", "Köln"])
    }

    func testPresets() throws {
        let tts = try EspeakNg()
        let plain = try tts.synth("Hello world.")
        try tts.setPreset("natural")
        XCTAssertEqual(tts.rate, 165)
        XCTAssertNotEqual(try tts.synth("Hello world."), plain)
        XCTAssertThrowsError(try tts.setPreset("robot"))
        try tts.setPreset("default")
        XCTAssertEqual(try tts.synth("Hello world."), plain)
    }

    func testVoicesAndErrors() throws {
        let voices = try EspeakNg.listVoices()
        XCTAssertGreaterThan(voices.count, 100)
        XCTAssertTrue(voices.contains { $0.language == "en-us" })
        XCTAssertThrowsError(try EspeakNg(voice: "en", dataDir: "/no/such/dir")) { error in
            XCTAssertTrue((error as? EspeakError)?.message.contains("/no/such/dir") ?? false)
        }
    }
}
