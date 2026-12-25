//! Voice presets: named sets of eSpeak NG's own settings.

use std::path::Path;

use espeak_ng::{EspeakNg, Parameter, Preset};

fn engine(lang: &str) -> Option<EspeakNg> {
    let data = Path::new(env!("CARGO_MANIFEST_DIR")).join("espeak-ng-data");
    data.join("en_dict")
        .exists()
        .then(|| EspeakNg::with_data_dir(lang, &data).unwrap())
}

const TEXT: &str = "Hello there. This is a test, of the voice presets!";

#[test]
fn default_preset_is_the_default_voice() {
    let Some(plain) = engine("en-us") else { return };
    let (pcm, _) = plain.synth(TEXT).unwrap();
    let mut reset = engine("en-us").unwrap();
    reset.apply_preset(Preset::Natural);
    reset.apply_preset(Preset::Default);
    assert_eq!(reset.synth(TEXT).unwrap().0, pcm);
}

#[test]
fn presets_set_their_parameters() {
    let Some(base) = engine("en-us") else { return };
    let (pcm, _) = base.synth(TEXT).unwrap();
    for p in [Preset::Natural, Preset::Clear, Preset::Warm, Preset::Female] {
        let e = engine("en-us").unwrap().with_preset(p);
        let s = p.settings();
        assert_eq!(e.get_parameter(Parameter::Rate), s.rate, "{p:?}");
        assert_eq!(e.get_parameter(Parameter::Range), s.range, "{p:?}");
        assert_eq!(e.get_parameter(Parameter::WordGap), s.word_gap, "{p:?}");
        assert_eq!(e.current_voice().variant.as_deref(), s.variant, "{p:?}");
        assert_ne!(
            e.synth(TEXT).unwrap().0,
            pcm,
            "{p:?} sounds the same as the default"
        );
    }
}

#[test]
fn preset_names_and_variants() {
    for p in Preset::ALL {
        assert_eq!(Preset::from_name(p.name()), Some(p));
        assert_eq!(Preset::from_name(&p.name().to_uppercase()), Some(p));
    }
    assert_eq!(Preset::from_name("robot"), None);

    let Some(mut e) = engine("en-us+f3") else {
        return;
    };
    // A preset without a variant keeps the one chosen; one with a variant
    // replaces it; Default drops it.
    e.apply_preset(Preset::Natural);
    assert_eq!(e.current_voice().variant.as_deref(), Some("f3"));
    e.apply_preset(Preset::Warm);
    assert_eq!(e.current_voice().variant.as_deref(), Some("m1"));
    e.apply_preset(Preset::Default);
    assert_eq!(e.current_voice().variant, None);
}

#[test]
fn preset_streaming_adds_up_to_synth() {
    for p in [Preset::Natural, Preset::Female] {
        let Some(e) = engine("en-us") else { return };
        let e = e.with_preset(p);
        let (pcm, _) = e.synth(TEXT).unwrap();
        let mut chunks = Vec::new();
        let mut n = 0;
        e.synth_streaming(TEXT, |c, _| {
            chunks.extend_from_slice(c);
            n += 1;
            false
        })
        .unwrap();
        assert!(n > 1, "{p:?} streamed in {n} chunk(s)");
        assert_eq!(chunks, pcm, "{p:?}");
    }
}
