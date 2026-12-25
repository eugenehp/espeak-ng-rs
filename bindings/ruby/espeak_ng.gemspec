Gem::Specification.new do |s|
  s.name        = "espeak_ng"
  s.version     = "0.4.0"
  s.summary     = "eSpeak NG text-to-speech in pure Rust: text to IPA and 16-bit PCM"
  s.description = "Ruby bindings for espeak-ng-rs through its C ABI, with Fiddle. " \
                  "Every language's data is bundled in the native library."
  s.authors     = ["Eugene Hauptmann"]
  s.homepage    = "https://github.com/eugenehp/espeak-ng-rs"
  s.licenses    = ["MIT", "Apache-2.0"]
  s.files       = Dir["lib/**/*.rb"] + Dir["lib/**/*.{dylib,so,dll}"]
  s.required_ruby_version = ">= 3.0"
  s.add_dependency "fiddle", ">= 1.1"
end
