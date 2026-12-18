//! Shared integer tracks for the engine's first semantic HTML tables.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Tracks {
    count: usize,
    usable: i32,
    gap: i32,
}
impl Tracks {
    pub(crate) fn new(count: usize, width: i32, gap: i32) -> Self {
        let count = count.clamp(1, 64);
        let g = gap.clamp(0, (width - count as i32).max(0) / (count as i32).max(1));
        let usable = (width - g * (count as i32 - 1)).max(count as i32);
        Self {
            count,
            usable,
            gap: g,
        }
    }
    pub(crate) fn cell(self, start: usize, span: usize) -> Option<(i32, i32)> {
        if start >= self.count {
            return None;
        }
        let end = (start + span.max(1)).min(self.count) as i32;
        let start = start as i32;
        let n = self.count as i32;
        let x = self.usable * start / n + self.gap * start;
        let w = self.usable * end / n - self.usable * start / n + self.gap * (end - start - 1);
        Some((x, w))
    }
    pub(crate) fn gap(self) -> i32 {
        self.gap
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn spanning_tracks_include_only_internal_gaps() {
        let t = Tracks::new(3, 311, 5);
        assert_eq!(t.cell(0, 1), Some((0, 100)));
        assert_eq!(t.cell(1, 1), Some((105, 100)));
        assert_eq!(t.cell(1, 2), Some((105, 206)));
        assert_eq!(t.cell(0, 3), Some((0, 311)));
        assert!(t.cell(3, 1).is_none());
    }
}
