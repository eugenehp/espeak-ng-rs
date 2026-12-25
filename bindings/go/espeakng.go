// Package espeakng is eSpeak NG text-to-speech in pure Rust (espeak-ng-rs),
// through its C ABI: text to IPA and to 16-bit PCM, in 100+ languages.
//
// It links libespeak_ng_rs, built from ../c (cargo build --release -p
// espeak-ng-ffi in bindings/). By default cgo looks for it in
// ../target/release; point CGO_LDFLAGS elsewhere for an installed copy.
//
//	tts, err := espeakng.New("en", "")
//	defer tts.Close()
//	ipa, err := tts.TextToPhonemes("hello world") // "həlˈəʊ wˈɜːld"
//	pcm, rate, err := tts.Synth("Hello world.")
package espeakng

/*
#cgo CFLAGS: -I${SRCDIR}/../c/include
#cgo LDFLAGS: -L${SRCDIR}/../target/release -lespeak_ng_rs -Wl,-rpath,${SRCDIR}/../target/release
#include <stdlib.h>
#include "espeak_ng_rs.h"

int espeakGoChunkTrampoline(const int16_t *samples, size_t len, int is_final, void *user);
*/
import "C"

import (
	"errors"
	"fmt"
	"runtime"
	"runtime/cgo"
	"sync"
	"unsafe"
)

// Parameter is a speech parameter, numbered as C eSpeak NG's espeak_PARAMETER.
type Parameter int

const (
	Rate        Parameter = C.ESPEAK_RS_RATE        // words per minute, 80–450 (default 175)
	Volume      Parameter = C.ESPEAK_RS_VOLUME      // 0–200 (default 100)
	Pitch       Parameter = C.ESPEAK_RS_PITCH       // 0–100 (default 50)
	Range       Parameter = C.ESPEAK_RS_RANGE       // 0–100 (default 50)
	Punctuation Parameter = C.ESPEAK_RS_PUNCTUATION //
	Capitals    Parameter = C.ESPEAK_RS_CAPITALS    //
	WordGap     Parameter = C.ESPEAK_RS_WORDGAP     // units of 10 ms
)

// Error is a failed call: the library's status code and message.
type Error struct {
	Status  int
	Message string
}

func (e *Error) Error() string { return "espeak-ng: " + e.Message }

// ErrStopped is returned by SynthStreaming when the callback stopped it.
var ErrStopped = errors.New("espeak-ng: stopped by the callback")

func lastError(status C.EspeakRsStatus) error {
	return &Error{Status: int(status), Message: C.GoString(C.espeak_rs_last_error())}
}

// Version is the library version.
func Version() string { return C.GoString(C.espeak_rs_version()) }

// HasBundledData reports whether every language's data is built in.
func HasBundledData() bool { return C.espeak_rs_has_bundled_data() != 0 }

// AddDataFile serves data as the data file at path, from memory, ahead of
// the disk.
func AddDataFile(path string, data []byte) error {
	cpath := C.CString(path)
	defer C.free(unsafe.Pointer(cpath))
	var p *C.uint8_t
	if len(data) > 0 {
		p = (*C.uint8_t)(unsafe.Pointer(&data[0]))
	}
	if s := C.espeak_rs_add_data_file(cpath, p, C.size_t(len(data))); s != C.ESPEAK_RS_STATUS_OK {
		return lastError(s)
	}
	return nil
}

// WordEvent is one spoken word: its byte span in the text and where it
// falls in the audio.
type WordEvent struct {
	Index       uint32
	ByteOffset  int
	ByteLen     int
	StartSample int
	EndSample   int
	StartMs     uint32
	EndMs       uint32
}

// Voice is one installed voice.
type Voice struct {
	Name       string // e.g. "English (America)"
	Language   string // e.g. "en-us": pass to New
	Identifier string // e.g. "gmw/en-US"
	Gender     string // "M", "F" or ""
	Age        int    // 0 when unspecified
}

// Engine is a text-to-speech engine: a voice, its parameters and its data.
// It is safe for concurrent use; calls on one engine are serialised.
type Engine struct {
	mu  sync.Mutex
	ptr *C.EspeakRsEngine
}

// New creates an engine for voice ("en", "en-us", "de", "en+f3", ...).
// An empty dataDir means the bundled data.
func New(voice, dataDir string) (*Engine, error) {
	cvoice := C.CString(voice)
	defer C.free(unsafe.Pointer(cvoice))
	var cdir *C.char
	if dataDir != "" {
		cdir = C.CString(dataDir)
		defer C.free(unsafe.Pointer(cdir))
	}
	ptr := C.espeak_rs_engine_new(cvoice, cdir)
	if ptr == nil {
		return nil, lastError(C.ESPEAK_RS_STATUS_OTHER)
	}
	e := &Engine{ptr: ptr}
	runtime.SetFinalizer(e, (*Engine).Close)
	return e, nil
}

// Close releases the engine. It is safe to call more than once.
func (e *Engine) Close() {
	e.mu.Lock()
	defer e.mu.Unlock()
	if e.ptr != nil {
		C.espeak_rs_engine_free(e.ptr)
		e.ptr = nil
	}
}

func (e *Engine) lock() (*C.EspeakRsEngine, error) {
	e.mu.Lock()
	if e.ptr == nil {
		e.mu.Unlock()
		return nil, errors.New("espeak-ng: engine is closed")
	}
	return e.ptr, nil
}

// SetVoice switches to another voice.
func (e *Engine) SetVoice(voice string) error {
	ptr, err := e.lock()
	if err != nil {
		return err
	}
	defer e.mu.Unlock()
	cvoice := C.CString(voice)
	defer C.free(unsafe.Pointer(cvoice))
	if s := C.espeak_rs_set_voice(ptr, cvoice); s != C.ESPEAK_RS_STATUS_OK {
		return lastError(s)
	}
	return nil
}

// SetPreset applies a voice preset — "default" (eSpeak NG's own voice),
// "natural", "clear", "warm" or "female": a variant, rate, intonation and word
// gap chosen together.
func (e *Engine) SetPreset(name string) error {
	ptr, err := e.lock()
	if err != nil {
		return err
	}
	defer e.mu.Unlock()
	cname := C.CString(name)
	defer C.free(unsafe.Pointer(cname))
	if s := C.espeak_rs_set_preset(ptr, cname); s != C.ESPEAK_RS_STATUS_OK {
		return lastError(s)
	}
	return nil
}

// SetParameter sets a speech parameter.
func (e *Engine) SetParameter(p Parameter, value int) error {
	ptr, err := e.lock()
	if err != nil {
		return err
	}
	defer e.mu.Unlock()
	if s := C.espeak_rs_set_parameter(ptr, C.int(p), C.int(value)); s != C.ESPEAK_RS_STATUS_OK {
		return lastError(s)
	}
	return nil
}

// Parameter returns the current value of a speech parameter.
func (e *Engine) Parameter(p Parameter) (int, error) {
	ptr, err := e.lock()
	if err != nil {
		return 0, err
	}
	defer e.mu.Unlock()
	v := int(C.espeak_rs_get_parameter(ptr, C.int(p)))
	if v < 0 {
		return 0, fmt.Errorf("espeak-ng: unknown parameter %d", p)
	}
	return v, nil
}

// SampleRate is the sample rate of the engine's audio, in Hz.
func (e *Engine) SampleRate() int {
	ptr, err := e.lock()
	if err != nil {
		return 0
	}
	defer e.mu.Unlock()
	return int(C.espeak_rs_sample_rate(ptr))
}

// TextToPhonemes returns the IPA transcription of text.
func (e *Engine) TextToPhonemes(text string) (string, error) {
	ptr, err := e.lock()
	if err != nil {
		return "", err
	}
	defer e.mu.Unlock()
	ctext := C.CString(text)
	defer C.free(unsafe.Pointer(ctext))
	ipa := C.espeak_rs_text_to_phonemes(ptr, ctext)
	if ipa == nil {
		return "", lastError(C.ESPEAK_RS_STATUS_OTHER)
	}
	defer C.espeak_rs_string_free(ipa)
	return C.GoString(ipa), nil
}

func copySamples(p *C.int16_t, n C.size_t) []int16 {
	out := make([]int16, int(n))
	if n > 0 {
		copy(out, unsafe.Slice((*int16)(unsafe.Pointer(p)), int(n)))
	}
	return out
}

// Synth returns text as 16-bit mono PCM and its sample rate.
func (e *Engine) Synth(text string) ([]int16, int, error) {
	ptr, err := e.lock()
	if err != nil {
		return nil, 0, err
	}
	defer e.mu.Unlock()
	ctext := C.CString(text)
	defer C.free(unsafe.Pointer(ctext))
	var samples *C.int16_t
	var n C.size_t
	var rate C.uint32_t
	if s := C.espeak_rs_synth(ptr, ctext, &samples, &n, &rate); s != C.ESPEAK_RS_STATUS_OK {
		return nil, 0, lastError(s)
	}
	defer C.espeak_rs_samples_free(samples, n)
	return copySamples(samples, n), int(rate), nil
}

// SynthWithWordEvents is Synth plus one WordEvent per spoken word.
func (e *Engine) SynthWithWordEvents(text string) ([]int16, int, []WordEvent, error) {
	ptr, err := e.lock()
	if err != nil {
		return nil, 0, nil, err
	}
	defer e.mu.Unlock()
	ctext := C.CString(text)
	defer C.free(unsafe.Pointer(ctext))
	var samples *C.int16_t
	var n, nEvents C.size_t
	var rate C.uint32_t
	var events *C.EspeakRsWordEvent
	s := C.espeak_rs_synth_with_word_events(ptr, ctext, &samples, &n, &rate, &events, &nEvents)
	if s != C.ESPEAK_RS_STATUS_OK {
		return nil, 0, nil, lastError(s)
	}
	defer C.espeak_rs_samples_free(samples, n)
	defer C.espeak_rs_word_events_free(events, nEvents)
	words := make([]WordEvent, int(nEvents))
	for i, w := range unsafe.Slice(events, int(nEvents)) {
		words[i] = WordEvent{
			Index:       uint32(w.index),
			ByteOffset:  int(w.byte_offset),
			ByteLen:     int(w.byte_len),
			StartSample: int(w.start_sample),
			EndSample:   int(w.end_sample),
			StartMs:     uint32(w.start_ms),
			EndMs:       uint32(w.end_ms),
		}
	}
	return copySamples(samples, n), int(rate), words, nil
}

type streamState struct {
	fn    func(chunk []int16, isFinal bool) bool
	panic any
}

//export espeakGoChunk
func espeakGoChunk(samples *C.int16_t, n C.size_t, isFinal C.int, user unsafe.Pointer) (stop C.int) {
	st := (*(*cgo.Handle)(user)).Value().(*streamState)
	defer func() {
		// A panic must not unwind through the Rust frames below.
		if r := recover(); r != nil {
			st.panic = r
			stop = 1
		}
	}()
	if st.fn(copySamples(samples, n), isFinal != 0) {
		return 1
	}
	return 0
}

// SynthStreaming calls fn with each chunk of audio as soon as it is
// rendered; the chunks add up to what Synth returns. Returning true from fn
// stops early, and SynthStreaming then returns ErrStopped. fn must not use
// this engine.
func (e *Engine) SynthStreaming(text string, fn func(chunk []int16, isFinal bool) bool) error {
	ptr, err := e.lock()
	if err != nil {
		return err
	}
	defer e.mu.Unlock()
	ctext := C.CString(text)
	defer C.free(unsafe.Pointer(ctext))

	st := &streamState{fn: fn}
	h := cgo.NewHandle(st)
	defer h.Delete()
	// The handle goes to C in C memory: Go memory holding it could move.
	user := (*cgo.Handle)(C.malloc(C.size_t(unsafe.Sizeof(h))))
	defer C.free(unsafe.Pointer(user))
	*user = h

	s := C.espeak_rs_synth_streaming(ptr, ctext,
		C.EspeakRsChunkCallback(C.espeakGoChunkTrampoline), unsafe.Pointer(user))
	if st.panic != nil {
		panic(st.panic)
	}
	switch s {
	case C.ESPEAK_RS_STATUS_OK:
		return nil
	case C.ESPEAK_RS_STATUS_STOPPED:
		return ErrStopped
	default:
		return lastError(s)
	}
}

// ListVoices returns the voices under dataDir ("" for the bundled data).
func ListVoices(dataDir string) ([]Voice, error) {
	var cdir *C.char
	if dataDir != "" {
		cdir = C.CString(dataDir)
		defer C.free(unsafe.Pointer(cdir))
	}
	var list *C.EspeakRsVoice
	var n C.size_t
	if s := C.espeak_rs_list_voices(cdir, &list, &n); s != C.ESPEAK_RS_STATUS_OK {
		return nil, lastError(s)
	}
	defer C.espeak_rs_voices_free(list, n)
	voices := make([]Voice, int(n))
	for i, v := range unsafe.Slice(list, int(n)) {
		voices[i] = Voice{
			Name:       C.GoString(v.name),
			Language:   C.GoString(v.language),
			Identifier: C.GoString(v.identifier),
			Age:        int(v.age),
		}
		if v.gender != 0 {
			voices[i].Gender = string(rune(v.gender))
		}
	}
	return voices, nil
}
