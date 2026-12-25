package io.github.eugenehp.espeakng;

import java.lang.foreign.Arena;
import java.lang.foreign.FunctionDescriptor;
import java.lang.foreign.Linker;
import java.lang.foreign.MemoryLayout;
import java.lang.foreign.MemorySegment;
import java.lang.foreign.StructLayout;
import java.lang.foreign.SymbolLookup;
import java.lang.foreign.ValueLayout;
import java.lang.invoke.MethodHandle;
import java.lang.invoke.MethodHandles;
import java.lang.invoke.MethodType;
import java.lang.invoke.VarHandle;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.List;

import static java.lang.foreign.ValueLayout.ADDRESS;
import static java.lang.foreign.ValueLayout.JAVA_BYTE;
import static java.lang.foreign.ValueLayout.JAVA_INT;
import static java.lang.foreign.ValueLayout.JAVA_LONG;
import static java.lang.foreign.ValueLayout.JAVA_SHORT;

/**
 * eSpeak NG text-to-speech in pure Rust (espeak-ng-rs): a voice, its parameters and its data.
 *
 * <pre>{@code
 * try (var tts = new EspeakNg("en")) {
 *     String ipa = tts.textToPhonemes("hello world");   // "həlˈəʊ wˈɜːld"
 *     short[] pcm = tts.synth("Hello world.");          // at tts.sampleRate()
 * }
 * }</pre>
 *
 * <p>Calls on one engine are serialised; use one engine per thread for parallelism. The native
 * library is found through the {@code espeakng.library} system property (a full path), then
 * {@code java.library.path}, then the system's library search path. The JVM needs
 * {@code --enable-native-access=ALL-UNNAMED} (or the jar's manifest entry) to call it quietly.
 */
public final class EspeakNg implements AutoCloseable {

    /** Speech parameters, numbered as C eSpeak NG's {@code espeak_PARAMETER}. */
    public enum Parameter {
        /** Words per minute, 80–450 (default 175). */
        RATE(1),
        /** 0–200 (default 100). */
        VOLUME(2),
        /** 0–100 (default 50). */
        PITCH(3),
        /** Pitch range, 0–100 (default 50). */
        RANGE(4),
        PUNCTUATION(5),
        CAPITALS(6),
        /** Pause between words, in units of 10 ms. */
        WORD_GAP(7);

        final int code;

        Parameter(int code) {
            this.code = code;
        }
    }

    /** One spoken word: its byte span in the UTF-8 text and where it falls in the audio. */
    public record WordEvent(int index, long byteOffset, long byteLength, long startSample,
                            long endSample, int startMs, int endMs) {
        /** The word, cut out of the text it was spoken from. */
        public String textIn(String text) {
            byte[] utf8 = text.getBytes(java.nio.charset.StandardCharsets.UTF_8);
            return new String(utf8, (int) byteOffset, (int) byteLength, java.nio.charset.StandardCharsets.UTF_8);
        }
    }

    /** Audio plus its word timings. */
    public record SynthResult(short[] samples, List<WordEvent> words) {}

    /** One installed voice; {@code gender} is {@code 'M'}, {@code 'F'} or {@code 0}, {@code age} 0 when unknown. */
    public record Voice(String name, String language, String identifier, char gender, int age) {}

    /** Receives each chunk of audio from {@link #synthStreaming}. */
    @FunctionalInterface
    public interface ChunkListener {
        /** Return {@code true} to stop early. */
        boolean onChunk(short[] chunk, boolean isFinal) throws Exception;
    }

    // ---------------------------------------------------------------------------------------
    // Native bindings
    // ---------------------------------------------------------------------------------------

    private static final int OK = 0, OTHER = 6, STOPPED = 8;
    private static final Linker LINKER = Linker.nativeLinker();
    private static final SymbolLookup LIB = loadLibrary();

    private static final StructLayout WORD_EVENT = MemoryLayout.structLayout(
            JAVA_INT.withName("index"), MemoryLayout.paddingLayout(4),
            JAVA_LONG.withName("byte_offset"), JAVA_LONG.withName("byte_len"),
            JAVA_LONG.withName("start_sample"), JAVA_LONG.withName("end_sample"),
            JAVA_INT.withName("start_ms"), JAVA_INT.withName("end_ms"));
    private static final StructLayout VOICE = MemoryLayout.structLayout(
            ADDRESS.withName("name"), ADDRESS.withName("language"), ADDRESS.withName("identifier"),
            JAVA_BYTE.withName("gender"), JAVA_BYTE.withName("age"), MemoryLayout.paddingLayout(6));

    private static final MethodHandle VERSION = fn("espeak_rs_version", FunctionDescriptor.of(ADDRESS));
    private static final MethodHandle LAST_ERROR = fn("espeak_rs_last_error", FunctionDescriptor.of(ADDRESS));
    private static final MethodHandle HAS_BUNDLED = fn("espeak_rs_has_bundled_data", FunctionDescriptor.of(JAVA_INT));
    private static final MethodHandle ADD_DATA_FILE = fn("espeak_rs_add_data_file",
            FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS, JAVA_LONG));
    private static final MethodHandle ENGINE_NEW = fn("espeak_rs_engine_new",
            FunctionDescriptor.of(ADDRESS, ADDRESS, ADDRESS));
    private static final MethodHandle ENGINE_FREE = fn("espeak_rs_engine_free", FunctionDescriptor.ofVoid(ADDRESS));
    private static final MethodHandle SET_VOICE = fn("espeak_rs_set_voice",
            FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS));
    private static final MethodHandle SET_PARAMETER = fn("espeak_rs_set_parameter",
            FunctionDescriptor.of(JAVA_INT, ADDRESS, JAVA_INT, JAVA_INT));
    private static final MethodHandle GET_PARAMETER = fn("espeak_rs_get_parameter",
            FunctionDescriptor.of(JAVA_INT, ADDRESS, JAVA_INT));
    private static final MethodHandle SET_PRESET = fn("espeak_rs_set_preset",
            FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS));
    private static final MethodHandle SAMPLE_RATE = fn("espeak_rs_sample_rate",
            FunctionDescriptor.of(JAVA_INT, ADDRESS));
    private static final MethodHandle TEXT_TO_PHONEMES = fn("espeak_rs_text_to_phonemes",
            FunctionDescriptor.of(ADDRESS, ADDRESS, ADDRESS));
    private static final MethodHandle SYNTH = fn("espeak_rs_synth",
            FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS, ADDRESS, ADDRESS, ADDRESS));
    private static final MethodHandle SYNTH_WORDS = fn("espeak_rs_synth_with_word_events",
            FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS, ADDRESS, ADDRESS, ADDRESS, ADDRESS, ADDRESS));
    private static final MethodHandle SYNTH_STREAMING = fn("espeak_rs_synth_streaming",
            FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS, ADDRESS, ADDRESS));
    private static final MethodHandle LIST_VOICES = fn("espeak_rs_list_voices",
            FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS, ADDRESS));
    private static final MethodHandle STRING_FREE = fn("espeak_rs_string_free", FunctionDescriptor.ofVoid(ADDRESS));
    private static final MethodHandle SAMPLES_FREE = fn("espeak_rs_samples_free",
            FunctionDescriptor.ofVoid(ADDRESS, JAVA_LONG));
    private static final MethodHandle WORD_EVENTS_FREE = fn("espeak_rs_word_events_free",
            FunctionDescriptor.ofVoid(ADDRESS, JAVA_LONG));
    private static final MethodHandle VOICES_FREE = fn("espeak_rs_voices_free",
            FunctionDescriptor.ofVoid(ADDRESS, JAVA_LONG));

    private static final FunctionDescriptor CHUNK_CALLBACK =
            FunctionDescriptor.of(JAVA_INT, ADDRESS, JAVA_LONG, JAVA_INT, ADDRESS);
    private static final MethodHandle ON_CHUNK;

    static {
        try {
            ON_CHUNK = MethodHandles.lookup().findStatic(EspeakNg.class, "onChunk", MethodType.methodType(
                    int.class, StreamState.class, MemorySegment.class, long.class, int.class, MemorySegment.class));
        } catch (ReflectiveOperationException e) {
            throw new ExceptionInInitializerError(e);
        }
    }

    private static SymbolLookup loadLibrary() {
        Arena global = Arena.global();
        String explicit = System.getProperty("espeakng.library");
        if (explicit != null) {
            return SymbolLookup.libraryLookup(Path.of(explicit), global);
        }
        String file = System.mapLibraryName("espeak_ng_rs");
        for (String dir : System.getProperty("java.library.path", "").split(java.io.File.pathSeparator)) {
            Path p = Path.of(dir.isEmpty() ? "." : dir, file);
            if (Files.isRegularFile(p)) {
                return SymbolLookup.libraryLookup(p, global);
            }
        }
        return SymbolLookup.libraryLookup(file, global);
    }

    private static MethodHandle fn(String name, FunctionDescriptor desc) {
        MemorySegment sym = LIB.find(name).orElseThrow(() -> new UnsatisfiedLinkError(name));
        return LINKER.downcallHandle(sym, desc);
    }

    private static String cString(MemorySegment p) {
        return p.reinterpret(Long.MAX_VALUE).getString(0);
    }

    private static MemorySegment cString(Arena arena, String s) {
        return s == null ? MemorySegment.NULL : arena.allocateFrom(s);
    }

    private static EspeakException lastError(int status) {
        try {
            return new EspeakException(status, cString((MemorySegment) LAST_ERROR.invokeExact()));
        } catch (Throwable t) {
            return new EspeakException(status, "espeak-ng error");
        }
    }

    private static void check(int status) {
        if (status != OK) {
            throw lastError(status);
        }
    }

    private static RuntimeException rethrow(Throwable t) {
        if (t instanceof RuntimeException r) return r;
        if (t instanceof Error e) throw e;
        return new RuntimeException(t);
    }

    private static short[] samples(MemorySegment p, long n) {
        return p.reinterpret(n * 2).toArray(JAVA_SHORT);
    }

    // ---------------------------------------------------------------------------------------
    // Library
    // ---------------------------------------------------------------------------------------

    /** The library version. */
    public static String version() {
        try {
            return cString((MemorySegment) VERSION.invokeExact());
        } catch (Throwable t) {
            throw rethrow(t);
        }
    }

    /** Whether every language's data is built in. */
    public static boolean hasBundledData() {
        try {
            return (int) HAS_BUNDLED.invokeExact() != 0;
        } catch (Throwable t) {
            throw rethrow(t);
        }
    }

    /** Serve {@code data} as the data file at {@code path}, from memory, ahead of the disk. */
    public static void addDataFile(String path, byte[] data) {
        try (Arena a = Arena.ofConfined()) {
            MemorySegment bytes = a.allocate(Math.max(1, data.length));
            MemorySegment.copy(data, 0, bytes, JAVA_BYTE, 0, data.length);
            check((int) ADD_DATA_FILE.invokeExact(a.allocateFrom(path), bytes, (long) data.length));
        } catch (Throwable t) {
            throw rethrow(t);
        }
    }

    /** The voices under {@code dataDir} ({@code null} for the bundled data). */
    public static List<Voice> listVoices(String dataDir) {
        try (Arena a = Arena.ofConfined()) {
            MemorySegment out = a.allocate(ADDRESS), n = a.allocate(JAVA_LONG);
            check((int) LIST_VOICES.invokeExact(cString(a, dataDir), out, n));
            long count = n.get(JAVA_LONG, 0);
            MemorySegment list = out.get(ADDRESS, 0).reinterpret(count * VOICE.byteSize());
            try {
                List<Voice> voices = new ArrayList<>((int) count);
                for (long i = 0; i < count; i++) {
                    MemorySegment v = list.asSlice(i * VOICE.byteSize(), VOICE);
                    voices.add(new Voice(cString(v.get(ADDRESS, 0)), cString(v.get(ADDRESS, 8)),
                            cString(v.get(ADDRESS, 16)), (char) v.get(JAVA_BYTE, 24),
                            Byte.toUnsignedInt(v.get(JAVA_BYTE, 25))));
                }
                return voices;
            } finally {
                VOICES_FREE.invokeExact(list, count);
            }
        } catch (Throwable t) {
            throw rethrow(t);
        }
    }

    /** The voices in the bundled data. */
    public static List<Voice> listVoices() {
        return listVoices(null);
    }

    // ---------------------------------------------------------------------------------------
    // Engine
    // ---------------------------------------------------------------------------------------

    private MemorySegment engine;

    /** An engine for {@code voice} ({@code en}, {@code en-us}, {@code de}, {@code en+f3}, …),
     *  reading data from {@code dataDir} ({@code null} for the bundled data). */
    public EspeakNg(String voice, String dataDir) {
        try (Arena a = Arena.ofConfined()) {
            engine = (MemorySegment) ENGINE_NEW.invokeExact(a.allocateFrom(voice), cString(a, dataDir));
        } catch (Throwable t) {
            throw rethrow(t);
        }
        if (engine.equals(MemorySegment.NULL)) {
            throw lastError(OTHER);
        }
    }

    /** An engine for {@code voice} on the bundled data. */
    public EspeakNg(String voice) {
        this(voice, null);
    }

    /** An English engine on the bundled data. */
    public EspeakNg() {
        this("en", null);
    }

    private MemorySegment handle() {
        if (engine == null) {
            throw new IllegalStateException("engine is closed");
        }
        return engine;
    }

    /** Release the engine. Safe to call more than once. */
    @Override
    public synchronized void close() {
        if (engine != null) {
            try {
                ENGINE_FREE.invokeExact(engine);
            } catch (Throwable t) {
                throw rethrow(t);
            }
            engine = null;
        }
    }

    /** Switch to another voice. */
    public synchronized void setVoice(String voice) {
        try (Arena a = Arena.ofConfined()) {
            check((int) SET_VOICE.invokeExact(handle(), a.allocateFrom(voice)));
        } catch (Throwable t) {
            throw rethrow(t);
        }
    }

    /** Set a speech parameter. */
    public synchronized void setParameter(Parameter p, int value) {
        try {
            check((int) SET_PARAMETER.invokeExact(handle(), p.code, value));
        } catch (Throwable t) {
            throw rethrow(t);
        }
    }

    /** The current value of a speech parameter. */
    public synchronized int getParameter(Parameter p) {
        try {
            return (int) GET_PARAMETER.invokeExact(handle(), p.code);
        } catch (Throwable t) {
            throw rethrow(t);
        }
    }

    /** Apply a voice preset — {@code default} (eSpeak NG's own voice), {@code natural},
     *  {@code clear}, {@code warm} or {@code female}: a variant, rate, intonation and word gap. */
    public synchronized void setPreset(String name) {
        try (Arena a = Arena.ofConfined()) {
            check((int) SET_PRESET.invokeExact(handle(), a.allocateFrom(name)));
        } catch (Throwable t) {
            throw rethrow(t);
        }
    }

    /** The sample rate of the audio, in Hz. */
    public synchronized int sampleRate() {
        try {
            return (int) SAMPLE_RATE.invokeExact(handle());
        } catch (Throwable t) {
            throw rethrow(t);
        }
    }

    /** The IPA transcription of {@code text}. */
    public synchronized String textToPhonemes(String text) {
        try (Arena a = Arena.ofConfined()) {
            MemorySegment p = (MemorySegment) TEXT_TO_PHONEMES.invokeExact(handle(), a.allocateFrom(text));
            if (p.equals(MemorySegment.NULL)) {
                throw lastError(OTHER);
            }
            try {
                return cString(p);
            } finally {
                STRING_FREE.invokeExact(p);
            }
        } catch (Throwable t) {
            throw rethrow(t);
        }
    }

    /** {@code text} as 16-bit mono PCM at {@link #sampleRate()}. */
    public synchronized short[] synth(String text) {
        try (Arena a = Arena.ofConfined()) {
            MemorySegment out = a.allocate(ADDRESS), n = a.allocate(JAVA_LONG);
            check((int) SYNTH.invokeExact(handle(), a.allocateFrom(text), out, n, MemorySegment.NULL));
            MemorySegment p = out.get(ADDRESS, 0);
            long len = n.get(JAVA_LONG, 0);
            try {
                return samples(p, len);
            } finally {
                SAMPLES_FREE.invokeExact(p, len);
            }
        } catch (Throwable t) {
            throw rethrow(t);
        }
    }

    /** {@link #synth} plus one {@link WordEvent} per spoken word. */
    public synchronized SynthResult synthWithWordEvents(String text) {
        try (Arena a = Arena.ofConfined()) {
            MemorySegment out = a.allocate(ADDRESS), n = a.allocate(JAVA_LONG);
            MemorySegment evOut = a.allocate(ADDRESS), evN = a.allocate(JAVA_LONG);
            check((int) SYNTH_WORDS.invokeExact(handle(), a.allocateFrom(text), out, n,
                    MemorySegment.NULL, evOut, evN));
            MemorySegment p = out.get(ADDRESS, 0);
            long len = n.get(JAVA_LONG, 0);
            long count = evN.get(JAVA_LONG, 0);
            MemorySegment ev = evOut.get(ADDRESS, 0).reinterpret(count * WORD_EVENT.byteSize());
            try {
                List<WordEvent> words = new ArrayList<>((int) count);
                for (long i = 0; i < count; i++) {
                    MemorySegment w = ev.asSlice(i * WORD_EVENT.byteSize(), WORD_EVENT);
                    words.add(new WordEvent(w.get(JAVA_INT, 0), w.get(JAVA_LONG, 8), w.get(JAVA_LONG, 16),
                            w.get(JAVA_LONG, 24), w.get(JAVA_LONG, 32), w.get(JAVA_INT, 40), w.get(JAVA_INT, 44)));
                }
                return new SynthResult(samples(p, len), words);
            } finally {
                SAMPLES_FREE.invokeExact(p, len);
                WORD_EVENTS_FREE.invokeExact(ev, count);
            }
        } catch (Throwable t) {
            throw rethrow(t);
        }
    }

    private static final class StreamState {
        final ChunkListener listener;
        Throwable error;

        StreamState(ChunkListener listener) {
            this.listener = listener;
        }
    }

    private static int onChunk(StreamState state, MemorySegment samples, long len, int isFinal, MemorySegment user) {
        try {
            return state.listener.onChunk(samples(samples, len), isFinal != 0) ? 1 : 0;
        } catch (Throwable t) {
            // Must not unwind through the native frames.
            state.error = t;
            return 1;
        }
    }

    /**
     * Calls {@code listener} with each chunk of audio as soon as it is rendered; the chunks add up to
     * {@link #synth}. Returns {@code false} if the listener stopped it. An exception from the listener
     * is rethrown; the listener must not use this engine.
     */
    public synchronized boolean synthStreaming(String text, ChunkListener listener) {
        StreamState state = new StreamState(listener);
        int status;
        try (Arena a = Arena.ofConfined()) {
            MemorySegment stub = LINKER.upcallStub(
                    MethodHandles.insertArguments(ON_CHUNK, 0, state), CHUNK_CALLBACK, a);
            status = (int) SYNTH_STREAMING.invokeExact(handle(), a.allocateFrom(text), stub, MemorySegment.NULL);
        } catch (Throwable t) {
            throw rethrow(t);
        }
        if (state.error != null) {
            throw rethrow(state.error);
        }
        if (status == STOPPED) {
            return false;
        }
        check(status);
        return true;
    }
}
