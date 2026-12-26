//! Reflow passes measured print has already drawn and checked.
//!
//! The reflow loop often returns to a placement it has tried before: a saving is offered,
//! taken back, and the gaps grow again. A pass depends only on the placement, the row
//! geometry, the savings and the label insets, so an identical pass keeps its results.

use crate::render::MeasuredRowGeometry;
use crate::system_skyline::RowSkyline;
use std::rc::Rc;

/// Pages kept for passes that may end the engraving; older passes keep none. Bounded so
/// that a long score does not hold every pass it has drawn.
const MAX_CACHED_PAGE_BYTES: usize = 16 * 1024 * 1024;
const MAX_PASSES: usize = 32;

#[derive(Clone, PartialEq)]
pub(crate) struct PassKey {
    placement: String,
    geometry: Vec<u32>,
}

impl PassKey {
    pub(crate) fn new(
        layout: &acorde_layout::PrintLayoutResult,
        geometry: &[MeasuredRowGeometry],
        applied_u: &[f32],
        system_insets_mm: &[f32],
    ) -> Self {
        let mut bits = Vec::new();
        for row in geometry {
            bits.extend([row.top_u, row.system_u, row.bottom_u].map(f32::to_bits));
            for values in [&row.gaps_u, &row.minimum_gaps_u, &row.lyric_baselines_u] {
                bits.push(values.len() as u32);
                bits.extend(values.iter().map(|v| v.to_bits()));
            }
            bits.extend(row.hidden.iter().map(|&hidden| u32::from(hidden)));
        }
        Self {
            placement: format!("{layout:?}{applied_u:?}{system_insets_mm:?}"),
            geometry: bits,
        }
    }
}

/// What checking one drawing found.
#[derive(Clone)]
pub(crate) struct Pass {
    /// The row geometry as the check left it.
    pub(crate) geometry: Vec<MeasuredRowGeometry>,
    pub(crate) changed: bool,
    pub(crate) observed_gaps: Vec<Vec<f32>>,
    /// The checked pages. A pass that asked for changes is never the last, so it has none.
    pub(crate) pages: Rc<[String]>,
    pub(crate) skylines: Option<Rc<[RowSkyline]>>,
}

#[derive(Default)]
pub(crate) struct PassCache {
    passes: std::collections::VecDeque<(PassKey, Pass)>,
    page_bytes: usize,
}

fn bytes(pages: &[String]) -> usize {
    pages.iter().map(String::len).sum()
}

impl PassCache {
    pub(crate) fn get(&self, key: &PassKey) -> Option<Pass> {
        self.passes
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, pass)| pass.clone())
    }

    pub(crate) fn insert(&mut self, key: PassKey, pass: Pass) {
        self.page_bytes += bytes(&pass.pages);
        self.passes.push_back((key, pass));
        while self.passes.len() > MAX_PASSES || self.page_bytes > MAX_CACHED_PAGE_BYTES {
            let Some((_, old)) = self.passes.pop_front() else {
                break;
            };
            self.page_bytes -= bytes(&old.pages);
        }
    }

    pub(crate) fn set_skylines(&mut self, key: &PassKey, skylines: Rc<[RowSkyline]>) {
        if let Some((_, pass)) = self.passes.iter_mut().find(|(k, _)| k == key) {
            pass.skylines = Some(skylines);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(n: u32) -> PassKey {
        PassKey {
            placement: String::new(),
            geometry: vec![n],
        }
    }

    fn pass(bytes: usize) -> Pass {
        Pass {
            geometry: Vec::new(),
            changed: false,
            observed_gaps: Vec::new(),
            pages: vec!["x".repeat(bytes)].into(),
            skylines: None,
        }
    }

    #[test]
    fn old_passes_leave_when_their_pages_fill_the_budget() {
        let mut cache = PassCache::default();
        let half = MAX_CACHED_PAGE_BYTES / 2;
        for n in 0..3 {
            cache.insert(key(n), pass(half));
        }
        assert!(cache.get(&key(0)).is_none());
        assert!(cache.get(&key(1)).is_some());
        assert!(cache.get(&key(2)).is_some());
    }
}
