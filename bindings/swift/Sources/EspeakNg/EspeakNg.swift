// eSpeak NG text-to-speech in pure Rust (espeak-ng-rs), through its C ABI.
//
//     let tts = try EspeakNg(voice: "en")
//     let ipa = try tts.textToPhonemes("hello world")   // "həlˈəʊ wˈɜːld"
//     let pcm = try tts.synth("Hello world.")           // [Int16] at tts.sampleRate

import CEspeakNgRs
import Foundation

/// A failed call: the library's status code and message.
public struct EspeakError: Error, CustomStringConvertible {
    public let status: Int
    public let message: String
    public var description: String { "espeak-ng: \(message)" }

    static func last(_ status: EspeakRsStatus = ESPEAK_RS_STATUS_OTHER) -> EspeakError {
        EspeakError(status: Int(status.rawValue), message: String(cString: espeak_rs_last_error()))
    }
}

/// Speech parameters, numbered as C eSpeak NG's `espeak_PARAMETER`.
public enum Parameter: Int32, Sendable {
    /// Words per minute, 80–450 (default 175).
    case rate = 1
    /// 0–200 (default 100).
    case volume = 2
    /// 0–100 (default 50).
    case pitch = 3
    /// Pitch range, 0–100 (default 50).
    case range = 4
    case punctuation = 5
    case capitals = 6
    /// Pause between words, in units of 10 ms.
    case wordGap = 7
}

/// One spoken word: its byte span in the UTF-8 text and where it falls in the audio.
public struct WordEvent: Sendable, Equatable {
    public let index: UInt32
    public let byteOffset: Int
    public let byteLength: Int
    public let startSample: Int
    public let endSample: Int
    public let startMs: UInt32
    public let endMs: UInt32

    /// The word, cut out of the text it was spoken from.
    public func text(in text: String) -> String {
        let utf8 = Array(text.utf8)
        return String(decoding: utf8[byteOffset..<(byteOffset + byteLength)], as: UTF8.self)
    }
}

/// One installed voice.
public struct Voice: Sendable {
    /// e.g. `English (America)`.
    public let name: String
    /// e.g. `en-us`: pass to ``EspeakNg/init(voice:dataDir:)``.
    public let language: String
    /// e.g. `gmw/en-US`.
    public let identifier: String
    /// `"M"`, `"F"` or nil.
    public let gender: Character?
    public let age: Int?
}

private func check(_ status: EspeakRsStatus) throws {
    if status != ESPEAK_RS_STATUS_OK { throw EspeakError.last(status) }
}

/// A text-to-speech engine: a voice, its parameters and its data. Calls on one
/// engine are serialised; use one per thread for parallelism.
public final class EspeakNg: @unchecked Sendable {
    private let engine: OpaquePointer
    private let lock = NSLock()

    /// The library version.
    public static var version: String { String(cString: espeak_rs_version()) }

    /// Whether every language's data is built in.
    public static var hasBundledData: Bool { espeak_rs_has_bundled_data() != 0 }

    /// Serve `data` as the data file at `path`, from memory, ahead of the disk.
    public static func addDataFile(path: String, data: Data) throws {
        try data.withUnsafeBytes { buf in
            try check(espeak_rs_add_data_file(path, buf.bindMemory(to: UInt8.self).baseAddress, buf.count))
        }
    }

    /// An engine for `voice` (`en`, `en-us`, `de`, `en+f3`, …). A nil `dataDir`
    /// means the bundled data.
    public init(voice: String = "en", dataDir: String? = nil) throws {
        guard let e = espeak_rs_engine_new(voice, dataDir) else { throw EspeakError.last() }
        engine = e
    }

    deinit { espeak_rs_engine_free(engine) }

    private func locked<T>(_ body: () throws -> T) rethrows -> T {
        lock.lock()
        defer { lock.unlock() }
        return try body()
    }

    /// Any speech parameter.
    public subscript(parameter: Parameter) -> Int {
        get { locked { Int(espeak_rs_get_parameter(engine, parameter.rawValue)) } }
        set { locked { _ = espeak_rs_set_parameter(engine, parameter.rawValue, Int32(newValue)) } }
    }

    public var rate: Int { get { self[.rate] } set { self[.rate] = newValue } }
    public var pitch: Int { get { self[.pitch] } set { self[.pitch] = newValue } }
    public var volume: Int { get { self[.volume] } set { self[.volume] = newValue } }
    public var range: Int { get { self[.range] } set { self[.range] = newValue } }

    /// Apply a voice preset — `default` (eSpeak NG's own voice), `natural`,
    /// `clear`, `warm` or `female`: a variant, rate, intonation and word gap.
    public func setPreset(_ name: String) throws {
        try locked { try check(espeak_rs_set_preset(engine, name)) }
    }

    /// The sample rate of the audio, in Hz.
    public var sampleRate: Int { locked { Int(espeak_rs_sample_rate(engine)) } }

    /// Switch to another voice.
    public func setVoice(_ voice: String) throws {
        try locked { try check(espeak_rs_set_voice(engine, voice)) }
    }

    /// The IPA transcription of `text`.
    public func textToPhonemes(_ text: String) throws -> String {
        try locked {
            guard let p = espeak_rs_text_to_phonemes(engine, text) else { throw EspeakError.last() }
            defer { espeak_rs_string_free(p) }
            return String(cString: p)
        }
    }

    /// `text` as 16-bit mono PCM at ``sampleRate``.
    public func synth(_ text: String) throws -> [Int16] {
        try locked {
            var samples: UnsafeMutablePointer<Int16>?
            var len = 0
            try check(espeak_rs_synth(engine, text, &samples, &len, nil))
            defer { espeak_rs_samples_free(samples, len) }
            return Array(UnsafeBufferPointer(start: samples, count: len))
        }
    }

    /// ``synth(_:)`` plus one ``WordEvent`` per spoken word.
    public func synthWithWordEvents(_ text: String) throws -> (samples: [Int16], words: [WordEvent]) {
        try locked {
            var samples: UnsafeMutablePointer<Int16>?
            var len = 0
            var events: UnsafeMutablePointer<EspeakRsWordEvent>?
            var n = 0
            try check(espeak_rs_synth_with_word_events(engine, text, &samples, &len, nil, &events, &n))
            defer {
                espeak_rs_samples_free(samples, len)
                espeak_rs_word_events_free(events, n)
            }
            let words = UnsafeBufferPointer(start: events, count: n).map {
                WordEvent(index: $0.index, byteOffset: $0.byte_offset, byteLength: $0.byte_len,
                          startSample: $0.start_sample, endSample: $0.end_sample,
                          startMs: $0.start_ms, endMs: $0.end_ms)
            }
            return (Array(UnsafeBufferPointer(start: samples, count: len)), words)
        }
    }

    private final class StreamBox {
        let onChunk: ([Int16], Bool) throws -> Bool
        var error: Error?
        init(_ f: @escaping ([Int16], Bool) throws -> Bool) { onChunk = f }
    }

    /// Calls `onChunk` with each chunk of audio as soon as it is rendered; the
    /// chunks add up to ``synth(_:)``. Return `true` to stop early. Returns
    /// `false` if stopped. An error thrown by `onChunk` is rethrown; it must not
    /// use this engine.
    @discardableResult
    public func synthStreaming(_ text: String, onChunk: @escaping ([Int16], Bool) throws -> Bool) throws -> Bool {
        let box = StreamBox(onChunk)
        let user = Unmanaged.passUnretained(box).toOpaque()
        let status: EspeakRsStatus = withExtendedLifetime(box) {
            locked {
                espeak_rs_synth_streaming(engine, text, { samples, len, isFinal, user in
                    let box = Unmanaged<StreamBox>.fromOpaque(user!).takeUnretainedValue()
                    do {
                        return try box.onChunk(Array(UnsafeBufferPointer(start: samples, count: len)), isFinal != 0) ? 1 : 0
                    } catch {
                        box.error = error
                        return 1
                    }
                }, user)
            }
        }
        if let error = box.error { throw error }
        if status == ESPEAK_RS_STATUS_STOPPED { return false }
        try check(status)
        return true
    }

    /// The voices under `dataDir` (nil for the bundled data).
    public static func listVoices(dataDir: String? = nil) throws -> [Voice] {
        var list: UnsafeMutablePointer<EspeakRsVoice>?
        var n = 0
        try check(espeak_rs_list_voices(dataDir, &list, &n))
        defer { espeak_rs_voices_free(list, n) }
        return UnsafeBufferPointer(start: list, count: n).map {
            Voice(name: String(cString: $0.name), language: String(cString: $0.language),
                  identifier: String(cString: $0.identifier),
                  gender: $0.gender == 0 ? nil : Character(UnicodeScalar(UInt8(bitPattern: $0.gender))),
                  age: $0.age == 0 ? nil : Int($0.age))
        }
    }
}
