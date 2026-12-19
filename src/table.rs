//! Bounded grid placement and integer tracks for static HTML tables.

pub(crate) const MAX_COLUMNS: usize = 64;
pub(crate) const MAX_ROW_SPAN: usize = 1024;

/// Tracks slots reserved by earlier rows. Only an unoccupied continuous range
/// can host another cell, even if it asks to cover several columns.
pub(crate) struct Placement {
    until: [usize; MAX_COLUMNS],
    cursor: usize,
    pub(crate) columns: usize,
}
impl Default for Placement {
    fn default() -> Self {
        Self {
            until: [0; MAX_COLUMNS],
            cursor: 0,
            columns: 1,
        }
    }
}
impl Placement {
    pub(crate) fn start_row(&mut self, new_group: bool) {
        self.cursor = 0;
        if new_group {
            self.until.fill(0);
        }
    }
    pub(crate) fn place(
        &mut self,
        row: usize,
        columns: usize,
        rows: usize,
    ) -> Option<(usize, usize)> {
        let span = columns.clamp(1, MAX_COLUMNS);
        let mut start = self.cursor;
        while start + span <= MAX_COLUMNS {
            if let Some(blocked) = self.until[start..start + span]
                .iter()
                .position(|&end| end > row)
            {
                start += blocked + 1;
                continue;
            }
            self.until[start..start + span].fill(row.saturating_add(rows.clamp(1, MAX_ROW_SPAN)));
            self.cursor = start + span;
            self.columns = self.columns.max(self.cursor);
            return Some((start, span));
        }
        None
    }
}
pub(crate) fn span_rows(raw: Option<&str>, remaining: usize) -> usize {
    let count = raw
        .and_then(|s| s.trim().parse::<usize>().ok())
        .unwrap_or(1);
    let remaining = remaining.clamp(1, MAX_ROW_SPAN);
    if count == 0 {
        remaining
    } else {
        count.min(remaining)
    }
}

/// Distribute the spanning cell's minimum equally across its reserved rows.
/// Neighboring rows may independently demand more room; never push a later
/// cell back under an earlier spanning cell.
pub(crate) fn reserve_height(tracks: &mut [i32], needed: i32, gap: i32) {
    if tracks.is_empty() || needed <= 0 {
        return;
    }
    let count = tracks.len() as i32;
    let available = needed.saturating_sub(gap.saturating_mul(count - 1)).max(0);
    for (i, minimum) in tracks.iter_mut().enumerate() {
        let amount = available / count + i32::from((i as i32) < available % count);
        *minimum = (*minimum).max(amount);
    }
}
#[derive(Clone, Copy, Debug)]
pub(crate) struct Tracks {
    count: usize,
    usable: i32,
    gap: i32,
}
impl Tracks {
    pub(crate) fn new(count: usize, width: i32, gap: i32) -> Self {
        let count = count.clamp(1, MAX_COLUMNS);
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
    fn geometric_placement_respects_previous_spans_and_group_boundaries() {
        let mut p = Placement::default();
        p.start_row(true);
        assert_eq!(p.place(0, 1, 2), Some((0, 1)));
        assert_eq!(p.place(0, 2, 1), Some((1, 2)));
        p.start_row(false);
        assert_eq!(p.place(1, 2, 1), Some((1, 2)));
        p.start_row(false);
        assert_eq!(p.place(2, 1, 7), Some((0, 1)));
        p.start_row(true);
        assert_eq!(p.place(3, 64, 1), Some((0, 64)));
        assert_eq!(p.place(3, 1, 1), None);
        assert_eq!(span_rows(Some("0"), 5), 5);
        assert_eq!(span_rows(Some("999999"), 3), 3);
        assert_eq!(span_rows(Some("-8"), 15), 1);
        let mut sizes = [4, 5, 6];
        reserve_height(&mut sizes, 80, 4);
        assert_eq!(sizes, [24, 24, 24]);
        reserve_height(&mut sizes[1..], 32, 4);
        assert_eq!(sizes, [24, 24, 24]);
    }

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
