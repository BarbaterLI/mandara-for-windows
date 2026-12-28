//! The input-region union model, platform-neutral.
//!
//! Ported verbatim from `mandara-core/src/input_mask.rs` (the `Inner`
//! bookkeeping and `normalize` algorithm): containers register their
//! animated bounds during the frame; at commit the rects are normalized
//! (sorted, deduplicated, contained rects dropped) and diffed against the
//! region last applied, so a steady frame reports no change and the
//! platform host's [`crate::surface::SurfaceHost::set_input_region`] runs
//! only when something actually moved. The GPUI element glue
//! (`region()`, `padded_region()`, `commit()`) stays in `mandara-core`;
//! both platforms share this model so their hit-testing agrees.

use crate::surface::Rect;

/// One frame's registered interactive bounds and the region last applied.
#[derive(Default)]
pub struct RegionModel {
    /// Rects registered during the frame being built.
    pending: Vec<Rect>,
    /// Normalized region last applied to the surface.
    committed: Option<Vec<Rect>>,
}

impl RegionModel {
    pub fn new() -> Self {
        Self::default()
    }

    /// Registers an interactive bound for the current frame. Degenerate
    /// rects are dropped: they receive no clicks, so they are not input.
    pub fn register(&mut self, rect: Rect) {
        if rect.w > 0 && rect.h > 0 {
            self.pending.push(rect);
        }
    }

    /// Normalizes this frame's rects and makes them the committed region
    /// when they differ from the last one. Both buffers keep their capacity,
    /// so a steady frame allocates nothing. Returns whether the region
    /// changed (and so must be re-applied to the surface).
    pub fn commit(&mut self) -> bool {
        normalize(&mut self.pending);
        if self.committed.as_deref() == Some(self.pending.as_slice()) {
            self.pending.clear();
            return false;
        }
        let committed = self.committed.get_or_insert_default();
        committed.clear();
        committed.extend_from_slice(&self.pending);
        self.pending.clear();
        true
    }

    /// The region most recently applied, for the platform host to enforce.
    pub fn committed(&self) -> Option<&[Rect]> {
        self.committed.as_deref()
    }

    /// Normalizes and diffs the pending rects; returns the new region when
    /// it differs from the last applied one. Clears pending state. This is
    /// the read-side twin of [`Self::commit`] for hosts that apply the
    /// region themselves.
    pub fn take_changed_region(&mut self) -> Option<Vec<Rect>> {
        self.commit()
            .then(|| self.committed.clone().unwrap_or_default())
    }
}

/// Drops contained rects and sorts for stable diffing without a second copy.
fn normalize(rects: &mut Vec<Rect>) {
    rects.sort_unstable();
    rects.dedup();
    let contains = |outer: &Rect, inner: &Rect| {
        outer.x <= inner.x
            && outer.y <= inner.y
            && i64::from(outer.x) + i64::from(outer.w) >= i64::from(inner.x) + i64::from(inner.w)
            && i64::from(outer.y) + i64::from(outer.h) >= i64::from(inner.y) + i64::from(inner.h)
    };
    for index in 0..rects.len() {
        let rect = rects[index];
        if rects
            .iter()
            .any(|outer| *outer != rect && contains(outer, &rect))
        {
            // A removed container is covered by another surviving
            // container, so it is safe to stop using it for later
            // containment checks.
            rects[index].w = 0;
        }
    }
    rects.retain(|rect| rect.w > 0);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(x: i32, y: i32, w: i32, h: i32) -> Rect {
        Rect::new(x, y, w, h)
    }

    #[test]
    fn a_first_commit_reports_a_change_and_becomes_the_region() {
        let mut model = RegionModel::new();
        model.register(rect(0, 0, 100, 40));
        assert!(model.commit());
        assert_eq!(model.committed(), Some(&[rect(0, 0, 100, 40)][..]));
    }

    #[test]
    fn an_identical_frame_is_not_a_change() {
        let mut model = RegionModel::new();
        model.register(rect(0, 0, 100, 40));
        assert!(model.commit());
        model.register(rect(0, 0, 100, 40));
        assert!(!model.commit());
    }

    #[test]
    fn degenerate_rects_are_not_input() {
        let mut model = RegionModel::new();
        model.register(rect(0, 0, 0, 40));
        model.register(rect(0, 0, 100, 0));
        model.register(rect(-5, -5, 3, 3));
        assert!(model.commit());
        // The zero-width and zero-height rects are dropped; the valid one
        // is the region.
        assert_eq!(model.committed(), Some(&[rect(-5, -5, 3, 3)][..]));
    }

    #[test]
    fn duplicate_rects_collapse() {
        let mut model = RegionModel::new();
        model.register(rect(10, 10, 50, 20));
        model.register(rect(10, 10, 50, 20));
        assert!(model.commit());
        assert_eq!(model.committed(), Some(&[rect(10, 10, 50, 20)][..]));
    }

    #[test]
    fn a_rect_contained_by_another_is_dropped() {
        let mut model = RegionModel::new();
        model.register(rect(0, 0, 100, 100));
        model.register(rect(10, 10, 50, 50));
        assert!(model.commit());
        assert_eq!(model.committed(), Some(&[rect(0, 0, 100, 100)][..]));
    }

    #[test]
    fn touching_rects_both_survive() {
        let mut model = RegionModel::new();
        model.register(rect(0, 0, 100, 40));
        model.register(rect(100, 0, 60, 40));
        assert!(model.commit());
        assert_eq!(
            model.committed(),
            Some(&[rect(0, 0, 100, 40), rect(100, 0, 60, 40)][..])
        );
    }

    #[test]
    fn take_changed_region_yields_the_new_region_once() {
        let mut model = RegionModel::new();
        model.register(rect(0, 0, 10, 10));
        assert_eq!(model.take_changed_region(), Some(vec![rect(0, 0, 10, 10)]));
        // With nothing registered the next commit reports the region
        // clearing to empty — click-through everywhere — which is a real
        // change, not the absence of one.
        assert_eq!(model.take_changed_region(), Some(Vec::new()));
        // And a steady empty frame is not a change.
        assert_eq!(model.take_changed_region(), None);
    }
}
