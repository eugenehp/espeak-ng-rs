# frozen_string_literal: true

require "minitest/autorun"
require_relative "../lib/espeak_ng"

class TestEspeakNg < Minitest::Test
  def test_version
    assert_equal "0.4.0", EspeakNg.version
    assert EspeakNg.bundled_data?
  end

  def test_phonemes
    tts = EspeakNg::Engine.new("en")
    assert_equal "həlˈəʊ wˈɜːld", tts.text_to_phonemes("hello world")
    tts.voice = "de"
    assert_equal "ʃˈøːn", tts.text_to_phonemes("schön")
    assert_equal "ʃˈøːn", EspeakNg.text_to_ipa("schön", "de")
  end

  def test_parameters
    tts = EspeakNg::Engine.new("en", rate: 220, pitch: 60)
    assert_equal [220, 60, 100], [tts.rate, tts.pitch, tts.volume]
    assert_raises(ArgumentError) { tts[:nope] = 1 }
  end

  def test_synth_and_streaming
    tts = EspeakNg::Engine.new
    text = "One. Two, three. Four?"
    pcm = tts.synth(text)
    assert_equal 22_050, tts.sample_rate
    assert_operator pcm.size, :>, 5000
    chunks = []
    assert tts.synth_streaming(text) { |c, _final| chunks << c; false }
    assert_operator chunks.size, :>, 1
    assert_equal pcm, chunks.flatten
    refute tts.synth_streaming(text) { true }
    err = assert_raises(RuntimeError) { tts.synth_streaming(text) { raise "boom" } }
    assert_equal "boom", err.message
    refute_empty tts.text_to_phonemes("ok")
  end

  def test_word_events
    text = "Schöne Grüße aus Köln."
    _pcm, words = EspeakNg::Engine.new("de").synth_with_word_events(text)
    assert_equal %w[Schöne Grüße aus Köln], words.map { |w| w.text_in(text) }
  end

  def test_presets
    plain = EspeakNg::Engine.new("en")
    natural = EspeakNg::Engine.new("en", preset: "natural", rate: 190)
    assert_equal 190, natural.rate
    refute_equal plain.synth("Hello world."), natural.synth("Hello world.")
    assert_raises(EspeakNg::Error) { natural.preset = "robot" }
    natural.preset = "default"
    assert_equal plain.synth("Hello world."), natural.synth("Hello world.")
  end

  def test_voices_and_errors
    voices = EspeakNg.list_voices
    assert_operator voices.size, :>, 100
    assert(voices.any? { |v| v.language == "en-us" })
    err = assert_raises(EspeakNg::Error) { EspeakNg::Engine.new("en", "/no/such/dir") }
    assert_includes err.message, "/no/such/dir"
  end
end
