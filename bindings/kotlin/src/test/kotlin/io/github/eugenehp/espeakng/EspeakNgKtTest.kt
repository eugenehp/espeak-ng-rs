package io.github.eugenehp.espeakng

import kotlin.test.Test
import kotlin.test.assertContentEquals
import kotlin.test.assertEquals
import kotlin.test.assertTrue
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.flow.toList
import kotlinx.coroutines.runBlocking

class EspeakNgKtTest {
    @Test
    fun properties() = EspeakNg("en") { rate = 220; pitch = 60 }.use { tts ->
        assertEquals(listOf(220, 60, 100), listOf(tts.rate, tts.pitch, tts.volume))
        assertEquals("həlˈəʊ wˈɜːld", tts.textToPhonemes("hello world"))
    }

    @Test
    fun streamMatchesSynth() = runBlocking {
        EspeakNg("en").use { tts ->
            val text = "One. Two, three. Four?"
            val chunks = tts.stream(text).toList()
            assertTrue(chunks.size > 1)
            assertContentEquals(tts.synth(text), chunks.reduce { a, b -> a + b })
            // Taking only the first chunk cancels the rest of the rendering.
            assertTrue(tts.stream("One. Two. Three. Four.").first().isNotEmpty())
            assertTrue(tts.textToPhonemes("ok").isNotEmpty())
        }
    }

    @Test
    fun presets() = EspeakNg("en").use { tts ->
        val plain = tts.synth("Hello world.")
        tts.setPreset("warm")
        assertEquals(165, tts.rate)
        assertTrue(!plain.contentEquals(tts.synth("Hello world.")))
        EspeakNg("en") { setPreset("natural"); rate = 190 }.use { assertEquals(190, it.rate) }
    }

    @Test
    fun wordsByStringIndex() = EspeakNg("de").use { tts ->
        val text = "Schöne Grüße aus Köln."
        val (_, words) = tts.synthWords(text)
        assertEquals(listOf("Schöne", "Grüße", "aus", "Köln"), words.map { it.text })
        words.forEach { assertEquals(it.text, text.substring(it.range)) }
    }
}
