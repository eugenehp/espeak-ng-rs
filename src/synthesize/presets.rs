//! Voice presets: eSpeak NG's own settings — a voice variant, rate, pitch
//! range and word gap — chosen together under a name.

/// A named set of voice settings — a variant, rate, intonation and word gap —
/// applied with [`EspeakNg::apply_preset`](crate::EspeakNg::apply_preset).
/// [`Preset::Default`] is eSpeak NG's own voice.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Preset {
    /// eSpeak NG's defaults: no variant, 175 wpm, pitch 50, range 50.
    Default,
    /// A calmer pace and livelier intonation.
    Natural,
    /// For listening at length (screen readers, long documents): a little
    /// slower, with clear word boundaries.
    Clear,
    /// [`Natural`](Preset::Natural) on eSpeak NG's lower `m1` voice.
    Warm,
    /// [`Natural`](Preset::Natural) on eSpeak NG's `f2` voice.
    Female,
}

/// What a [`Preset`] sets.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PresetSettings {
    /// A voice variant from `voices/!v` (`m3`, `klatt4`, …), or none.
    pub variant: Option<&'static str>,
    /// Words per minute.
    pub rate: i32,
    /// Base pitch, 0–100.
    pub pitch: i32,
    /// Pitch range, 0–100.
    pub range: i32,
    /// Pause between words, in 10 ms units.
    pub word_gap: i32,
}

impl Preset {
    /// Every preset, in order.
    pub const ALL: [Preset; 5] = [
        Preset::Default,
        Preset::Natural,
        Preset::Clear,
        Preset::Warm,
        Preset::Female,
    ];

    /// The settings this preset applies.
    pub fn settings(self) -> PresetSettings {
        match self {
            Preset::Default => PresetSettings {
                variant: None,
                rate: 175,
                pitch: 50,
                range: 50,
                word_gap: 0,
            },
            Preset::Natural => PresetSettings {
                variant: None,
                rate: 165,
                pitch: 50,
                range: 65,
                word_gap: 0,
            },
            Preset::Clear => PresetSettings {
                variant: None,
                rate: 160,
                pitch: 50,
                range: 55,
                word_gap: 1,
            },
            Preset::Warm => PresetSettings {
                variant: Some("m1"),
                ..Preset::Natural.settings()
            },
            Preset::Female => PresetSettings {
                variant: Some("f2"),
                ..Preset::Natural.settings()
            },
        }
    }

    /// The preset's name: `default`, `natural`, `clear`, `warm`, `female`.
    pub fn name(self) -> &'static str {
        match self {
            Preset::Default => "default",
            Preset::Natural => "natural",
            Preset::Clear => "clear",
            Preset::Warm => "warm",
            Preset::Female => "female",
        }
    }

    /// The preset with this name (any case).
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|p| p.name().eq_ignore_ascii_case(name))
    }
}
