package espeakng

import (
	"errors"
	"slices"
	"sync"
	"testing"
)

func engine(t *testing.T, voice string) *Engine {
	t.Helper()
	e, err := New(voice, "")
	if err != nil {
		t.Fatal(err)
	}
	t.Cleanup(e.Close)
	return e
}

func TestVersion(t *testing.T) {
	if Version() != "0.4.0" || !HasBundledData() {
		t.Fatalf("version %q, bundled %v", Version(), HasBundledData())
	}
}

func TestPhonemes(t *testing.T) {
	e := engine(t, "en")
	if ipa, err := e.TextToPhonemes("hello world"); err != nil || ipa != "həlˈəʊ wˈɜːld" {
		t.Fatalf("%q %v", ipa, err)
	}
	if err := e.SetVoice("de"); err != nil {
		t.Fatal(err)
	}
	if ipa, _ := e.TextToPhonemes("schön"); ipa != "ʃˈøːn" {
		t.Fatalf("%q", ipa)
	}
}

func TestParameters(t *testing.T) {
	e := engine(t, "en")
	if err := e.SetParameter(Rate, 220); err != nil {
		t.Fatal(err)
	}
	if v, _ := e.Parameter(Rate); v != 220 {
		t.Fatalf("rate %d", v)
	}
	if err := e.SetParameter(Parameter(999), 1); err == nil {
		t.Fatal("unknown parameter accepted")
	}
}

func TestSynthAndStreaming(t *testing.T) {
	e := engine(t, "en")
	text := "One. Two, three. Four?"
	pcm, rate, err := e.Synth(text)
	if err != nil || rate != 22050 || len(pcm) < 5000 {
		t.Fatalf("%d samples at %d: %v", len(pcm), rate, err)
	}
	var streamed []int16
	chunks := 0
	if err := e.SynthStreaming(text, func(c []int16, _ bool) bool {
		streamed = append(streamed, c...)
		chunks++
		return false
	}); err != nil {
		t.Fatal(err)
	}
	if chunks < 2 || !slices.Equal(streamed, pcm) {
		t.Fatalf("%d chunks, equal %v", chunks, slices.Equal(streamed, pcm))
	}
	if err := e.SynthStreaming(text, func([]int16, bool) bool { return true }); !errors.Is(err, ErrStopped) {
		t.Fatalf("got %v", err)
	}
	func() {
		defer func() {
			if recover() != "boom" {
				t.Fatal("panic not propagated")
			}
		}()
		_ = e.SynthStreaming(text, func([]int16, bool) bool { panic("boom") })
	}()
	if _, err := e.TextToPhonemes("still works"); err != nil {
		t.Fatal(err)
	}
}

func TestWordEvents(t *testing.T) {
	text := "Schöne Grüße aus Köln."
	_, _, words, err := engine(t, "de").SynthWithWordEvents(text)
	if err != nil || len(words) != 4 {
		t.Fatalf("%v %v", words, err)
	}
	if got := text[words[3].ByteOffset : words[3].ByteOffset+words[3].ByteLen]; got != "Köln" {
		t.Fatalf("%q", got)
	}
}

func TestVoicesAndErrors(t *testing.T) {
	voices, err := ListVoices("")
	if err != nil || len(voices) < 100 {
		t.Fatalf("%d voices: %v", len(voices), err)
	}
	if _, err := New("en", "/no/such/dir"); err == nil {
		t.Fatal("missing data dir accepted")
	}
	e, _ := New("en", "")
	e.Close()
	e.Close()
	if _, err := e.TextToPhonemes("x"); err == nil {
		t.Fatal("closed engine used")
	}
}

func TestPresets(t *testing.T) {
	e := engine(t, "en")
	plain, _, _ := e.Synth("Hello world.")
	if err := e.SetPreset("natural"); err != nil {
		t.Fatalf("natural: %v", err)
	}
	if r, _ := e.Parameter(Rate); r != 165 {
		t.Fatalf("natural rate %d", r)
	}
	natural, _, _ := e.Synth("Hello world.")
	if slices.Equal(plain, natural) {
		t.Fatal("natural sounds like the default")
	}
	if err := e.SetPreset("robot"); err == nil {
		t.Fatal("unknown preset accepted")
	}
	_ = e.SetPreset("default")
	if back, _, _ := e.Synth("Hello world."); !slices.Equal(plain, back) {
		t.Fatal("default preset is not the default voice")
	}
}

func TestConcurrent(t *testing.T) {
	e := engine(t, "en")
	var wg sync.WaitGroup
	for i := 0; i < 8; i++ {
		wg.Add(1)
		go func() {
			defer wg.Done()
			if _, _, err := e.Synth("Concurrent use."); err != nil {
				t.Error(err)
			}
		}()
	}
	wg.Wait()
}
