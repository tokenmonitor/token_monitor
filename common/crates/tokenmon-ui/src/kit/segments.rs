//! Segment geometry for `SegmentedUsageBar` (spec 04 section 3.4), and its
//! Slint model.

pub use tokenmon_viewmodel::kit::segments::*;

use crate::kit::palette::to_color;
use crate::kit::ui::BarSegment;

/// Converts laid-out segments to the Slint struct model for `SegmentedUsageBar`.
pub fn to_bar_segments(specs: &[SegmentSpec]) -> slint::ModelRc<BarSegment> {
    let items: Vec<BarSegment> = specs
        .iter()
        .map(|s| BarSegment {
            width: s.width as f32,
            color: to_color(s.color),
            remainder: s.remainder,
        })
        .collect();
    slint::ModelRc::new(slint::VecModel::from(items))
}
