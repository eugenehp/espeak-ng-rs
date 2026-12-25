// Self-checking tests: `dotnet run` exits non-zero on the first failure.

using System;
using System.Linq;
using System.Threading.Tasks;
using EspeakNg;

var failures = 0;

void Test(string name, Action body)
{
    try
    {
        body();
        Console.WriteLine($"ok   {name}");
    }
    catch (Exception e)
    {
        failures++;
        Console.WriteLine($"FAIL {name}: {e}");
    }
}

void Assert(bool cond, string what = "")
{
    if (!cond) throw new Exception("assertion failed " + what);
}

Test("version", () => Assert(Engine.Version == "0.4.0" && Engine.HasBundledData));

Test("phonemes", () =>
{
    using var tts = new Engine("en");
    Assert(tts.TextToPhonemes("hello world") == "həlˈəʊ wˈɜːld");
    tts.SetVoice("de");
    Assert(tts.TextToPhonemes("schön") == "ʃˈøːn");
});

Test("parameters", () =>
{
    using var tts = new Engine("en") { Rate = 220, Pitch = 60 };
    Assert(tts.Rate == 220 && tts.Pitch == 60 && tts.Volume == 100);
    try { tts[(Parameter)999] = 1; Assert(false, "unknown parameter accepted"); }
    catch (EspeakException e) { Assert(e.Status == 1); }
});

Test("synth and streaming", () =>
{
    using var tts = new Engine();
    const string text = "One. Two, three. Four?";
    var pcm = tts.Synth(text);
    Assert(tts.SampleRate == 22050 && pcm.Length > 5000);
    var streamed = new System.Collections.Generic.List<short>();
    var chunks = 0;
    Assert(tts.SynthStreaming(text, (c, _) => { streamed.AddRange(c); chunks++; return false; }));
    Assert(chunks > 1 && streamed.SequenceEqual(pcm), "streamed == synth");
    Assert(!tts.SynthStreaming(text, (_, _) => true));
    try { tts.SynthStreaming(text, (_, _) => throw new InvalidOperationException("boom")); Assert(false); }
    catch (InvalidOperationException e) { Assert(e.Message == "boom"); }
    Assert(tts.TextToPhonemes("ok").Length > 0);
});

Test("word events", () =>
{
    using var tts = new Engine("de");
    const string text = "Schöne Grüße aus Köln.";
    var (_, words) = tts.SynthWithWordEvents(text);
    Assert(words.Select(w => w.TextIn(text)).SequenceEqual(new[] { "Schöne", "Grüße", "aus", "Köln" }));
});

Test("voices and errors", () =>
{
    var voices = Engine.ListVoices();
    Assert(voices.Count > 100 && voices.Any(v => v.Language == "en-us"));
    try { using var _ = new Engine("en", "/no/such/dir"); Assert(false); }
    catch (EspeakException e) { Assert(e.Message.Contains("/no/such/dir")); }
});

Test("presets", () =>
{
    using var tts = new Engine();
    var plain = tts.Synth("Hello world.");
    tts.SetPreset("natural");
    Assert(tts.Rate == 165);
    Assert(!tts.Synth("Hello world.").SequenceEqual(plain));
    try { tts.SetPreset("robot"); Assert(false); } catch (EspeakException) { }
    tts.SetPreset("default");
    Assert(tts.Synth("Hello world.").SequenceEqual(plain));
});

Test("parallel engines", () =>
{
    var lengths = new int[4];
    Parallel.For(0, 4, i => { using var t = new Engine(); lengths[i] = t.Synth("Parallel.").Length; });
    Assert(lengths.Distinct().Count() == 1);
});

return failures == 0 ? 0 : 1;
