//! A small explicit-column grid: fixed/percent/em and fractional tracks, bounded
//! repeat(), source-order placement, spans and uniform gaps. No implicit sizing.
use crate::box_model::Length;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Track {
    Fixed(Length),
    Fraction(i32),
}
#[derive(Clone, Debug)]
pub(crate) struct Grid {
    pub(crate) template: Vec<Track>,
    pub(crate) gap: Length,
    pub(crate) span: usize,
}
impl Default for Grid {
    fn default() -> Self {
        Self {
            template: vec![],
            gap: Length::ZERO,
            span: 1,
        }
    }
}
pub(crate) fn template(raw: &str) -> Option<Vec<Track>> {
    if raw == "none" {
        return Some(vec![]);
    }
    fn parse(raw: &str, repeat: bool, out: &mut Vec<Track>) -> Option<()> {
        let mut start = 0;
        let mut level = 0u32;
        for (i, c) in raw.char_indices().chain(std::iter::once((raw.len(), ' '))) {
            if c == '(' {
                level += 1;
            } else if c == ')' {
                level = level.checked_sub(1)?;
            }
            if !c.is_ascii_whitespace() || level != 0 {
                continue;
            }
            let token = raw[start..i].trim();
            start = i + c.len_utf8();
            if token.is_empty() {
                continue;
            }
            if let Some(content) = token
                .strip_prefix("repeat(")
                .and_then(|v| v.strip_suffix(')'))
            {
                if !repeat {
                    return None;
                }
                let (n, part) = content.split_once(',')?;
                let count = n.trim().parse::<usize>().ok()?;
                if !(1..=64).contains(&count) {
                    return None;
                }
                let mut pattern = vec![];
                parse(part.trim(), false, &mut pattern)?;
                if pattern.is_empty() || pattern.len() * count + out.len() > 64 {
                    return None;
                }
                for _ in 0..count {
                    out.extend(&pattern);
                }
            } else {
                let track = if token == "auto" {
                    Track::Fraction(1000)
                } else if let Some(q) = token.strip_suffix("fr") {
                    let f = q.parse::<f32>().ok()?;
                    if !f.is_finite() || f <= 0. || f > 256. {
                        return None;
                    }
                    Track::Fraction((f * 1000.).round().max(1.) as i32)
                } else {
                    Track::Fixed(Length::parse(token)?)
                };
                out.push(track);
                if out.len() > 64 {
                    return None;
                }
            }
        }
        (level == 0).then_some(())
    }
    let mut tracks = vec![];
    parse(raw, true, &mut tracks)?;
    (!tracks.is_empty()).then_some(tracks)
}
#[derive(Debug)]
pub(crate) struct Tracks {
    columns: Vec<i32>,
    starts: Vec<i32>,
    pub(crate) gap: i32,
}
impl Tracks {
    pub(crate) fn new(template: &[Track], width: i32, font: i32, gap: i32) -> Self {
        let template = if template.is_empty() {
            &[Track::Fraction(1000)][..]
        } else {
            template
        };
        let count = template.len() as i32;
        let gap = gap.clamp(0, ((width - count).max(0) / (count - 1).max(1)));
        let pixels = (width - gap * (count - 1)).max(count);
        let mut widths = template
            .iter()
            .map(|t| match t {
                Track::Fixed(l) => l.resolve(width, font).max(1),
                Track::Fraction(_) => 1,
            })
            .collect::<Vec<_>>();
        let mut remain = pixels - widths.iter().sum::<i32>();
        if remain >= 0 {
            let mut weight = template
                .iter()
                .filter_map(|t| {
                    if let Track::Fraction(q) = t {
                        Some(*q)
                    } else {
                        None
                    }
                })
                .sum::<i32>();
            for (i, t) in template.iter().enumerate() {
                if let Track::Fraction(q) = t {
                    let n = (i64::from(remain) * i64::from(*q) / i64::from(weight)) as i32;
                    widths[i] += n;
                    remain -= n;
                    weight -= q;
                }
            }
        } else {
            // The local preview avoids overflowing a container when fixed
            // tracks cannot fit. Real CSS overflow/auto-placement is separate.
            let mut weight = widths.iter().map(|n| n - 1).sum::<i32>();
            for w in &mut widths {
                let cut = if weight > 0 {
                    ((i64::from(-remain) * i64::from(*w - 1) / i64::from(weight)) as i32)
                        .min(*w - 1)
                } else {
                    0
                };
                weight -= *w - 1;
                *w -= cut;
                remain += cut;
            }
        }
        let mut starts = Vec::with_capacity(widths.len());
        let mut x = 0;
        for &w in &widths {
            starts.push(x);
            x += w + gap;
        }
        Self {
            columns: widths,
            starts,
            gap,
        }
    }
    pub(crate) fn len(&self) -> usize {
        self.columns.len()
    }
    pub(crate) fn area(&self, start: usize, span: usize) -> (i32, i32) {
        let s = start.min(self.len() - 1);
        let end = (s + span.max(1)).min(self.len()) - 1;
        let x = self.starts[s];
        (x, self.starts[end] + self.columns[end] - x)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn repeat_tracks_fixed_values_and_a_span_terminate_at_the_right_edge() {
        let tpl = template("100px repeat(2, 1fr 2fr)").unwrap();
        let t = Tracks::new(&tpl, 500, 18, 8);
        assert_eq!(tpl.len(), 5);
        let (x, w) = t.area(0, 5);
        assert_eq!((x, w), (0, 500));
        assert_eq!(t.area(0, 1), (0, 100));
        assert!(t.area(2, 1).1 > t.area(1, 1).1);
        assert!(template("repeat(65,1fr)").is_none());
        assert!(template("repeat(3, repeat(2, 1fr))").is_none());
    }
}
