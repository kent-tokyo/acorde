#![cfg(feature = "mscz")]

use acorde_core::{PlaybackOptions, to_playback_events};
use acorde_io::{parse_mscx, serialize_mscx};

const MSCX: &str = r#"<museScore version="3.02"><Score><Division>480</Division><Part><Staff id="1"><StaffType group="pitched"/></Staff><trackName>Piano</trackName></Part><Staff id="1"><Measure><voice><TimeSig><sigN>4</sigN><sigD>4</sigD></TimeSig><Dynamic><subtype>p</subtype><velocity>49</velocity></Dynamic><Rest><VISIBLE/><durationType>quarter</durationType></Rest><Chord><durationType>quarter</durationType><Note><pitch>60</pitch><tpc>14</tpc></Note></Chord><Chord><durationType>quarter</durationType><Note><pitch>60</pitch><tpc>14</tpc></Note></Chord><Chord><durationType>quarter</durationType><Note><pitch>60</pitch><tpc>14</tpc></Note></Chord></voice></Measure></Staff></Score></museScore>"#;

#[test]
fn a_dynamic_on_a_visible_or_hidden_rest_plays_and_survives_mscx() {
    for visible in ["", "<visible>0</visible>"] {
        let score = parse_mscx(&MSCX.replace("<VISIBLE/>", visible)).unwrap();
        for score in [
            score.clone(),
            parse_mscx(&serialize_mscx(&score).unwrap()).unwrap(),
        ] {
            let velocities: Vec<u8> = to_playback_events(&score, &PlaybackOptions::default())
                .iter()
                .map(|event| event.velocity)
                .collect();
            assert_eq!(
                velocities,
                [48, 48, 48],
                "{visible:?} {:?}",
                score.parts[0].staves[0].measures[0].timed_dynamics
            );
            assert!(
                score.parts[0].staves[0].measures[0].voices[0][0]
                    .dynamic
                    .is_some()
            );
        }
    }
}
