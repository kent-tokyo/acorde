"""Smoke tests for the acorde Python bindings (run with pytest after `maturin develop`)."""

from pathlib import Path

import pytest

import acorde

FIXTURES = Path(__file__).resolve().parents[3] / "tests" / "fixtures"

ABC = "X:1\nT:Scale\nM:4/4\nL:1/4\nK:C\nCDEF|GABc|cBAG|FEDC|]\n"


def test_version():
    assert acorde.__version__.count(".") == 2


def test_abc_roundtrip_and_render():
    score = acorde.Score.from_abc(ABC)
    assert score.title == "Scale"
    assert score.is_valid()
    assert score.statistics()["measure_count"] == 4
    assert score.render_svg().lstrip().startswith("<svg")
    assert "<svg" in score.render_svg({"width": 600, "interactive": True})
    assert "<svg" in score.render_preview_svg({"measures": 2})
    assert "K:" in score.to_abc()
    assert score.to_musicxml().startswith("<?xml")
    assert score.to_midi()[:4] == b"MThd"
    assert score.to_mscz()[:2] == b"PK"
    assert "<mei" in score.to_mei()


def test_json_and_dict():
    score = acorde.Score.from_abc(ABC)
    again = acorde.Score.from_json(score.to_json())
    assert again.to_abc() == score.to_abc()
    assert isinstance(score.to_dict(), dict)


def test_transpose():
    score = acorde.Score.from_abc(ABC)
    up = score.transpose(2)
    assert up.to_abc() != score.to_abc()
    assert up.transpose(-2).to_abc() == score.to_abc()


def test_analysis():
    score = acorde.Score.from_abc(ABC)
    analysis = score.analyze()
    assert isinstance(analysis, dict)
    assert isinstance(score.analyze_roman_numerals(key="C major"), list)
    assert isinstance(score.analyze_melody(), list)
    assert isinstance(score.estimate_keys(), list)
    # The default build ships without the learned models (see crates/analysis/MODELS.md).
    with pytest.raises(RuntimeError, match="learned-models"):
        score.analyze_cadences()
    assert isinstance(score.analyze_harmony(), list)
    assert score.chordify().is_valid()
    assert acorde.realize_roman_numeral("V7", "C major")["pitches"][0].startswith("G")
    assert acorde.scale_pitches("major", "D4")[:3] == ["D4", "E4", "F#4"]


def test_errors():
    with pytest.raises(acorde.AcordeError):
        acorde.Score.from_musicxml("<not-musicxml/>")
    with pytest.raises(acorde.AcordeError):
        acorde.Score.from_abc(ABC).analyze_roman_numerals(key="H major")
    with pytest.raises(ValueError):
        acorde.load("score.unknown")
    with pytest.raises(OSError):
        acorde.load("does-not-exist.abc")


@pytest.mark.parametrize(
    "name",
    ["freilachs_no_17.mscz", "chorale_excerpt.krn", "incipit_fields.pae", "interchange_subset.mei",
     "adjacent-tuplets.musicxml", "4_steps_in_31-et_on_c.mid", "alphatab_guitar_techniques.gp"],
)
def test_load_fixtures(name):
    path = FIXTURES / name
    if not path.exists():
        pytest.skip(f"fixture {name} not present")
    score = acorde.load(path)
    assert score.statistics()["measure_count"] > 0
    assert "<svg" in score.render_svg()


def test_load_nwctxt(tmp_path):
    path = tmp_path / "song.nwctxt"
    path.write_text("!NoteWorthyComposer(2.0)\n|AddStaff|Name:\"A\"\n|Note|Dur:4th|Pos:0\n")
    assert "<step>B</step>" in acorde.load(path).to_musicxml()


def test_save(tmp_path):
    score = acorde.Score.from_abc(ABC)
    for ext in ["svg", "musicxml", "mid", "abc", "mscz", "mscx", "mei", "json", "mxl", "ly", "krn", "mnx"]:
        out = tmp_path / f"out.{ext}"
        acorde.save(score, out)
        assert out.stat().st_size > 0
    assert acorde.load(tmp_path / "out.musicxml").statistics()["measure_count"] == 4
    assert acorde.load(tmp_path / "out.mid").statistics()["measure_count"] >= 4


def test_notes_table_and_jupyter_svg():
    score = acorde.Score.from_abc(ABC)
    rows = score.notes()
    assert [r["pitch"] for r in rows[:4]] == ["C4", "D4", "E4", "F4"]
    assert [r["onset"] for r in rows[:6]] == [0.0, 1.0, 2.0, 3.0, 4.0, 5.0]
    assert rows[4]["measure_index"] == 1 and rows[4]["beat"] == 0.0
    assert rows[0]["midi"] == 60 and rows[0]["duration"] == 1.0
    assert score._repr_svg_().lstrip().startswith("<svg")
