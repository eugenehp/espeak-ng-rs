import pytest

import espeak_ng
from espeak_ng import EspeakNg


def test_presets():
    assert espeak_ng.presets() == ["default", "natural", "clear", "warm", "female"]
    plain = EspeakNg("en")
    natural = EspeakNg("en", preset="natural")
    assert natural.rate == 165
    assert natural.synth("Hello world.") != plain.synth("Hello world.")
    natural.set_preset("default")
    assert natural.synth("Hello world.") == plain.synth("Hello world.")


def test_explicit_settings_win():
    assert EspeakNg("en", preset="natural", rate=200).rate == 200
    with pytest.raises(ValueError):
        EspeakNg("en", preset="robot")
