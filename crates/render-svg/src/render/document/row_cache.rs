//! Systems measured print has already drawn.
//!
//! The reflow loop draws the whole score again after every adjustment, and most systems
//! come out as they did a pass before. A system reads only the score, its own entry in the
//! layout and placement, and the volta left open by the system above, so while those are
//! unchanged its drawing is reused.

use super::*;
use crate::print::Fragment;
use std::rc::Rc;

/// Drawings kept for each system number: the reflow loop alternates between few variants.
const KEPT_PER_ROW: usize = 2;

/// Everything that can differ between two drawings of one system within one engraving.
#[derive(PartialEq)]
struct RowKey {
    measures: Vec<usize>,
    last: bool,
    volta: (Option<u8>, bool),
    geometry: Vec<u32>,
}

/// What drawing one system added to the render state.
struct DrawnRow {
    key: RowKey,
    body: String,
    /// The page split's reading of `body`, if it is made of whole elements.
    fragments: Option<Rc<[Fragment]>>,
    note_points: Vec<(NoteKey, NotePoint)>,
    beam_tips: Vec<(NoteKey, f32)>,
    measure_lefts: Vec<((usize, usize), f32)>,
    obstacles: Vec<acorde_layout::GlyphPlacement>,
    extent: (f32, f32),
    volta: OpenVolta,
}

/// The drawn systems of one score under one set of measured-print settings.
#[derive(Default)]
pub(crate) struct RowCache {
    rows: HashMap<usize, Vec<DrawnRow>>,
    /// Where each system of the last drawing stands in its body, with its elements.
    placed: Vec<(std::ops::Range<usize>, Rc<[Fragment]>)>,
}

impl RowCache {
    /// The systems of the last drawing, for the page split; the next one starts afresh.
    pub(crate) fn take_placed(&mut self) -> Vec<(std::ops::Range<usize>, Rc<[Fragment]>)> {
        std::mem::take(&mut self.placed)
    }

    /// Draw system `plan.row_idx` into `state`, or copy an identical earlier drawing.
    pub(super) fn render_row(
        &mut self,
        ctx: &RenderContext<'_>,
        plan: &RowPlan<'_>,
        state: &mut RenderState<'_>,
        volta: OpenVolta,
    ) -> Result<OpenVolta, RenderError> {
        let row = plan.row_idx;
        let key = row_key(ctx, plan, volta);
        let entries = self.rows.entry(row).or_default();
        if let Some(found) = entries.iter().position(|drawn| drawn.key == key) {
            // Keep the variant just used over the other one.
            let drawn = entries.remove(found);
            apply(&drawn, row, state, &mut self.placed);
            let volta = drawn.volta;
            entries.push(drawn);
            return Ok(volta);
        }
        // Draw into a state of its own, so that what the system adds is known.
        let mut own = RenderState::new(ctx.layout.rows.len(), None);
        record_row_baselines(ctx, plan, &mut own);
        let volta = render_row(ctx, plan, &mut own, volta)?;
        let note_points = ctx
            .staff_refs
            .iter()
            .enumerate()
            .filter(|&(index, &(part, _))| index == 0 || ctx.staff_refs[index - 1].0 != part)
            .flat_map(|(_, &(part, _))| own.note_points.in_row(part, row))
            .map(|(key, point)| (*key, *point))
            .collect();
        let body = std::mem::take(&mut own.body);
        let drawn = DrawnRow {
            key,
            fragments: crate::print::read_fragments(&body).map(Rc::from),
            body,
            note_points,
            beam_tips: own.beam_tip_points.into_iter().collect(),
            measure_lefts: own.measure_lefts.into_iter().collect(),
            obstacles: own.resolved_annotation_obstacles,
            extent: own.row_extents[row],
            volta,
        };
        apply(&drawn, row, state, &mut self.placed);
        if entries.len() == KEPT_PER_ROW {
            entries.remove(0);
        }
        entries.push(drawn);
        Ok(volta)
    }
}

fn apply(
    drawn: &DrawnRow,
    row: usize,
    state: &mut RenderState<'_>,
    placed: &mut Vec<(std::ops::Range<usize>, Rc<[Fragment]>)>,
) {
    let start = state.body.len();
    state.body.push_str(&drawn.body);
    if let Some(fragments) = &drawn.fragments {
        placed.push((start..state.body.len(), Rc::clone(fragments)));
    }
    for &(key, point) in &drawn.note_points {
        state.note_points.insert(key, point);
    }
    state
        .beam_tip_points
        .extend(drawn.beam_tips.iter().copied());
    state
        .measure_lefts
        .extend(drawn.measure_lefts.iter().copied());
    state
        .resolved_annotation_obstacles
        .extend_from_slice(&drawn.obstacles);
    state.row_extents[row] = drawn.extent;
}

fn row_key(ctx: &RenderContext<'_>, plan: &RowPlan<'_>, volta: OpenVolta) -> RowKey {
    let row = plan.row_idx;
    let placement = ctx.print_placement;
    let mut geometry: Vec<u32> = [
        ctx.space,
        ctx.options.width,
        ctx.content_width,
        ctx.left_margin_u,
        ctx.staff_gap,
        ctx.row_tops[row],
        ctx.config.measure_text_scale(),
    ]
    .iter()
    .chain(placement.map(|p| &p.row_width_factors[row]))
    .chain(placement.map(|p| &p.row_left_offsets_px[row]))
    .map(|value| value.to_bits())
    .collect();
    // Each list is preceded by its length, so that neighbours cannot run together.
    for list in [
        ctx.staff_gaps,
        placement
            .and_then(|p| p.row_staff_gaps_u)
            .map(|rows| rows[row].as_slice()),
        placement
            .and_then(|p| p.row_lyric_baselines_u)
            .map(|rows| rows[row].as_slice()),
    ] {
        let list = list.unwrap_or_default();
        geometry.push(list.len() as u32);
        geometry.extend(list.iter().map(|value| value.to_bits()));
    }
    geometry.push(u32::from(ctx.options.interactive));
    RowKey {
        measures: plan.row.measure_indices.clone(),
        last: ctx.layout.rows.get(row + 1).is_none(),
        volta: (volta.number, volta.hidden),
        geometry,
    }
}
