use super::*;

/// Font-independent metrics for one print glyph, expressed in millimetres.
///
/// Hosts may resolve a resource key to a real font, but layout can use these metrics without
/// loading fonts or depending on an operating system. `advance_mm` is the cursor advance;
/// the bounding box is relative to the glyph origin and is used for collision checks.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Default)]
#[non_exhaustive]
pub struct GlyphMetrics {
    pub advance_mm: f32,
    pub left_mm: f32,
    pub top_mm: f32,
    pub width_mm: f32,
    pub height_mm: f32,
}

/// Version of the host-neutral glyph resource descriptor contract.
pub const GLYPH_RESOURCE_CONTRACT_VERSION: u16 = 1;

/// How a print host should behave when the primary glyph resource is unavailable.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
#[non_exhaustive]
pub enum GlyphFallbackPolicy {
    /// Fail preflight rather than silently changing notation appearance.
    #[default]
    Reject,
    /// Use another explicitly declared resource key.
    UseResource(String),
}

/// Reproducible metadata for a host-resolved font or notation glyph resource.
///
/// `acorde` does not load, embed, or license-check the resource. It does require the host to
/// identify the resource, its metrics contract, license notice, and fallback behavior before a
/// publication export can claim reproducibility.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
#[non_exhaustive]
pub struct GlyphResourceDescriptor {
    pub contract_version: u16,
    pub resource_key: String,
    pub metrics_contract_version: u16,
    pub license_notice: String,
    #[serde(default)]
    pub fallback: GlyphFallbackPolicy,
}

/// Validation failures for a host-provided glyph resource descriptor.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum GlyphResourceDescriptorError {
    #[error("unsupported glyph resource contract version")]
    UnsupportedContractVersion,
    #[error("glyph resource key is empty")]
    EmptyResourceKey,
    #[error("glyph resource metrics contract version is invalid")]
    InvalidMetricsContractVersion,
    #[error("glyph resource license notice is empty")]
    EmptyLicenseNotice,
    #[error("glyph fallback resource key is empty")]
    EmptyFallbackResourceKey,
    #[error("glyph fallback resource must differ from the primary resource")]
    FallbackMatchesPrimary,
}

impl GlyphResourceDescriptor {
    /// Validate the metadata needed to resolve a reproducible host resource.
    pub fn validate(&self) -> Result<(), GlyphResourceDescriptorError> {
        if self.contract_version != GLYPH_RESOURCE_CONTRACT_VERSION {
            return Err(GlyphResourceDescriptorError::UnsupportedContractVersion);
        }
        if self.resource_key.trim().is_empty() {
            return Err(GlyphResourceDescriptorError::EmptyResourceKey);
        }
        if self.metrics_contract_version == 0 {
            return Err(GlyphResourceDescriptorError::InvalidMetricsContractVersion);
        }
        if self.license_notice.trim().is_empty() {
            return Err(GlyphResourceDescriptorError::EmptyLicenseNotice);
        }
        if let GlyphFallbackPolicy::UseResource(key) = &self.fallback {
            if key.trim().is_empty() {
                return Err(GlyphResourceDescriptorError::EmptyFallbackResourceKey);
            }
            if key == &self.resource_key {
                return Err(GlyphResourceDescriptorError::FallbackMatchesPrimary);
            }
        }
        Ok(())
    }
}

/// A positioned print glyph with a deterministic collision priority.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
#[non_exhaustive]
pub struct GlyphPlacement {
    pub resource_key: String,
    pub metrics: GlyphMetrics,
    pub x_mm: f32,
    pub y_mm: f32,
    /// Higher-priority glyphs keep their requested position when possible.
    pub priority: u8,
}

/// Semantic collision classes used to make dense print placement deterministic.
///
/// The class is supplied alongside placements so the existing [`GlyphPlacement`] JSON shape
/// remains backwards-compatible. Higher-priority placements still win; the class is the stable
/// tie-breaker for placements with equal priority.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[non_exhaustive]
pub enum GlyphCollisionClass {
    /// Primary notation that must retain its requested position when possible.
    #[default]
    Critical,
    /// Spacing-bearing symbols such as accidentals and noteheads.
    Spacing,
    /// Text and other semantic annotations.
    Annotation,
    /// Optional visual decoration.
    Decorative,
}

/// The permitted escape direction for a lower-priority placement in a unified collision pass.
///
/// The direction is semantic host input rather than an inferred writing direction: for example,
/// a lyric lane generally moves down while a rehearsal mark lane moves up. Keeping that choice
/// explicit lets one deterministic pass serve text, dynamics, spanners, tablature, and other
/// annotation owners without loading a font or assuming a renderer coordinate system.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[non_exhaustive]
pub enum GlyphCollisionDirection {
    /// Keep the placement at its authored or previously resolved coordinate.
    ///
    /// Fixed placements act as collision obstacles for later, lower-priority entries. They make
    /// it possible for renderers to extend an already resolved skyline without reflowing emitted
    /// content.
    Fixed,
    /// Move toward increasing x coordinates.
    Right,
    /// Move toward decreasing x coordinates.
    Left,
    /// Move toward increasing y coordinates.
    #[default]
    Down,
    /// Move toward decreasing y coordinates.
    Up,
}

/// The content bounds of a validated glyph placement collection, in millimetres.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq)]
pub struct GlyphExtents {
    pub left_mm: f32,
    pub top_mm: f32,
    pub right_mm: f32,
    pub bottom_mm: f32,
}

impl GlyphExtents {
    /// Return the horizontal content span in millimetres.
    pub fn width_mm(self) -> f32 {
        self.right_mm - self.left_mm
    }

    /// Return the vertical content span in millimetres.
    pub fn height_mm(self) -> f32 {
        self.bottom_mm - self.top_mm
    }
}

/// Validation failures for host-provided print glyph geometry.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum GlyphPlacementError {
    #[error("glyph placement {index} contains non-finite geometry")]
    NonFinite { index: usize },
    #[error("glyph placement {index} has a negative bounding-box extent")]
    NegativeExtent { index: usize },
    #[error("glyph spacing is non-finite or overflows")]
    NonFiniteSpacing,
    #[error("glyph placement {index} has an empty resource key")]
    EmptyResourceKey { index: usize },
    #[error("glyph placement {index} has a negative advance")]
    NegativeAdvance { index: usize },
    #[error("collision class count {classes} does not match placement count {placements}")]
    CollisionClassCount { placements: usize, classes: usize },
    #[error("collision direction count {directions} does not match placement count {placements}")]
    CollisionDirectionCount {
        placements: usize,
        directions: usize,
    },
}

/// Validate font-independent glyph geometry before collision resolution.
pub fn validate_glyph_placements(placements: &[GlyphPlacement]) -> Result<(), GlyphPlacementError> {
    for (index, placement) in placements.iter().enumerate() {
        if placement.resource_key.trim().is_empty() {
            return Err(GlyphPlacementError::EmptyResourceKey { index });
        }
        let values = [
            placement.metrics.advance_mm,
            placement.metrics.left_mm,
            placement.metrics.top_mm,
            placement.metrics.width_mm,
            placement.metrics.height_mm,
            placement.x_mm,
            placement.y_mm,
        ];
        if values.iter().any(|value| !value.is_finite()) {
            return Err(GlyphPlacementError::NonFinite { index });
        }
        if placement.metrics.width_mm < 0.0 || placement.metrics.height_mm < 0.0 {
            return Err(GlyphPlacementError::NegativeExtent { index });
        }
        if placement.metrics.advance_mm < 0.0 {
            return Err(GlyphPlacementError::NegativeAdvance { index });
        }
    }
    Ok(())
}

/// Compute content-aware bounds for glyph placements without loading a font resource.
pub fn glyph_extents(
    placements: &[GlyphPlacement],
) -> Result<Option<GlyphExtents>, GlyphPlacementError> {
    validate_glyph_placements(placements)?;
    let Some(first) = placements.first() else {
        return Ok(None);
    };
    let (first_left, first_right) = horizontal_bounds(first);
    let (first_top, first_bottom) = vertical_bounds(first);
    if [first_left, first_right, first_top, first_bottom]
        .iter()
        .any(|value| !value.is_finite())
    {
        return Err(GlyphPlacementError::NonFinite { index: 0 });
    }
    let mut extents = GlyphExtents {
        left_mm: first_left,
        top_mm: first_top,
        right_mm: first_right,
        bottom_mm: first_bottom,
    };
    for (index, placement) in placements.iter().enumerate().skip(1) {
        let (left, right) = horizontal_bounds(placement);
        let (top, bottom) = vertical_bounds(placement);
        if [left, right, top, bottom]
            .iter()
            .any(|value| !value.is_finite())
        {
            return Err(GlyphPlacementError::NonFinite { index });
        }
        extents.left_mm = extents.left_mm.min(left);
        extents.top_mm = extents.top_mm.min(top);
        extents.right_mm = extents.right_mm.max(right);
        extents.bottom_mm = extents.bottom_mm.max(bottom);
    }
    Ok(Some(extents))
}

/// Distribute additional horizontal space evenly between glyph placements.
pub fn distribute_glyph_spacing(
    placements: &mut [GlyphPlacement],
    extra_mm: f32,
) -> Result<usize, GlyphPlacementError> {
    validate_glyph_placements(placements)?;
    if !extra_mm.is_finite() {
        return Err(GlyphPlacementError::NonFiniteSpacing);
    }
    if extra_mm <= 0.0 || placements.len() < 2 {
        return Ok(0);
    }
    let mut order: Vec<usize> = (0..placements.len()).collect();
    order.sort_by(|&left, &right| {
        placements[left]
            .x_mm
            .total_cmp(&placements[right].x_mm)
            .then(left.cmp(&right))
    });
    let denominator = (order.len() - 1) as f32;
    let mut shifts = Vec::with_capacity(order.len().saturating_sub(1));
    for (rank, &index) in order.iter().enumerate().skip(1) {
        let shift = extra_mm * rank as f32 / denominator;
        if !shift.is_finite() || !(placements[index].x_mm + shift).is_finite() {
            return Err(GlyphPlacementError::NonFiniteSpacing);
        }
        shifts.push((index, shift));
    }
    let mut moved = 0;
    for (index, shift) in shifts {
        placements[index].x_mm += shift;
        if shift > f32::EPSILON {
            moved += 1;
        }
    }
    Ok(moved)
}

/// Move lower-priority glyphs vertically until their bounding boxes no longer overlap.
///
/// This is intentionally a small, backend-neutral primitive: it does not choose fonts or
/// draw anything. The stable input order breaks ties, and the return value reports how many
/// placements were moved so a host can expose a preflight diagnostic.
pub fn resolve_glyph_collisions(placements: &mut [GlyphPlacement], gap_mm: f32) -> usize {
    let order = collision_order(placements, None);
    resolve_glyph_collisions_ordered(placements, gap_mm, &order)
}

/// Resolve vertical collisions using explicit semantic classes.
///
/// This is the class-aware counterpart to [`resolve_glyph_collisions`]. It validates the class
/// vector before mutating placements, then uses priority followed by class and source order as
/// the deterministic ownership rule.
pub fn resolve_glyph_collisions_with_classes(
    placements: &mut [GlyphPlacement],
    classes: &[GlyphCollisionClass],
    gap_mm: f32,
) -> Result<usize, GlyphPlacementError> {
    validate_glyph_placements(placements)?;
    if classes.len() != placements.len() {
        return Err(GlyphPlacementError::CollisionClassCount {
            placements: placements.len(),
            classes: classes.len(),
        });
    }
    if !gap_mm.is_finite() {
        return Err(GlyphPlacementError::NonFiniteSpacing);
    }
    let mut candidate = placements.to_vec();
    let order = collision_order(&candidate, Some(classes));
    let moved = resolve_glyph_collisions_ordered(&mut candidate, gap_mm, &order);
    glyph_extents(&candidate)?;
    placements.clone_from_slice(&candidate);
    Ok(moved)
}

/// Resolve a mixed collection of glyph placements in one deterministic constraint pass.
///
/// Higher-priority placements, then lower collision-class ranks, retain their requested
/// positions. Every later placement moves only along its declared [`GlyphCollisionDirection`]
/// until it no longer intersects an earlier placement. This is a host-neutral skyline primitive:
/// it carries no font, SVG, CSS, or page-coordinate assumptions, but gives all annotation kinds
/// the same ownership and tie-breaking contract.
pub fn resolve_glyph_collisions_constrained(
    placements: &mut [GlyphPlacement],
    classes: &[GlyphCollisionClass],
    directions: &[GlyphCollisionDirection],
    gap_mm: f32,
) -> Result<usize, GlyphPlacementError> {
    validate_glyph_placements(placements)?;
    if classes.len() != placements.len() {
        return Err(GlyphPlacementError::CollisionClassCount {
            placements: placements.len(),
            classes: classes.len(),
        });
    }
    if directions.len() != placements.len() {
        return Err(GlyphPlacementError::CollisionDirectionCount {
            placements: placements.len(),
            directions: directions.len(),
        });
    }
    if !gap_mm.is_finite() {
        return Err(GlyphPlacementError::NonFiniteSpacing);
    }
    let mut candidate = placements.to_vec();
    let order = collision_order(&candidate, Some(classes));
    let moved = resolve_glyph_collisions_constrained_ordered(
        &mut candidate,
        directions,
        gap_mm.max(0.0),
        &order,
    );
    glyph_extents(&candidate)?;
    placements.clone_from_slice(&candidate);
    Ok(moved)
}

pub(super) fn resolve_glyph_collisions_constrained_ordered(
    placements: &mut [GlyphPlacement],
    directions: &[GlyphCollisionDirection],
    gap_mm: f32,
    order: &[usize],
) -> usize {
    let mut moved = 0;
    for (position, &index) in order.iter().enumerate() {
        let original = placements[index].clone();
        let mut next = original.clone();
        for &previous in &order[..position] {
            let (left, right) = horizontal_bounds(&next);
            let (top, bottom) = vertical_bounds(&next);
            let (previous_left, previous_right) = horizontal_bounds(&placements[previous]);
            let (previous_top, previous_bottom) = vertical_bounds(&placements[previous]);
            if right <= previous_left
                || previous_right <= left
                || bottom <= previous_top
                || previous_bottom <= top
            {
                continue;
            }
            match directions[index] {
                GlyphCollisionDirection::Fixed => {}
                GlyphCollisionDirection::Right => {
                    next.x_mm = previous_right + gap_mm - next.metrics.left_mm;
                }
                GlyphCollisionDirection::Left => {
                    next.x_mm =
                        previous_left - gap_mm - next.metrics.left_mm - next.metrics.width_mm;
                }
                GlyphCollisionDirection::Down => {
                    next.y_mm = previous_bottom + gap_mm - next.metrics.top_mm;
                }
                GlyphCollisionDirection::Up => {
                    next.y_mm =
                        previous_top - gap_mm - next.metrics.top_mm - next.metrics.height_mm;
                }
            }
        }
        if next.x_mm != original.x_mm || next.y_mm != original.y_mm {
            placements[index] = next;
            moved += 1;
        }
    }
    moved
}

pub(super) fn resolve_glyph_collisions_ordered(
    placements: &mut [GlyphPlacement],
    gap_mm: f32,
    order: &[usize],
) -> usize {
    let gap_mm = if gap_mm.is_finite() {
        gap_mm.max(0.0)
    } else {
        0.0
    };
    let mut moved = 0;
    for position in 0..order.len() {
        let index = order[position];
        let (left, right) = horizontal_bounds(&placements[index]);
        let mut next_y = placements[index].y_mm;
        for &previous in &order[..position] {
            let (previous_left, previous_right) = horizontal_bounds(&placements[previous]);
            if right <= previous_left || previous_right <= left {
                continue;
            }
            let (previous_top, previous_bottom) = vertical_bounds(&placements[previous]);
            let current_top = next_y + placements[index].metrics.top_mm;
            let current_bottom = current_top + placements[index].metrics.height_mm;
            if current_bottom <= previous_top || previous_bottom <= current_top {
                continue;
            }
            if current_top < previous_bottom + gap_mm {
                next_y = previous_bottom + gap_mm - placements[index].metrics.top_mm;
            }
        }
        if (next_y - placements[index].y_mm).abs() > f32::EPSILON {
            placements[index].y_mm = next_y;
            moved += 1;
        }
    }
    moved
}

/// Validate glyph geometry, then apply deterministic vertical collision resolution.
pub fn resolve_glyph_collisions_checked(
    placements: &mut [GlyphPlacement],
    gap_mm: f32,
) -> Result<usize, GlyphPlacementError> {
    validate_glyph_placements(placements)?;
    if !gap_mm.is_finite() {
        return Err(GlyphPlacementError::NonFiniteSpacing);
    }
    let mut candidate = placements.to_vec();
    let moved = resolve_glyph_collisions(&mut candidate, gap_mm);
    glyph_extents(&candidate)?;
    placements.clone_from_slice(&candidate);
    Ok(moved)
}

/// Move lower-priority glyphs horizontally until their bounding boxes no longer overlap.
///
/// Higher-priority placements retain their requested coordinates. When several placements
/// overlap, stable input order breaks ties and the return value reports how many placements moved.
pub fn resolve_glyph_horizontal_collisions(
    placements: &mut [GlyphPlacement],
    gap_mm: f32,
) -> usize {
    let order = collision_order(placements, None);
    resolve_glyph_horizontal_collisions_ordered(placements, gap_mm, &order)
}

/// Resolve horizontal collisions using explicit semantic classes.
pub fn resolve_glyph_horizontal_collisions_with_classes(
    placements: &mut [GlyphPlacement],
    classes: &[GlyphCollisionClass],
    gap_mm: f32,
) -> Result<usize, GlyphPlacementError> {
    validate_glyph_placements(placements)?;
    if classes.len() != placements.len() {
        return Err(GlyphPlacementError::CollisionClassCount {
            placements: placements.len(),
            classes: classes.len(),
        });
    }
    if !gap_mm.is_finite() {
        return Err(GlyphPlacementError::NonFiniteSpacing);
    }
    let mut candidate = placements.to_vec();
    let order = collision_order(&candidate, Some(classes));
    let moved = resolve_glyph_horizontal_collisions_ordered(&mut candidate, gap_mm, &order);
    glyph_extents(&candidate)?;
    placements.clone_from_slice(&candidate);
    Ok(moved)
}

pub(super) fn resolve_glyph_horizontal_collisions_ordered(
    placements: &mut [GlyphPlacement],
    gap_mm: f32,
    order: &[usize],
) -> usize {
    let gap_mm = if gap_mm.is_finite() {
        gap_mm.max(0.0)
    } else {
        0.0
    };
    let mut moved = 0;
    for position in 0..order.len() {
        let index = order[position];
        let original_x = placements[index].x_mm;
        let mut next_x = original_x;
        for &previous in &order[..position] {
            let current = GlyphPlacement {
                x_mm: next_x,
                ..placements[index].clone()
            };
            let (left, right) = horizontal_bounds(&current);
            let (previous_left, previous_right) = horizontal_bounds(&placements[previous]);
            let (top, bottom) = vertical_bounds(&current);
            let (previous_top, previous_bottom) = vertical_bounds(&placements[previous]);
            if right <= previous_left
                || previous_right <= left
                || bottom <= previous_top
                || previous_bottom <= top
            {
                continue;
            }
            next_x = previous_right + gap_mm - placements[index].metrics.left_mm;
        }
        if (next_x - original_x).abs() > f32::EPSILON {
            placements[index].x_mm = next_x;
            moved += 1;
        }
    }
    moved
}

pub(super) fn collision_order(
    placements: &[GlyphPlacement],
    classes: Option<&[GlyphCollisionClass]>,
) -> Vec<usize> {
    let class_rank = |index: usize| {
        classes
            .and_then(|values| values.get(index))
            .map_or(0, |class| match class {
                GlyphCollisionClass::Critical => 0,
                GlyphCollisionClass::Spacing => 1,
                GlyphCollisionClass::Annotation => 2,
                GlyphCollisionClass::Decorative => 3,
            })
    };
    let mut order: Vec<usize> = (0..placements.len()).collect();
    order.sort_by_key(|&index| {
        (
            std::cmp::Reverse(placements[index].priority),
            class_rank(index),
            index,
        )
    });
    order
}

/// Validate glyph geometry, then apply deterministic horizontal collision resolution.
pub fn resolve_glyph_horizontal_collisions_checked(
    placements: &mut [GlyphPlacement],
    gap_mm: f32,
) -> Result<usize, GlyphPlacementError> {
    validate_glyph_placements(placements)?;
    if !gap_mm.is_finite() {
        return Err(GlyphPlacementError::NonFiniteSpacing);
    }
    let mut candidate = placements.to_vec();
    let moved = resolve_glyph_horizontal_collisions(&mut candidate, gap_mm);
    glyph_extents(&candidate)?;
    placements.clone_from_slice(&candidate);
    Ok(moved)
}

pub(super) fn horizontal_bounds(placement: &GlyphPlacement) -> (f32, f32) {
    (
        placement.x_mm + placement.metrics.left_mm,
        placement.x_mm + placement.metrics.left_mm + placement.metrics.width_mm,
    )
}

pub(super) fn vertical_bottom(placement: &GlyphPlacement) -> f32 {
    placement.y_mm + placement.metrics.top_mm + placement.metrics.height_mm
}

pub(super) fn vertical_bounds(placement: &GlyphPlacement) -> (f32, f32) {
    (
        placement.y_mm + placement.metrics.top_mm,
        vertical_bottom(placement),
    )
}
