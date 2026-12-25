package io.github.eugenehp.espeakng;

import static org.junit.jupiter.api.Assertions.*;

import java.util.ArrayList;
import java.util.List;
import org.junit.jupiter.api.Test;

class EspeakNgTest {
    @Test
    void version() {
        assertEquals("0.4.0", EspeakNg.version());
        assertTrue(EspeakNg.hasBundledData());
    }

    @Test
    void phonemes() {
        try (var tts = new EspeakNg("en")) {
            assertEquals("həlˈəʊ wˈɜːld", tts.textToPhonemes("hello world"));
            tts.setVoice("de");
            assertEquals("ʃˈøːn", tts.textToPhonemes("schön"));
        }
    }

    @Test
    void parameters() {
        try (var tts = new EspeakNg()) {
            tts.setParameter(EspeakNg.Parameter.RATE, 220);
            assertEquals(220, tts.getParameter(EspeakNg.Parameter.RATE));
            assertEquals(100, tts.getParameter(EspeakNg.Parameter.VOLUME));
        }
    }

    @Test
    void synthAndStreaming() {
        try (var tts = new EspeakNg()) {
            String text = "One. Two, three. Four?";
            short[] pcm = tts.synth(text);
            assertEquals(22050, tts.sampleRate());
            assertTrue(pcm.length > 5000);
            List<Short> streamed = new ArrayList<>();
            int[] chunks = {0};
            assertTrue(tts.synthStreaming(text, (c, f) -> {
                for (short s : c) streamed.add(s);
                chunks[0]++;
                return false;
            }));
            assertTrue(chunks[0] > 1);
            short[] joined = new short[streamed.size()];
            for (int i = 0; i < joined.length; i++) joined[i] = streamed.get(i);
            assertArrayEquals(pcm, joined);
            assertFalse(tts.synthStreaming(text, (c, f) -> true));
            var e = assertThrows(IllegalStateException.class,
                    () -> tts.synthStreaming(text, (c, f) -> { throw new IllegalStateException("boom"); }));
            assertEquals("boom", e.getMessage());
            assertFalse(tts.textToPhonemes("ok").isEmpty());
        }
    }

    @Test
    void wordEvents() {
        String text = "Schöne Grüße aus Köln.";
        try (var tts = new EspeakNg("de")) {
            var r = tts.synthWithWordEvents(text);
            assertEquals(List.of("Schöne", "Grüße", "aus", "Köln"),
                    r.words().stream().map(w -> w.textIn(text)).toList());
        }
    }

    @Test
    void presets() {
        try (var tts = new EspeakNg()) {
            short[] plain = tts.synth("Hello world.");
            tts.setPreset("natural");
            assertEquals(165, tts.getParameter(EspeakNg.Parameter.RATE));
            assertFalse(java.util.Arrays.equals(plain, tts.synth("Hello world.")));
            assertThrows(EspeakException.class, () -> tts.setPreset("robot"));
            tts.setPreset("default");
            assertArrayEquals(plain, tts.synth("Hello world."));
        }
    }

    @Test
    void voicesAndErrors() {
        var voices = EspeakNg.listVoices();
        assertTrue(voices.size() > 100);
        assertTrue(voices.stream().anyMatch(v -> v.language().equals("en-us")));
        var e = assertThrows(EspeakException.class, () -> new EspeakNg("en", "/no/such/dir"));
        assertTrue(e.getMessage().contains("/no/such/dir"));
        var tts = new EspeakNg();
        tts.close();
        tts.close();
        assertThrows(IllegalStateException.class, () -> tts.textToPhonemes("x"));
    }
}
