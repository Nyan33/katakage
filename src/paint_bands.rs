//! Scroll-time culling for long documents. Indexed operations retain the
//! original display-list order, even when adjacent columns overlap in Y.
use crate::layout::Op;
use std::collections::BTreeMap;
const BAND: i32 = 256;
const MAX_SPAN: i32 = 48;
const MAX_REFS: usize = 1_000_000;
#[derive(Debug)]
pub(crate) struct PaintBands {
    buckets: BTreeMap<i32, Vec<usize>>,
    broad: Vec<usize>,
}
impl PaintBands {
    pub(crate) fn build(ops: &[Op]) -> Option<Self> {
        if ops.len() < 256 {
            return None;
        }
        let mut out = Self {
            buckets: BTreeMap::new(),
            broad: vec![],
        };
        let mut refs = 0usize;
        for (i, op) in ops.iter().enumerate() {
            let (start, end) = match op {
                Op::Text {
                    baseline, style, ..
                } => {
                    // Include everything that the unchanged text painter could
                    // visit under its own conservative baseline clip.
                    (*baseline - style.font - 2, *baseline + style.font + 2)
                }
                Op::Checkmark(r, _, _)
                | Op::Image(r, _)
                | Op::Rect(r, _)
                | Op::Translucent(r, _, _)
                | Op::Frame { rect: r, .. } => (r.y, r.y + r.h),
            };
            if end <= 0 || end <= start {
                continue;
            }
            let first = start.max(0) / BAND;
            let last = (end - 1) / BAND;
            if last - first >= MAX_SPAN {
                out.broad.push(i);
            } else {
                for b in first..=last {
                    out.buckets.entry(b).or_default().push(i);
                }
                refs += (last - first + 1) as usize;
                if refs > MAX_REFS {
                    return None;
                }
            }
        }
        Some(out)
    }
    pub(crate) fn visible(&self, y: i32, height: i32) -> Vec<usize> {
        let mut hits = self.broad.clone();
        let start = y.max(0) / BAND;
        let end = (y.max(0) + height.max(1) - 1) / BAND;
        for (_, indices) in self.buckets.range(start..=end) {
            hits.extend_from_slice(indices);
        }
        hits.sort_unstable();
        hits.dedup();
        hits
    }
}
