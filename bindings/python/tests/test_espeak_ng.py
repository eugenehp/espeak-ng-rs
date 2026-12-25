import threading
import wave
import io

import pytest

import espeak_ng
from espeak_ng import EspeakNg


def test_version_and_data():
    assert espeak_ng.__version__ == "0.4.0"
    assert espeak_ng.HAS_BUNDLED_DATA


def test_ipa():
    assert EspeakNg("en").text_to_phonemes("hello world") == "həlˈəʊ wˈɜːld"
    assert espeak_ng.text_to_ipa("schön", "de") == "ʃˈøːn"


def test_parameters():
    tts = EspeakNg("en", rate=200, pitch=60)
    assert (tts.rate, tts.pitch, tts.volume) == (200, 60, 100)
    tts.rate = 120
    assert tts.rate == 120
    slow = len(tts.synth("Hello world."))
    tts.rate = 300
    assert len(tts.synth("Hello world.")) < slow
    tts.voice = "de"
    assert tts.voice == "de"


def test_synth_and_wav():
    tts = EspeakNg("en")
    pcm = tts.synth("Hello world.")
    assert tts.sample_rate == 22050
    assert len(pcm) > 10_000 and len(pcm) % 2 == 0
    with wave.open(io.BytesIO(tts.synth_wav("Hello world."))) as w:
        assert (w.getnchannels(), w.getsampwidth(), w.getframerate()) == (1, 2, 22050)
        assert w.readframes(w.getnframes()) == pcm


def test_stream_matches_synth():
    tts = EspeakNg("en")
    text = "One. Two, three. Four?"
    chunks = list(tts.stream(text))
    assert len(chunks) > 1
    assert b"".join(chunks) == tts.synth(text)


def test_stream_closed_early():
    tts = EspeakNg("en")
    it = tts.stream("One. Two. Three. Four. Five. Six.")
    next(it)
    it.close()  # must not hang
    assert tts.text_to_phonemes("ok")  # engine usable afterwards


def test_streaming_callback_stop_and_errors():
    tts = EspeakNg("en")
    seen = []
    assert tts.synth_streaming("One. Two. Three.", lambda c, f: seen.append(c) or True) is False
    assert len(seen) == 1

    def boom(chunk, final):
        raise KeyError("boom")

    with pytest.raises(KeyError):
        tts.synth_streaming("One. Two.", boom)


def test_word_events_use_character_offsets():
    text = "Schöne Grüße aus Köln."
    pcm, words = EspeakNg("de").synth_with_word_events(text)
    assert [w.text for w in words] == ["Schöne", "Grüße", "aus", "Köln"]
    for w in words:
        assert text[w.offset : w.offset + w.length] == w.text
        assert w.start_ms <= w.end_ms
    assert words[-1].end_sample <= len(pcm) // 2


def test_voices():
    voices = espeak_ng.list_voices()
    assert len(voices) > 100
    en = [v for v in voices if v.language == "en-us"]
    assert en and en[0].name


def test_errors():
    with pytest.raises(FileNotFoundError):
        EspeakNg("en", data_dir="/no/such/dir")


def test_threads_run_in_parallel():
    results = {}

    def work(i):
        results[i] = len(EspeakNg("en").synth("Parallel synthesis works."))

    threads = [threading.Thread(target=work, args=(i,)) for i in range(4)]
    for t in threads:
        t.start()
    for t in threads:
        t.join()
    assert len(set(results.values())) == 1


def test_memory_data(tmp_path):
    # Files added in memory are found under the path they were given.
    espeak_ng.add_data_file("/espeak-py-test/hello.txt", b"hi")
    assert EspeakNg("en", data_dir="/espeak-py-test")  # the directory now exists
