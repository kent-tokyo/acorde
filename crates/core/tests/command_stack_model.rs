//! `CommandStack` against a small model of it, over every sequence of seven
//! operations with a history limit of two. The properties of the model are
//! checked by TLC in `formal/tla/EditSession.tla`.

use acorde_core::{Command, CommandStack, Score, SetTempoCmd};

const DEPTH: usize = 2;

#[derive(Clone, Copy, Debug)]
enum Op {
    Set(u16),
    Undo,
    Redo,
}

const OPS: [Op; 4] = [Op::Set(90), Op::Set(150), Op::Undo, Op::Redo];

/// Tempos stand for whole scores: the current one, and those undo and redo return to.
#[derive(Default)]
struct Model {
    current: u16,
    undo: Vec<u16>,
    redo: Vec<u16>,
}

impl Model {
    fn apply(&mut self, op: Op) -> bool {
        match op {
            Op::Set(bpm) => {
                self.undo.push(self.current);
                if self.undo.len() > DEPTH {
                    self.undo.remove(0);
                }
                self.redo.clear();
                self.current = bpm;
            }
            Op::Undo => {
                let Some(previous) = self.undo.pop() else {
                    return false;
                };
                self.redo.push(self.current);
                self.current = previous;
            }
            Op::Redo => {
                let Some(next) = self.redo.pop() else {
                    return false;
                };
                self.undo.push(self.current);
                self.current = next;
            }
        }
        true
    }
}

#[test]
fn matches_the_model_for_every_short_sequence() {
    const STEPS: u32 = 7;
    for code in 0..OPS.len().pow(STEPS) {
        let mut score = Score::new("model", 120, 4, 4, 0, 1);
        let mut stack = CommandStack::new(DEPTH);
        let mut model = Model {
            current: 120,
            ..Model::default()
        };
        let mut rest = code;
        let mut trail = Vec::new();
        for _ in 0..STEPS {
            let op = OPS[rest % OPS.len()];
            rest /= OPS.len();
            trail.push(op);
            let done = match op {
                Op::Set(bpm) => stack
                    .execute(Command::SetTempo(SetTempoCmd { bpm }), &mut score)
                    .is_ok(),
                Op::Undo => stack.undo(&mut score).is_ok(),
                Op::Redo => stack.redo(&mut score).is_ok(),
            };
            assert_eq!(done, model.apply(op), "{trail:?}");
            assert_eq!(score.settings.tempo_bpm, model.current, "{trail:?}");
            assert_eq!(stack.can_undo(), !model.undo.is_empty(), "{trail:?}");
            assert_eq!(stack.can_redo(), !model.redo.is_empty(), "{trail:?}");
        }
    }
}
