# frozen_string_literal: true

# eSpeak NG text-to-speech in pure Rust (espeak-ng-rs), through its C ABI.
#
#   tts = EspeakNg::Engine.new("en")
#   tts.text_to_phonemes("hello world")   # => "həlˈəʊ wˈɜːld"
#   pcm = tts.synth("Hello world.")        # Array of Integer samples at tts.sample_rate
#
# The native library is found through ESPEAK_NG_RS_LIB (a full path), next to
# this file, or in ../target/release of a source checkout.

require "fiddle"
require "fiddle/import"
require "monitor"

module EspeakNg
  VERSION = "0.4.0"

  # A failed call: the library's status code and message.
  class Error < StandardError
    attr_reader :status

    def initialize(status, message)
      @status = status
      super(message)
    end
  end

  # One spoken word: its byte span in the UTF-8 text and where it falls in the audio.
  WordEvent = Struct.new(:index, :byte_offset, :byte_length, :start_sample, :end_sample,
                         :start_ms, :end_ms) do
    # The word, cut out of the text it was spoken from.
    def text_in(text)
      text.b[byte_offset, byte_length].force_encoding(Encoding::UTF_8)
    end
  end

  # One installed voice; gender is "M", "F" or nil, age nil when unknown.
  Voice = Struct.new(:name, :language, :identifier, :gender, :age)

  # Speech parameters, numbered as C eSpeak NG's espeak_PARAMETER.
  PARAMETERS = { rate: 1, volume: 2, pitch: 3, range: 4, punctuation: 5, capitals: 6, word_gap: 7 }.freeze

  module Native # :nodoc:
    extend Fiddle::Importer

    def self.library_path
      name = case RbConfig::CONFIG["host_os"]
             when /darwin/ then "libespeak_ng_rs.dylib"
             when /mswin|mingw/ then "espeak_ng_rs.dll"
             else "libespeak_ng_rs.so"
             end
      [ENV["ESPEAK_NG_RS_LIB"],
       File.join(__dir__, name),
       File.expand_path("../../target/release/#{name}", __dir__)].compact.find { |p| File.exist?(p) } || name
    end

    dlload library_path

    typealias "size_t", "uintptr_t"
    typealias "EspeakRsStatus", "int"

    extern "const char *espeak_rs_version(void)"
    extern "const char *espeak_rs_last_error(void)"
    extern "int espeak_rs_has_bundled_data(void)"
    extern "EspeakRsStatus espeak_rs_add_data_file(const char *, const void *, size_t)"
    extern "void *espeak_rs_engine_new(const char *, const char *)"
    extern "void espeak_rs_engine_free(void *)"
    extern "EspeakRsStatus espeak_rs_set_voice(void *, const char *)"
    extern "EspeakRsStatus espeak_rs_set_parameter(void *, int, int)"
    extern "int espeak_rs_get_parameter(void *, int)"
    extern "EspeakRsStatus espeak_rs_set_preset(void *, const char *)"
    extern "unsigned int espeak_rs_sample_rate(void *)"
    extern "char *espeak_rs_text_to_phonemes(void *, const char *)"
    extern "EspeakRsStatus espeak_rs_synth(void *, const char *, void *, void *, void *)"
    extern "EspeakRsStatus espeak_rs_synth_with_word_events(void *, const char *, void *, void *, void *, void *, void *)"
    extern "EspeakRsStatus espeak_rs_synth_streaming(void *, const char *, void *, void *)"
    extern "EspeakRsStatus espeak_rs_list_voices(const char *, void *, void *)"
    extern "void espeak_rs_string_free(char *)"
    extern "void espeak_rs_samples_free(void *, size_t)"
    extern "void espeak_rs_word_events_free(void *, size_t)"
    extern "void espeak_rs_voices_free(void *, size_t)"

    OK = 0
    OTHER = 6
    STOPPED = 8
    PTR = Fiddle::SIZEOF_VOIDP
    WORD_EVENT_SIZE = 48 # u32 index (+4 padding), 4 x size_t, 2 x u32
    VOICE_SIZE = 3 * PTR + 8 # 3 pointers, char gender, u8 age, padding

    def self.error(status)
      Error.new(status, espeak_rs_last_error.to_s.force_encoding(Encoding::UTF_8))
    end

    def self.check(status)
      raise error(status) unless status == OK
    end

    # A pointer-sized out-parameter.
    def self.out
      Fiddle::Pointer.malloc(PTR, Fiddle::RUBY_FREE)
    end

    def self.read_ptr(out) = out[0, PTR].unpack1("J")

    def self.samples(ptr, len)
      len.zero? ? [] : Fiddle::Pointer.new(ptr)[0, len * 2].unpack("s<*")
    end
  end

  # The library version.
  def self.version = Native.espeak_rs_version.to_s

  # Whether every language's data is built in.
  def self.bundled_data? = Native.espeak_rs_has_bundled_data != 0

  # Serve +data+ as the data file at +path+, from memory, ahead of the disk.
  def self.add_data_file(path, data)
    Native.check(Native.espeak_rs_add_data_file(path, data.b, data.bytesize))
  end

  # The voices under +data_dir+ (nil for the bundled data).
  def self.list_voices(data_dir = nil)
    list = Native.out
    n = Native.out
    Native.check(Native.espeak_rs_list_voices(data_dir, list, n))
    ptr = Native.read_ptr(list)
    count = Native.read_ptr(n)
    begin
      raw = count.zero? ? "".b : Fiddle::Pointer.new(ptr)[0, count * Native::VOICE_SIZE]
      Array.new(count) do |i|
        rec = raw.byteslice(i * Native::VOICE_SIZE, Native::VOICE_SIZE)
        name, lang, ident = rec.unpack("J3").map { |p| Fiddle::Pointer.new(p).to_s.force_encoding(Encoding::UTF_8) }
        gender, age = rec.byteslice(3 * Native::PTR, 2).unpack("CC")
        Voice.new(name, lang, ident, gender.zero? ? nil : gender.chr, age.zero? ? nil : age)
      end
    ensure
      Native.espeak_rs_voices_free(ptr, count)
    end
  end

  # A text-to-speech engine: a voice, its parameters and its data. Calls on one
  # engine are serialised.
  class Engine
    # An engine for +voice+ ("en", "en-us", "de", "en+f3", ...); a nil
    # +data_dir+ means the bundled data.
    def initialize(voice = "en", data_dir = nil, preset: nil, **params)
      ptr = Native.espeak_rs_engine_new(voice, data_dir)
      raise Native.error(Native::OTHER) if ptr.null?

      @ptr = ptr
      @lock = Monitor.new
      ObjectSpace.define_finalizer(self, self.class.releaser(ptr.to_i))
      self.preset = preset if preset
      params.each { |k, v| self[k] = v }
    end

    def self.releaser(addr) # :nodoc:
      proc { Native.espeak_rs_engine_free(addr) }
    end

    # Any speech parameter, by name (:rate, :pitch, :volume, :range, :word_gap, ...).
    def [](param) = sync { Native.espeak_rs_get_parameter(@ptr, code(param)) }

    def []=(param, value)
      sync { Native.check(Native.espeak_rs_set_parameter(@ptr, code(param), Integer(value))) }
    end

    %i[rate pitch volume range word_gap].each do |p|
      define_method(p) { self[p] }
      define_method(:"#{p}=") { |v| self[p] = v }
    end

    # Apply a voice preset — "default" (eSpeak NG's own voice), "natural",
    # "clear", "warm" or "female": a variant, rate, intonation and word gap.
    def preset=(name)
      sync { Native.check(Native.espeak_rs_set_preset(@ptr, name.to_s)) }
    end

    # The sample rate of the audio, in Hz.
    def sample_rate = sync { Native.espeak_rs_sample_rate(@ptr) }

    # Switch to another voice.
    def voice=(voice)
      sync { Native.check(Native.espeak_rs_set_voice(@ptr, voice)) }
    end

    # The IPA transcription of +text+.
    def text_to_phonemes(text)
      sync do
        p = Native.espeak_rs_text_to_phonemes(@ptr, text)
        raise Native.error(Native::OTHER) if p.null?

        begin
          p.to_s.force_encoding(Encoding::UTF_8)
        ensure
          Native.espeak_rs_string_free(p)
        end
      end
    end

    # +text+ as 16-bit mono PCM (an Array of Integers) at #sample_rate.
    def synth(text)
      sync do
        out = Native.out
        n = Native.out
        Native.check(Native.espeak_rs_synth(@ptr, text, out, n, nil))
        ptr = Native.read_ptr(out)
        len = Native.read_ptr(n)
        begin
          Native.samples(ptr, len)
        ensure
          Native.espeak_rs_samples_free(ptr, len)
        end
      end
    end

    # #synth plus one WordEvent per spoken word: [samples, words].
    def synth_with_word_events(text)
      sync do
        out, n, ev, ev_n = Array.new(4) { Native.out }
        Native.check(Native.espeak_rs_synth_with_word_events(@ptr, text, out, n, nil, ev, ev_n))
        ptr = Native.read_ptr(out)
        len = Native.read_ptr(n)
        ev_ptr = Native.read_ptr(ev)
        count = Native.read_ptr(ev_n)
        begin
          raw = count.zero? ? "".b : Fiddle::Pointer.new(ev_ptr)[0, count * Native::WORD_EVENT_SIZE]
          words = Array.new(count) do |i|
            index, _pad, off, blen, s0, s1, ms0, ms1 =
              raw.byteslice(i * Native::WORD_EVENT_SIZE, Native::WORD_EVENT_SIZE).unpack("L<L<Q<4L<2")
            WordEvent.new(index, off, blen, s0, s1, ms0, ms1)
          end
          [Native.samples(ptr, len), words]
        ensure
          Native.espeak_rs_samples_free(ptr, len)
          Native.espeak_rs_word_events_free(ev_ptr, count)
        end
      end
    end

    # Yields each chunk of audio (an Array of Integers) and whether it is the
    # last, as soon as it is rendered; the chunks add up to #synth. Return
    # (or `next`) a truthy value from the block to stop early. Returns false
    # if stopped. An exception in the block is re-raised.
    def synth_streaming(text, &block)
      raise ArgumentError, "a block is required" unless block

      error = nil
      callback = Fiddle::Closure::BlockCaller.new(
        Fiddle::TYPE_INT, [Fiddle::TYPE_VOIDP, Fiddle::TYPE_UINTPTR_T, Fiddle::TYPE_INT, Fiddle::TYPE_VOIDP]
      ) do |samples, len, is_final, _user|
        block.call(Native.samples(samples.to_i, len), is_final != 0) ? 1 : 0
      rescue Exception => e # rubocop:disable Lint/RescueException -- must not unwind into native code
        error = e
        1
      end
      status = sync { Native.espeak_rs_synth_streaming(@ptr, text, callback, nil) }
      raise error if error
      return false if status == Native::STOPPED

      Native.check(status)
      true
    ensure
      callback&.free
    end

    private

    def sync(&) = @lock.synchronize(&)

    def code(param)
      PARAMETERS.fetch(param.to_sym) { raise ArgumentError, "unknown parameter #{param.inspect}" }
    end
  end

  # The IPA transcription of +text+ in +voice+.
  def self.text_to_ipa(text, voice = "en") = Engine.new(voice).text_to_phonemes(text)
end
