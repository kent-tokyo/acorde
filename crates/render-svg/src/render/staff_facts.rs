//! Running state of each staff, computed once per render.
//!
//! Tablature, meter, clef and key in force at a bar depend on every bar before it, and the
//! lyric baseline on every note of the staff. Asking per bar made long scores quadratic.

use std::cell::RefCell;
use std::collections::HashMap;

use acorde_core::{Clef, KeySignature, Measure, Staff, TablatureConfig, TimeSignature};

#[derive(Default)]
pub(super) struct StaffFacts {
    /// For each bar, the last bar up to it that changes the tablature.
    tablature_change: Vec<Option<usize>>,
    /// For each bar, the last bar up to it that sets a meter.
    time_change: Vec<Option<usize>>,
    /// The same for clefs and keys written at a bar.
    clef_change: Vec<Option<usize>>,
    key_change: Vec<Option<usize>>,
    /// Signature states by bar, filled by the first request.
    pub(super) states: Vec<super::signatures::EffectiveState>,
    /// Lyric baselines by opening key, and whether printing is measured.
    pub(super) lyric_baselines: HashMap<(i8, bool), (f32, u8)>,
}

thread_local! {
    /// Keyed by a staff's bar buffer, which stays put while the score is borrowed.
    static FACTS: RefCell<HashMap<(usize, usize), StaffFacts>> = RefCell::new(HashMap::new());
}

/// Keeps the facts of `score`'s staves until dropped. Borrowing the score for the guard's
/// lifetime keeps every key's buffer alive, so no other staff can take its address.
pub(super) struct StaffFactsScope<'score> {
    keys: Vec<(usize, usize)>,
    _score: std::marker::PhantomData<&'score acorde_core::Score>,
}

fn key(staff: &Staff) -> (usize, usize) {
    (staff.measures.as_ptr() as usize, staff.measures.len())
}

fn last_index(measures: &[Measure], changes: impl Fn(&Measure) -> bool) -> Vec<Option<usize>> {
    let mut last = None;
    measures
        .iter()
        .enumerate()
        .map(|(index, measure)| {
            if changes(measure) {
                last = Some(index);
            }
            last
        })
        .collect()
}

impl<'score> StaffFactsScope<'score> {
    pub(super) fn new(score: &'score acorde_core::Score) -> Self {
        let mut keys = Vec::new();
        FACTS.with(|facts| {
            let mut facts = facts.borrow_mut();
            for staff in score.parts.iter().flat_map(|part| &part.staves) {
                if staff.measures.is_empty() || facts.contains_key(&key(staff)) {
                    continue;
                }
                facts.insert(
                    key(staff),
                    StaffFacts {
                        tablature_change: last_index(&staff.measures, |measure| {
                            measure.tablature_change.is_some()
                        }),
                        time_change: last_index(&staff.measures, |measure| {
                            measure.time_sig.is_some()
                        }),
                        clef_change: last_index(&staff.measures, |measure| measure.clef.is_some()),
                        key_change: last_index(&staff.measures, |measure| {
                            measure.key_sig.is_some()
                        }),
                        ..StaffFacts::default()
                    },
                );
                keys.push(key(staff));
            }
        });
        Self {
            keys,
            _score: std::marker::PhantomData,
        }
    }
}

impl Drop for StaffFactsScope<'_> {
    fn drop(&mut self) {
        FACTS.with(|facts| {
            let mut facts = facts.borrow_mut();
            for key in &self.keys {
                facts.remove(key);
            }
        });
    }
}

/// Run `read` on the facts of `staff`, or return `None` outside a scope that covers it.
pub(super) fn with_facts<T>(staff: &Staff, read: impl FnOnce(&mut StaffFacts) -> T) -> Option<T> {
    FACTS.with(|facts| facts.borrow_mut().get_mut(&key(staff)).map(read))
}

/// [`Staff::tablature_at`] without the walk from the first bar.
pub(super) fn tablature_at(staff: &Staff, index: usize) -> Option<TablatureConfig> {
    let found = with_facts(staff, |facts| {
        let last = facts.tablature_change.len() - 1;
        facts.tablature_change[index.min(last)]
    });
    match found {
        Some(Some(at)) => staff.measures[at].tablature_change.clone(),
        Some(None) => staff.tablature.clone(),
        None => staff.tablature_at(index),
    }
}

/// [`Staff::measure_beats`] without the walk back to the last meter.
pub(super) fn measure_beats(staff: &Staff, index: usize, default: &TimeSignature) -> f64 {
    let found = with_facts(staff, |facts| facts.time_change.get(index).copied()).flatten();
    match found {
        Some(at) => {
            let meter = at
                .and_then(|at| staff.measures[at].time_sig.as_ref())
                .unwrap_or(default);
            staff.measures[index].duration_beats(meter)
        }
        None => staff.measure_beats(index, default),
    }
}

/// The clef written last at or before bar `index`, else the staff's own.
pub(super) fn clef_written_by(staff: &Staff, index: usize) -> &Clef {
    let found = with_facts(staff, |facts| facts.clef_change.get(index).copied()).flatten();
    match found {
        Some(at) => at.and_then(|at| staff.measures[at].clef.as_ref()),
        None => staff.measures[..=index]
            .iter()
            .rev()
            .find_map(|measure| measure.clef.as_ref()),
    }
    .unwrap_or(&staff.clef)
}

/// The key signature written last at or before bar `index`.
pub(super) fn key_written_by(staff: &Staff, index: usize) -> Option<&KeySignature> {
    let found = with_facts(staff, |facts| facts.key_change.get(index).copied()).flatten();
    match found {
        Some(at) => at.and_then(|at| staff.measures[at].key_sig.as_ref()),
        None => staff.measures[..=index]
            .iter()
            .rev()
            .find_map(|measure| measure.key_sig.as_ref()),
    }
}
