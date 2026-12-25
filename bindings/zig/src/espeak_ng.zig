//! eSpeak NG text-to-speech in pure Rust (espeak-ng-rs), through its C ABI.
//!
//!     var tts = try espeak_ng.Engine.init("en", null);
//!     defer tts.deinit();
//!     const ipa = try tts.textToPhonemes(allocator, "hello world"); // "həlˈəʊ wˈɜːld"
//!     defer allocator.free(ipa);
//!     const pcm = try tts.synth(allocator, "Hello world."); // []i16 at tts.sampleRate()
//!
//! Strings passed in are NUL-terminated UTF-8; results are copied into memory
//! from the caller's allocator. After an `error.Espeak`, `lastError()` has the
//! message.

const std = @import("std");
pub const c = @cImport(@cInclude("espeak_ng_rs.h"));

pub const Error = error{ Espeak, Stopped, OutOfMemory };

/// Speech parameters, numbered as C eSpeak NG's `espeak_PARAMETER`.
pub const Parameter = enum(c_int) {
    /// Words per minute, 80–450 (default 175).
    rate = 1,
    /// 0–200 (default 100).
    volume = 2,
    /// 0–100 (default 50).
    pitch = 3,
    /// Pitch range, 0–100 (default 50).
    range = 4,
    punctuation = 5,
    capitals = 6,
    /// Pause between words, in units of 10 ms.
    word_gap = 7,
};

/// One spoken word: its byte span in the text and where it falls in the audio.
pub const WordEvent = c.EspeakRsWordEvent;

/// One installed voice. Free a list with `freeVoices`.
pub const Voice = struct {
    name: []u8,
    /// e.g. "en-us": pass to `Engine.init`.
    language: []u8,
    identifier: []u8,
    /// 'M', 'F' or 0.
    gender: u8,
    /// 0 when unspecified.
    age: u8,
};

/// The library version.
pub fn version() [:0]const u8 {
    return std.mem.span(c.espeak_rs_version());
}

/// The message of the last failed call on this thread.
pub fn lastError() [:0]const u8 {
    return std.mem.span(c.espeak_rs_last_error());
}

/// Whether every language's data is built in.
pub fn hasBundledData() bool {
    return c.espeak_rs_has_bundled_data() != 0;
}

fn check(status: c.EspeakRsStatus) Error!void {
    if (status == c.ESPEAK_RS_STATUS_STOPPED) return error.Stopped;
    if (status != c.ESPEAK_RS_STATUS_OK) return error.Espeak;
}

/// Serve `data` as the data file at `path`, from memory, ahead of the disk.
pub fn addDataFile(path: [:0]const u8, data: []const u8) Error!void {
    try check(c.espeak_rs_add_data_file(path.ptr, data.ptr, data.len));
}

/// The voices under `data_dir` (null for the bundled data).
pub fn listVoices(allocator: std.mem.Allocator, data_dir: ?[:0]const u8) Error![]Voice {
    var list: [*c]c.EspeakRsVoice = null;
    var n: usize = 0;
    try check(c.espeak_rs_list_voices(if (data_dir) |d| d.ptr else null, &list, &n));
    defer c.espeak_rs_voices_free(list, n);
    const out = try allocator.alloc(Voice, n);
    var done: usize = 0;
    errdefer {
        for (out[0..done]) |v| freeVoice(allocator, v);
        allocator.free(out);
    }
    for (list[0..n], out) |v, *o| {
        const name = try allocator.dupe(u8, std.mem.span(v.name));
        errdefer allocator.free(name);
        const language = try allocator.dupe(u8, std.mem.span(v.language));
        errdefer allocator.free(language);
        o.* = .{
            .name = name,
            .language = language,
            .identifier = try allocator.dupe(u8, std.mem.span(v.identifier)),
            .gender = @bitCast(v.gender),
            .age = v.age,
        };
        done += 1;
    }
    return out;
}

fn freeVoice(allocator: std.mem.Allocator, v: Voice) void {
    allocator.free(v.name);
    allocator.free(v.language);
    allocator.free(v.identifier);
}

/// Free a list from `listVoices`.
pub fn freeVoices(allocator: std.mem.Allocator, voices: []Voice) void {
    for (voices) |v| freeVoice(allocator, v);
    allocator.free(voices);
}

/// A text-to-speech engine: a voice, its parameters and its data. Use one
/// engine from one thread at a time.
pub const Engine = struct {
    ptr: *c.EspeakRsEngine,

    /// An engine for `voice` ("en", "en-us", "de", "en+f3", ...); a null
    /// `data_dir` means the bundled data.
    pub fn init(voice: [:0]const u8, data_dir: ?[:0]const u8) Error!Engine {
        const ptr = c.espeak_rs_engine_new(voice.ptr, if (data_dir) |d| d.ptr else null) orelse
            return error.Espeak;
        return .{ .ptr = ptr };
    }

    pub fn deinit(self: *Engine) void {
        c.espeak_rs_engine_free(self.ptr);
        self.* = undefined;
    }

    /// Switch to another voice.
    pub fn setVoice(self: Engine, voice: [:0]const u8) Error!void {
        try check(c.espeak_rs_set_voice(self.ptr, voice.ptr));
    }

    /// Apply a voice preset — "default" (eSpeak NG's own voice), "natural",
    /// "clear", "warm" or "female": a variant, rate, intonation and word gap.
    pub fn setPreset(self: Engine, name: [:0]const u8) Error!void {
        try check(c.espeak_rs_set_preset(self.ptr, name.ptr));
    }

    pub fn setParameter(self: Engine, p: Parameter, value: c_int) Error!void {
        try check(c.espeak_rs_set_parameter(self.ptr, @intFromEnum(p), value));
    }

    pub fn getParameter(self: Engine, p: Parameter) c_int {
        return c.espeak_rs_get_parameter(self.ptr, @intFromEnum(p));
    }

    /// The sample rate of the audio, in Hz.
    pub fn sampleRate(self: Engine) u32 {
        return c.espeak_rs_sample_rate(self.ptr);
    }

    /// The IPA transcription of `text`, owned by the caller.
    pub fn textToPhonemes(self: Engine, allocator: std.mem.Allocator, text: [:0]const u8) Error![]u8 {
        const p = c.espeak_rs_text_to_phonemes(self.ptr, text.ptr) orelse return error.Espeak;
        defer c.espeak_rs_string_free(p);
        return allocator.dupe(u8, std.mem.span(p));
    }

    /// `text` as 16-bit mono PCM at `sampleRate()`, owned by the caller.
    pub fn synth(self: Engine, allocator: std.mem.Allocator, text: [:0]const u8) Error![]i16 {
        var samples: [*c]i16 = null;
        var len: usize = 0;
        try check(c.espeak_rs_synth(self.ptr, text.ptr, &samples, &len, null));
        defer c.espeak_rs_samples_free(samples, len);
        return allocator.dupe(i16, samples[0..len]);
    }

    /// Audio plus its word timings; free both with `allocator`.
    pub const SynthResult = struct { samples: []i16, words: []WordEvent };

    /// `synth` plus one `WordEvent` per spoken word.
    pub fn synthWithWordEvents(self: Engine, allocator: std.mem.Allocator, text: [:0]const u8) Error!SynthResult {
        var samples: [*c]i16 = null;
        var len: usize = 0;
        var events: [*c]c.EspeakRsWordEvent = null;
        var n: usize = 0;
        try check(c.espeak_rs_synth_with_word_events(self.ptr, text.ptr, &samples, &len, null, &events, &n));
        defer c.espeak_rs_samples_free(samples, len);
        defer c.espeak_rs_word_events_free(events, n);
        const pcm = try allocator.dupe(i16, samples[0..len]);
        errdefer allocator.free(pcm);
        return .{ .samples = pcm, .words = try allocator.dupe(WordEvent, events[0..n]) };
    }

    /// Calls `onChunk(context, chunk, is_final)` with each chunk of audio as
    /// soon as it is rendered (the chunks add up to `synth`); `chunk` is only
    /// valid during the call. Return true to stop early, which makes this
    /// return `error.Stopped`.
    pub fn synthStreaming(
        self: Engine,
        text: [:0]const u8,
        context: anytype,
        comptime onChunk: fn (@TypeOf(context), []const i16, bool) bool,
    ) Error!void {
        const Ctx = @TypeOf(context);
        const Trampoline = struct {
            fn call(samples: [*c]const i16, len: usize, is_final: c_int, user: ?*anyopaque) callconv(.c) c_int {
                const ctx: *const Ctx = @ptrCast(@alignCast(user.?));
                const chunk: []const i16 = if (len == 0) &.{} else samples[0..len];
                return @intFromBool(onChunk(ctx.*, chunk, is_final != 0));
            }
        };
        try check(c.espeak_rs_synth_streaming(self.ptr, text.ptr, Trampoline.call, @ptrCast(@constCast(&context))));
    }
};

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

const testing = std.testing;

test "version" {
    try testing.expectEqualStrings("0.4.0", version());
    try testing.expect(hasBundledData());
}

test "phonemes and parameters" {
    var tts = try Engine.init("en", null);
    defer tts.deinit();
    const ipa = try tts.textToPhonemes(testing.allocator, "hello world");
    defer testing.allocator.free(ipa);
    try testing.expectEqualStrings("həlˈəʊ wˈɜːld", ipa);

    try tts.setParameter(.rate, 220);
    try testing.expectEqual(@as(c_int, 220), tts.getParameter(.rate));

    try tts.setVoice("de");
    const de = try tts.textToPhonemes(testing.allocator, "schön");
    defer testing.allocator.free(de);
    try testing.expectEqualStrings("ʃˈøːn", de);
}

test "synth and streaming" {
    var tts = try Engine.init("en", null);
    defer tts.deinit();
    const text = "One. Two, three. Four?";
    const pcm = try tts.synth(testing.allocator, text);
    defer testing.allocator.free(pcm);
    try testing.expectEqual(@as(u32, 22050), tts.sampleRate());
    try testing.expect(pcm.len > 5000);

    const Collect = struct {
        list: *std.ArrayList(i16),
        chunks: *usize,
        fn on(self: @This(), chunk: []const i16, _: bool) bool {
            self.list.appendSlice(testing.allocator, chunk) catch return true;
            self.chunks.* += 1;
            return false;
        }
    };
    var list: std.ArrayList(i16) = .empty;
    defer list.deinit(testing.allocator);
    var chunks: usize = 0;
    try tts.synthStreaming(text, Collect{ .list = &list, .chunks = &chunks }, Collect.on);
    try testing.expect(chunks > 1);
    try testing.expectEqualSlices(i16, pcm, list.items);

    const stop = struct {
        fn on(_: void, _: []const i16, _: bool) bool {
            return true;
        }
    }.on;
    try testing.expectError(error.Stopped, tts.synthStreaming(text, {}, stop));
}

test "word events" {
    var tts = try Engine.init("de", null);
    defer tts.deinit();
    const text = "Schöne Grüße aus Köln.";
    const r = try tts.synthWithWordEvents(testing.allocator, text);
    defer testing.allocator.free(r.samples);
    defer testing.allocator.free(r.words);
    try testing.expectEqual(@as(usize, 4), r.words.len);
    const last = r.words[3];
    try testing.expectEqualStrings("Köln", text[last.byte_offset..][0..last.byte_len]);
}

test "presets" {
    var tts = try Engine.init("en", null);
    defer tts.deinit();
    const plain = try tts.synth(testing.allocator, "Hello world.");
    defer testing.allocator.free(plain);
    try tts.setPreset("natural");
    try testing.expectEqual(@as(c_int, 165), tts.getParameter(.rate));
    const natural = try tts.synth(testing.allocator, "Hello world.");
    defer testing.allocator.free(natural);
    try testing.expect(!std.mem.eql(i16, plain, natural));
    try testing.expectError(error.Espeak, tts.setPreset("robot"));
    try tts.setPreset("default");
    const back = try tts.synth(testing.allocator, "Hello world.");
    defer testing.allocator.free(back);
    try testing.expectEqualSlices(i16, plain, back);
}

test "voices and errors" {
    const voices = try listVoices(testing.allocator, null);
    defer freeVoices(testing.allocator, voices);
    try testing.expect(voices.len > 100);
    try testing.expectError(error.Espeak, Engine.init("en", "/no/such/dir"));
    try testing.expect(std.mem.indexOf(u8, lastError(), "/no/such/dir") != null);
}
