"""eSpeak NG text-to-speech in pure Rust.

>>> from espeak_ng import EspeakNg
>>> tts = EspeakNg("en")
>>> tts.text_to_phonemes("hello world")
'həlˈəʊ wˈɜːld'
>>> pcm = tts.synth("Hello world.")      # 16-bit mono PCM at tts.sample_rate
>>> open("hello.wav", "wb").write(tts.synth_wav("Hello world."))

Every language's data is bundled; pass ``data_dir`` to use another copy.
"""

from __future__ import annotations

import io
import queue
import threading
import wave
from typing import Iterator

from ._espeak_ng import (
    HAS_BUNDLED_DATA,
    EspeakError,
    Voice,
    WordEvent,
    __version__,
    add_data_file,
    list_voices,
    presets,
)
from ._espeak_ng import EspeakNg as _EspeakNg

__all__ = [
    "EspeakNg",
    "EspeakError",
    "Voice",
    "WordEvent",
    "HAS_BUNDLED_DATA",
    "__version__",
    "add_data_file",
    "list_voices",
    "presets",
    "text_to_ipa",
]


class EspeakNg(_EspeakNg):
    """A text-to-speech engine: a voice, its parameters and its data.

    ``EspeakNg(voice="en", data_dir=None, *, preset=None, rate=None,
    pitch=None, volume=None, range=None)``

    ``preset`` ("natural", "clear", "warm", "female", "default") sets a voice
    variant, rate, intonation and word gap together.
    """

    def synth_wav(self, text: str) -> bytes:
        """``text`` as a complete 16-bit mono WAV file."""
        buf = io.BytesIO()
        with wave.open(buf, "wb") as w:
            w.setnchannels(1)
            w.setsampwidth(2)
            w.setframerate(self.sample_rate)
            w.writeframes(self.synth(text))
        return buf.getvalue()

    def synth_numpy(self, text: str):
        """``text`` as a numpy ``int16`` array (needs numpy)."""
        import numpy

        return numpy.frombuffer(self.synth(text), dtype="<i2")

    def stream(self, text: str) -> Iterator[bytes]:
        """Yield chunks of PCM as they are rendered, the first after the first
        sentence; together they equal :meth:`synth`. Rendering runs on a
        background thread and stops if the iterator is closed early."""
        chunks: queue.Queue = queue.Queue(maxsize=4)
        done = object()
        closed = threading.Event()

        def put(item) -> bool:
            # Block while the consumer is behind, but notice it going away.
            while not closed.is_set():
                try:
                    chunks.put(item, timeout=0.1)
                    return False
                except queue.Full:
                    pass
            return True

        def run() -> None:
            try:
                self.synth_streaming(text, lambda pcm, _final: put(pcm))
                put(done)
            except BaseException as e:  # handed to the consumer
                put(e)

        worker = threading.Thread(target=run, daemon=True)
        worker.start()
        try:
            while True:
                item = chunks.get()
                if item is done:
                    return
                if isinstance(item, BaseException):
                    raise item
                yield item
        finally:
            closed.set()
            worker.join()


def text_to_ipa(text: str, voice: str = "en") -> str:
    """The IPA transcription of ``text`` in ``voice``."""
    return EspeakNg(voice).text_to_phonemes(text)
