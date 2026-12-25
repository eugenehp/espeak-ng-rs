// Kotlin extensions for the espeak-ng Java binding.
//
//     EspeakNg("en").use { tts ->
//         tts.rate = 190
//         println(tts.textToPhonemes("hello world"))   // həlˈəʊ wˈɜːld
//         tts.stream("A long text…").collect { chunk -> player.write(chunk) }
//     }
@file:JvmName("EspeakNgKt")

package io.github.eugenehp.espeakng

import io.github.eugenehp.espeakng.EspeakNg.Parameter
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.channels.awaitClose
import kotlinx.coroutines.channels.trySendBlocking
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.buffer
import kotlinx.coroutines.flow.callbackFlow
import kotlinx.coroutines.flow.flowOn

/** Words per minute, 80–450 (default 175). */
var EspeakNg.rate: Int
    get() = getParameter(Parameter.RATE)
    set(v) = setParameter(Parameter.RATE, v)

/** Base pitch, 0–100 (default 50). */
var EspeakNg.pitch: Int
    get() = getParameter(Parameter.PITCH)
    set(v) = setParameter(Parameter.PITCH, v)

/** Volume, 0–200 (default 100). */
var EspeakNg.volume: Int
    get() = getParameter(Parameter.VOLUME)
    set(v) = setParameter(Parameter.VOLUME, v)

/** Pitch range, 0–100 (default 50). */
var EspeakNg.range: Int
    get() = getParameter(Parameter.RANGE)
    set(v) = setParameter(Parameter.RANGE, v)

/** Pause between words, in units of 10 ms. */
var EspeakNg.wordGap: Int
    get() = getParameter(Parameter.WORD_GAP)
    set(v) = setParameter(Parameter.WORD_GAP, v)

/** An engine for [voice] with its parameters set in one go. */
fun EspeakNg(
    voice: String = "en",
    dataDir: String? = null,
    configure: EspeakNg.() -> Unit,
): EspeakNg = EspeakNg(voice, dataDir).apply(configure)

/**
 * The audio of [text] as a cold [Flow] of PCM chunks, each emitted as soon as it is rendered
 * (together they equal [EspeakNg.synth]). Rendering runs on [Dispatchers.IO]; cancelling the
 * collector stops it. The engine must not be used by anything else while the flow runs.
 */
fun EspeakNg.stream(text: String): Flow<ShortArray> = callbackFlow {
    synthStreaming(text) { chunk, _ -> trySendBlocking(chunk).isFailure }
    close()
    awaitClose()
}.buffer(4).flowOn(Dispatchers.IO)

/** A spoken word with its span as Kotlin string indices. */
data class SpokenWord(val text: String, val range: IntRange, val startMs: Int, val endMs: Int)

/** [text]'s audio plus each spoken word, located by string index rather than UTF-8 byte. */
fun EspeakNg.synthWords(text: String): Pair<ShortArray, List<SpokenWord>> {
    val r = synthWithWordEvents(text)
    val utf8 = text.encodeToByteArray()
    fun index(byte: Long) = utf8.decodeToString(0, byte.toInt()).length
    val words = r.words().map { w ->
        val start = index(w.byteOffset())
        val end = index(w.byteOffset() + w.byteLength())
        SpokenWord(text.substring(start, end), start until end, w.startMs(), w.endMs())
    }
    return r.samples() to words
}
