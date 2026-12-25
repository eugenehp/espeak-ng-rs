// eSpeak NG text-to-speech in pure Rust (espeak-ng-rs), through its C ABI.
//
//     using var tts = new EspeakNg.Engine("en");
//     string ipa = tts.TextToPhonemes("hello world");   // "həlˈəʊ wˈɜːld"
//     short[] pcm = tts.Synth("Hello world.");          // at tts.SampleRate

using System;
using System.Collections.Generic;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using System.Runtime.InteropServices.Marshalling;
using System.Text;

namespace EspeakNg;

/// <summary>Speech parameters, numbered as C eSpeak NG's <c>espeak_PARAMETER</c>.</summary>
public enum Parameter
{
    /// <summary>Words per minute, 80–450 (default 175).</summary>
    Rate = 1,
    /// <summary>0–200 (default 100).</summary>
    Volume = 2,
    /// <summary>0–100 (default 50).</summary>
    Pitch = 3,
    /// <summary>Pitch range, 0–100 (default 50).</summary>
    Range = 4,
    /// <summary>Punctuation announcement.</summary>
    Punctuation = 5,
    /// <summary>Capital-letter announcement.</summary>
    Capitals = 6,
    /// <summary>Pause between words, in units of 10 ms.</summary>
    WordGap = 7,
}

/// <summary>A failed call: the library's status code and message.</summary>
public class EspeakException : Exception
{
    /// <summary>The <c>EspeakRsStatus</c> code.</summary>
    public int Status { get; }

    internal EspeakException(int status, string message) : base(message) => Status = status;
}

/// <summary>One spoken word: its byte span in the UTF-8 text and where it falls in the audio.</summary>
public readonly record struct WordEvent(
    uint Index, int ByteOffset, int ByteLength, int StartSample, int EndSample, uint StartMs, uint EndMs)
{
    /// <summary>The word, cut out of the text it was spoken from.</summary>
    public string TextIn(string text)
    {
        var bytes = Encoding.UTF8.GetBytes(text);
        return Encoding.UTF8.GetString(bytes, ByteOffset, ByteLength);
    }
}

/// <summary>One installed voice.</summary>
public sealed record Voice(string Name, string Language, string Identifier, char? Gender, int? Age);

/// <summary>A text-to-speech engine: a voice, its parameters and its data.
/// Calls on one engine are serialised; use one per thread for parallelism.</summary>
public sealed class Engine : IDisposable
{
    private readonly EngineHandle _handle;
    private readonly object _lock = new();

    /// <summary>An engine for <paramref name="voice"/> (<c>en</c>, <c>en-us</c>, <c>de</c>, <c>en+f3</c>, …).
    /// A null <paramref name="dataDir"/> means the bundled data.</summary>
    public Engine(string voice = "en", string? dataDir = null)
    {
        _handle = Native.espeak_rs_engine_new(voice, dataDir);
        if (_handle.IsInvalid)
            throw Native.Error(Native.StatusOther);
    }

    /// <summary>The library version.</summary>
    public static string Version => Marshal.PtrToStringUTF8(Native.espeak_rs_version())!;

    /// <summary>Whether every language's data is built in.</summary>
    public static bool HasBundledData => Native.espeak_rs_has_bundled_data() != 0;

    /// <summary>Serve <paramref name="data"/> as the data file at <paramref name="path"/>, from memory.</summary>
    public static void AddDataFile(string path, ReadOnlySpan<byte> data) =>
        Native.Check(Native.espeak_rs_add_data_file(path, data, (nuint)data.Length));

    /// <summary>Speaking rate in words per minute.</summary>
    public int Rate { get => this[Parameter.Rate]; set => this[Parameter.Rate] = value; }
    /// <summary>Base pitch, 0–100.</summary>
    public int Pitch { get => this[Parameter.Pitch]; set => this[Parameter.Pitch] = value; }
    /// <summary>Volume, 0–200.</summary>
    public int Volume { get => this[Parameter.Volume]; set => this[Parameter.Volume] = value; }
    /// <summary>Pitch range, 0–100.</summary>
    public int Range { get => this[Parameter.Range]; set => this[Parameter.Range] = value; }

    /// <summary>Any speech parameter.</summary>
    public int this[Parameter p]
    {
        get { lock (_lock) return Native.espeak_rs_get_parameter(_handle, (int)p); }
        set { lock (_lock) Native.Check(Native.espeak_rs_set_parameter(_handle, (int)p, value)); }
    }

    /// <summary>Apply a voice preset — <c>default</c> (eSpeak NG's own voice), <c>natural</c>,
    /// <c>clear</c>, <c>warm</c> or <c>female</c>: a variant, rate, intonation and word gap.</summary>
    public void SetPreset(string name)
    {
        lock (_lock) Native.Check(Native.espeak_rs_set_preset(_handle, name));
    }

    /// <summary>The sample rate of the audio, in Hz.</summary>
    public int SampleRate { get { lock (_lock) return (int)Native.espeak_rs_sample_rate(_handle); } }

    /// <summary>Switch to another voice.</summary>
    public void SetVoice(string voice)
    {
        lock (_lock) Native.Check(Native.espeak_rs_set_voice(_handle, voice));
    }

    /// <summary>The IPA transcription of <paramref name="text"/>.</summary>
    public string TextToPhonemes(string text)
    {
        lock (_lock)
        {
            var p = Native.espeak_rs_text_to_phonemes(_handle, text);
            if (p == IntPtr.Zero)
                throw Native.Error(Native.StatusOther);
            try { return Marshal.PtrToStringUTF8(p)!; }
            finally { Native.espeak_rs_string_free(p); }
        }
    }

    /// <summary><paramref name="text"/> as 16-bit mono PCM at <see cref="SampleRate"/>.</summary>
    public unsafe short[] Synth(string text)
    {
        lock (_lock)
        {
            Native.Check(Native.espeak_rs_synth(_handle, text, out var samples, out var len, out _));
            try { return new ReadOnlySpan<short>((void*)samples, checked((int)len)).ToArray(); }
            finally { Native.espeak_rs_samples_free(samples, len); }
        }
    }

    /// <summary><see cref="Synth"/> plus one <see cref="WordEvent"/> per spoken word.</summary>
    public unsafe (short[] Samples, WordEvent[] Words) SynthWithWordEvents(string text)
    {
        lock (_lock)
        {
            Native.Check(Native.espeak_rs_synth_with_word_events(
                _handle, text, out var samples, out var len, out _, out var events, out var n));
            try
            {
                var pcm = new ReadOnlySpan<short>((void*)samples, checked((int)len)).ToArray();
                var raw = new ReadOnlySpan<Native.WordEventRaw>((void*)events, checked((int)n));
                var words = new WordEvent[raw.Length];
                for (var i = 0; i < raw.Length; i++)
                {
                    var w = raw[i];
                    words[i] = new WordEvent(w.Index, (int)w.ByteOffset, (int)w.ByteLen,
                        (int)w.StartSample, (int)w.EndSample, w.StartMs, w.EndMs);
                }
                return (pcm, words);
            }
            finally
            {
                Native.espeak_rs_samples_free(samples, len);
                Native.espeak_rs_word_events_free(events, n);
            }
        }
    }

    /// <summary>Calls <paramref name="onChunk"/> with each chunk of audio as soon as it is rendered;
    /// the chunks add up to <see cref="Synth"/>. Return <c>true</c> to stop early. Returns <c>false</c>
    /// if stopped. An exception from the callback is rethrown; the callback must not use this engine.</summary>
    public unsafe bool SynthStreaming(string text, Func<short[], bool, bool> onChunk)
    {
        var state = new StreamState(onChunk);
        var gc = GCHandle.Alloc(state);
        try
        {
            int status;
            lock (_lock)
                status = Native.espeak_rs_synth_streaming(_handle, text, &OnChunk, GCHandle.ToIntPtr(gc));
            if (state.Error is { } e)
                System.Runtime.ExceptionServices.ExceptionDispatchInfo.Throw(e);
            if (status == Native.StatusStopped)
                return false;
            Native.Check(status);
            return true;
        }
        finally
        {
            gc.Free();
        }
    }

    private sealed class StreamState(Func<short[], bool, bool> fn)
    {
        public readonly Func<short[], bool, bool> Fn = fn;
        public Exception? Error;
    }

    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvCdecl) })]
    private static unsafe int OnChunk(short* samples, nuint len, int isFinal, IntPtr user)
    {
        var state = (StreamState)GCHandle.FromIntPtr(user).Target!;
        try
        {
            var chunk = new ReadOnlySpan<short>(samples, checked((int)len)).ToArray();
            return state.Fn(chunk, isFinal != 0) ? 1 : 0;
        }
        catch (Exception e)
        {
            // Must not unwind through the native frames.
            state.Error = e;
            return 1;
        }
    }

    /// <summary>The voices under <paramref name="dataDir"/> (null for the bundled data).</summary>
    public static unsafe IReadOnlyList<Voice> ListVoices(string? dataDir = null)
    {
        Native.Check(Native.espeak_rs_list_voices(dataDir, out var list, out var n));
        try
        {
            var raw = new ReadOnlySpan<Native.VoiceRaw>((void*)list, checked((int)n));
            var voices = new List<Voice>(raw.Length);
            foreach (var v in raw)
                voices.Add(new Voice(
                    Marshal.PtrToStringUTF8(v.Name)!, Marshal.PtrToStringUTF8(v.Language)!,
                    Marshal.PtrToStringUTF8(v.Identifier)!,
                    v.Gender == 0 ? null : (char)v.Gender, v.Age == 0 ? null : v.Age));
            return voices;
        }
        finally
        {
            Native.espeak_rs_voices_free(list, n);
        }
    }

    /// <summary>Release the engine.</summary>
    public void Dispose() => _handle.Dispose();
}

internal sealed class EngineHandle : SafeHandle
{
    public EngineHandle() : base(IntPtr.Zero, ownsHandle: true) { }
    public override bool IsInvalid => handle == IntPtr.Zero;

    protected override bool ReleaseHandle()
    {
        Native.espeak_rs_engine_free(handle);
        return true;
    }
}

internal static unsafe partial class Native
{
    private const string Lib = "espeak_ng_rs";
    internal const int StatusOk = 0, StatusOther = 6, StatusStopped = 8;

    [StructLayout(LayoutKind.Sequential)]
    internal struct WordEventRaw
    {
        public uint Index;
        public nuint ByteOffset, ByteLen, StartSample, EndSample;
        public uint StartMs, EndMs;
    }

    [StructLayout(LayoutKind.Sequential)]
    internal struct VoiceRaw
    {
        public IntPtr Name, Language, Identifier;
        public sbyte Gender;
        public byte Age;
    }

    internal static EspeakException Error(int status) =>
        new(status, Marshal.PtrToStringUTF8(espeak_rs_last_error()) ?? "espeak-ng error");

    internal static void Check(int status)
    {
        if (status != StatusOk)
            throw Error(status);
    }

    [LibraryImport(Lib)] internal static partial IntPtr espeak_rs_version();
    [LibraryImport(Lib)] internal static partial IntPtr espeak_rs_last_error();
    [LibraryImport(Lib)] internal static partial int espeak_rs_has_bundled_data();

    [LibraryImport(Lib, StringMarshalling = StringMarshalling.Utf8)]
    internal static partial int espeak_rs_add_data_file(string path, ReadOnlySpan<byte> bytes, nuint len);

    [LibraryImport(Lib, StringMarshalling = StringMarshalling.Utf8)]
    internal static partial EngineHandle espeak_rs_engine_new(string voice, string? dataDir);
    [LibraryImport(Lib)] internal static partial void espeak_rs_engine_free(IntPtr engine);

    [LibraryImport(Lib, StringMarshalling = StringMarshalling.Utf8)]
    internal static partial int espeak_rs_set_voice(EngineHandle engine, string voice);
    [LibraryImport(Lib)] internal static partial int espeak_rs_set_parameter(EngineHandle engine, int param, int value);
    [LibraryImport(Lib, StringMarshalling = StringMarshalling.Utf8)]
    internal static partial int espeak_rs_set_preset(EngineHandle engine, string name);
    [LibraryImport(Lib)] internal static partial int espeak_rs_get_parameter(EngineHandle engine, int param);
    [LibraryImport(Lib)] internal static partial uint espeak_rs_sample_rate(EngineHandle engine);

    [LibraryImport(Lib, StringMarshalling = StringMarshalling.Utf8)]
    internal static partial IntPtr espeak_rs_text_to_phonemes(EngineHandle engine, string text);

    [LibraryImport(Lib, StringMarshalling = StringMarshalling.Utf8)]
    internal static partial int espeak_rs_synth(EngineHandle engine, string text,
        out IntPtr samples, out nuint len, out uint sampleRate);

    [LibraryImport(Lib, StringMarshalling = StringMarshalling.Utf8)]
    internal static partial int espeak_rs_synth_with_word_events(EngineHandle engine, string text,
        out IntPtr samples, out nuint len, out uint sampleRate, out IntPtr events, out nuint nEvents);

    [LibraryImport(Lib, StringMarshalling = StringMarshalling.Utf8)]
    internal static partial int espeak_rs_synth_streaming(EngineHandle engine, string text,
        delegate* unmanaged[Cdecl]<short*, nuint, int, IntPtr, int> callback, IntPtr user);

    [LibraryImport(Lib, StringMarshalling = StringMarshalling.Utf8)]
    internal static partial int espeak_rs_list_voices(string? dataDir, out IntPtr voices, out nuint n);

    [LibraryImport(Lib)] internal static partial void espeak_rs_string_free(IntPtr s);
    [LibraryImport(Lib)] internal static partial void espeak_rs_samples_free(IntPtr samples, nuint len);
    [LibraryImport(Lib)] internal static partial void espeak_rs_word_events_free(IntPtr events, nuint n);
    [LibraryImport(Lib)] internal static partial void espeak_rs_voices_free(IntPtr voices, nuint n);
}
