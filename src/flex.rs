//! Main-axis allocation for Katakage's first flex subset. CSS layout owns
//! the items and their intrinsic guesses; this module handles integer tracks.
use crate::box_model::Length;
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Justify {
    #[default]
    Start,
    Center,
    End,
    SpaceBetween,
}
#[derive(Clone, Debug)]
pub(crate) struct Flex {
    pub(crate) column: bool,
    pub(crate) wrap: bool,
    pub(crate) gap: Length,
    pub(crate) justify: Justify,
    pub(crate) basis: Option<Length>,
    pub(crate) grow: u16,
    pub(crate) shrink: u16,
}
impl Default for Flex {
    fn default() -> Self {
        Self {
            column: false,
            wrap: false,
            gap: Length::ZERO,
            justify: Justify::Start,
            basis: None,
            grow: 0,
            shrink: 128,
        }
    }
}
#[derive(Clone, Copy, Debug)]
pub(crate) struct Request {
    pub(crate) basis: i32,
    pub(crate) grow: u16,
    pub(crate) shrink: u16,
}
#[derive(Clone, Copy, Debug)]
pub(crate) struct Track {
    pub(crate) x: i32,
    pub(crate) width: i32,
}
pub(crate) fn rows(
    req: &[Request],
    width: i32,
    gap: i32,
    wrap: bool,
    justify: Justify,
) -> Vec<Vec<Track>> {
    let gap = gap.clamp(0, 4096);
    let width = width.max(1);
    let mut output = vec![];
    let mut start = 0;
    while start < req.len() {
        let mut end = start;
        let mut natural = 0i32;
        while end < req.len() {
            let w = req[end].basis.max(1);
            let sep = if end == start { 0 } else { gap };
            if wrap && end > start && natural + sep + w > width {
                break;
            }
            natural += sep + w;
            end += 1;
        }
        let mut sizes = req[start..end]
            .iter()
            .map(|r| r.basis.max(1))
            .collect::<Vec<_>>();
        let free = width - natural;
        if free != 0 {
            let weights = req[start..end]
                .iter()
                .map(|r| {
                    if free > 0 {
                        i64::from(r.grow)
                    } else {
                        i64::from(r.shrink) * i64::from(r.basis.max(1))
                    }
                })
                .collect::<Vec<_>>();
            let mut remain = weights.iter().sum::<i64>();
            let mut px = i64::from(free);
            for (size, weight) in sizes.iter_mut().zip(weights) {
                if weight == 0 || remain == 0 {
                    continue;
                }
                let delta = (px * weight / remain) as i32;
                let used = delta.max(1 - *size);
                *size += used;
                px -= i64::from(used);
                remain -= weight;
            }
        }
        let remainder =
            (width - (sizes.iter().sum::<i32>() + gap * (sizes.len() as i32 - 1))).max(0);
        let mut x = match justify {
            Justify::Start | Justify::SpaceBetween => 0,
            Justify::Center => remainder / 2,
            Justify::End => remainder,
        };
        let mut row = Vec::with_capacity(sizes.len());
        let seams = (sizes.len() as i32 - 1).max(1);
        for (i, w) in sizes.into_iter().enumerate() {
            let between = if justify == Justify::SpaceBetween {
                let i = i as i32;
                remainder * (i + 1) / seams - remainder * i / seams
            } else {
                0
            };
            row.push(Track { x, width: w });
            x += w + gap + between;
        }
        output.push(row);
        start = end;
    }
    output
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn distributes_growth_shrink_wrap_and_even_remainders() {
        let r = Request {
            basis: 50,
            grow: 1,
            shrink: 1,
        };
        let span = rows(&[r, r], 131, 10, false, Justify::Start);
        assert_eq!(
            (span[0][0].width, span[0][1].width, span[0][1].x),
            (60, 61, 70)
        );
        assert_eq!(rows(&[r, r, r], 120, 10, true, Justify::Start).len(), 2);
        let row = &rows(&[r, r], 89, 10, false, Justify::Start)[0];
        assert_eq!(row[1].x + row[1].width, 89);
        let no_grow = Request {
            basis: 30,
            grow: 0,
            shrink: 1,
        };
        let row = &rows(
            &[no_grow, no_grow, no_grow],
            101,
            0,
            false,
            Justify::SpaceBetween,
        )[0];
        assert_eq!((row[1].x, row[2].x), (35, 71));
    }
}
