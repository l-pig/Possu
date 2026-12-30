//! Downward scrolling capture. Match the last accepted viewport, not the
//! whole document, and splice inside its overlap to avoid repeating fixed bars.
use std::collections::HashMap;
mod rail;
mod target;
pub use target::{Hit, Target};

const MAX_PIXELS: usize = 40_000_000;
const MAX_HEIGHT: usize = 32_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Update {
    Added(usize),
    Unchanged,
    Unmatched,
    Limit,
}

pub struct Stitcher {
    width: usize,
    usable: usize,
    previous: Vec<[u64; 3]>,
    features: Vec<Row>,
    rail: rail::Tracker,
    pixels: Vec<u32>,
}

fn signatures(pixels: &[u32], w: usize, usable: usize) -> Vec<[u64; 3]> {
    // Independent strips tolerate fixed side panels
    // and a small animated region without relying on a single scanline.
    pixels
        .chunks_exact(w)
        .map(|row| {
            std::array::from_fn(|i| {
                let strip = &row[i * usable / 3..(i + 1) * usable / 3];
                strip.iter().fold(0xcbf29ce484222325u64, |acc, c| {
                    (acc ^ (c & 0xffffff) as u64).wrapping_mul(0x100000001b3)
                })
            })
        })
        .collect()
}

fn alignment(old: &[[u64; 3]], new: &[[u64; 3]]) -> Option<(usize, usize)> {
    let h = old.len();
    let mut votes = vec![0usize; h];
    // Repeated backgrounds, table rules and identical rows cannot by
    // themselves establish a scroll distance. Vote only with unique strips.
    for i in 0..3 {
        let positions = |rows: &[[u64; 3]]| {
            let mut pos = HashMap::with_capacity(h);
            for (y, row) in rows.iter().enumerate() {
                pos.entry(row[i]).and_modify(|v| *v = h).or_insert(y);
            }
            pos
        };
        let before = positions(old);
        for (sig, y) in positions(new) {
            if let Some(&x) = before.get(&sig)
                && x < h
                && x > y
            {
                votes[x - y] += 1;
            }
        }
    }
    let (shift, &best) = votes.iter().enumerate().max_by_key(|(_, v)| *v)?;
    if best < 4
        || h - shift < 16.max((h * 15).div_ceil(100))
        || votes
            .iter()
            .enumerate()
            .any(|(s, &n)| s != shift && n * 2 >= best)
    {
        return None;
    }
    // Verify the proposed offset against changed content. Ignore stationary
    // strips (sticky headers, footers, sidebars) and require a real overlap.
    let mut hits = 0;
    let mut checked = 0;
    let mut matching_rows = Vec::new();
    for y in 0..h - shift {
        let mut matched = false;
        for i in 0..3 {
            if new[y][i] == old[y][i] || old[y + shift][i] == new[y + shift][i] {
                continue;
            }
            checked += 1;
            if new[y][i] == old[y + shift][i] {
                hits += 1;
                matched = true;
            }
        }
        if matched {
            matching_rows.push(y);
        }
    }
    if matching_rows.len() < 4 || hits * 4 < checked * 3 {
        return None;
    }
    Some((shift, matching_rows[matching_rows.len() / 2]))
}

// Exact row hashes are deliberately strict. If the compositor changed some
// pixels, compare sparse, moving edges instead of matching flat backgrounds.
// The retained sample of the last accepted viewport includes fixed headers.
const COLS: usize = 96;
type Row = [i16; COLS];

fn edges(pixels: &[u32], width: usize, usable: usize) -> Vec<Row> {
    let light =
        |p: u32| (((p >> 16 & 255) * 77 + (p >> 8 & 255) * 150 + (p & 255) * 29) >> 8) as i16;
    pixels
        .chunks_exact(width)
        .map(|row| {
            std::array::from_fn(|i| {
                let x = i * usable / COLS;
                let end = ((i + 1) * usable / COLS).max(x + 1).min(usable - 1);
                light(row[end]) - light(row[x])
            })
        })
        .collect()
}

fn edge_alignment(old: &[Row], new: &[Row]) -> Option<(usize, usize)> {
    let h = old.len();
    let min_overlap = 16.max((h * 15).div_ceil(100));
    // Only edges which moved can vote. Spread votes over the viewport so a
    // single scrolling ticker or animated icon cannot dominate the result.
    let mut anchors = Vec::new();
    for (y, row) in new.iter().enumerate() {
        for start in (0..COLS).step_by(16) {
            let x = (start..start + 16)
                .filter(|&x| (row[x] - old[y][x]).abs() >= 24)
                .max_by_key(|&x| row[x].abs());
            if let Some(x) = x
                && row[x].abs() >= 32
            {
                anchors.push((y, x, row[x]));
            }
        }
    }
    let stride = anchors.len().div_ceil(640).max(1);
    let anchors: Vec<_> = anchors.into_iter().step_by(stride).collect();
    if anchors.len() < 12 {
        return None;
    }
    let mut peaks = Vec::new();
    for shift in 1..=h - min_overlap {
        let mut hits = 0;
        let mut total = 0;
        let mut first = h;
        let mut last = 0;
        for &(y, x, value) in &anchors {
            if y + shift >= h {
                break;
            }
            total += 1;
            let delta = (value - old[y + shift][x]).abs();
            if delta <= 18.max(value.abs() / 4) {
                hits += 1;
                first = first.min(y);
                last = y;
            }
        }
        if total < 12 {
            break;
        }
        if hits >= 10 && hits * 100 >= total * 60 && last >= first + 6 {
            // A short accidental match should not beat a well supported one.
            peaks.push((hits * 1000 / (total + 8), shift));
        }
    }
    peaks.sort_unstable_by(|a, b| b.cmp(a));
    let &(best, shift) = peaks.first()?;
    if peaks
        .iter()
        .skip(1)
        .any(|&(score, _)| score * 100 >= best * 95)
    {
        return None;
    }
    let mut rows = Vec::new();
    let mut columns = [false; COLS];
    for &(y, x, v) in &anchors {
        if y + shift < h && (v - old[y + shift][x]).abs() <= 18.max(v.abs() / 4) {
            rows.push(y);
            columns[x] = true;
        }
    }
    if rows.len() < 10 || columns.iter().filter(|&&v| v).count() < 3 {
        return None;
    }
    Some((shift, rows[rows.len() / 2]))
}

impl Stitcher {
    pub fn new(width: usize, first: &[u32]) -> Option<Self> {
        if width < 16
            || first.len() > MAX_PIXELS
            || !first.len().is_multiple_of(width)
            || !(32..=MAX_HEIGHT).contains(&(first.len() / width))
        {
            return None;
        }
        let mut pixels = Vec::new();
        pixels.try_reserve_exact(first.len()).ok()?;
        pixels.extend_from_slice(first);
        let rail = rail::Tracker::start(first, width);
        let usable = rail.match_width(width);
        Some(Self {
            width,
            usable,
            previous: signatures(first, width, usable),
            features: edges(first, width, usable),
            rail,
            pixels,
        })
    }
    pub fn height(&self) -> usize {
        self.pixels.len() / self.width
    }
    pub fn pixels(&self) -> &[u32] {
        &self.pixels
    }
    pub fn push(&mut self, next: &[u32]) -> Update {
        if next.len() != self.previous.len() * self.width {
            return Update::Unmatched;
        }
        let rows = signatures(next, self.width, self.usable);
        if rows == self.previous {
            return Update::Unchanged;
        }
        let features = edges(next, self.width, self.usable);
        let Some((shift, seam)) =
            alignment(&self.previous, &rows).or_else(|| edge_alignment(&self.features, &features))
        else {
            // A blinking caret, scrollbar fade or tiny color variation may
            // change all hashes even when the page has stopped moving.
            let changed = self
                .features
                .iter()
                .flatten()
                .zip(features.iter().flatten())
                .filter(|(a, b)| (**a - **b).abs() >= 20)
                .take(12)
                .count();
            if changed < 12 && self.features.iter().flatten().any(|c| c.abs() >= 32) {
                return Update::Unchanged;
            }
            return Update::Unmatched;
        };
        let extra = shift * self.width;
        if self.height() + shift > MAX_HEIGHT
            || self.pixels.len() + extra > MAX_PIXELS
            || self.pixels.try_reserve(extra).is_err()
        {
            return Update::Limit;
        }
        self.pixels
            .truncate(self.pixels.len() - next.len() + extra + seam * self.width);
        self.pixels.extend_from_slice(&next[seam * self.width..]);
        self.rail.accepted(next, self.width, &mut self.pixels, seam);
        self.previous = rows;
        self.features = features;
        Update::Added(shift)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn page(offset: usize, h: usize) -> Vec<u32> {
        (0..h * 80)
            .map(|p| {
                let (x, y) = (p % 80, p / 80);
                if y < 8 {
                    0x335577
                } else if y >= h - 6 {
                    0x224466
                } else if x < 22 {
                    0x808080
                } else {
                    ((y + offset) * 251 + x) as u32
                }
            })
            .collect()
    }
    #[test]
    fn fixed_bars_and_last_short_scroll() {
        let mut s = Stitcher::new(80, &page(0, 120)).unwrap();
        let mut offset = 0;
        for step in [58, 31, 1, 2] {
            offset += step;
            assert_eq!(s.push(&page(offset, 120)), Update::Added(step));
            assert_eq!(s.pixels(), page(0, 120 + offset));
        }
    }
    #[test]
    fn rejected_frames_do_not_advance_reference() {
        let mut s = Stitcher::new(80, &page(50, 120)).unwrap();
        assert_eq!(s.push(&page(50, 120)), Update::Unchanged);
        for frame in [page(0, 120), page(250, 120), page(50, 80)] {
            assert_eq!(s.push(&frame), Update::Unmatched);
        }
        assert_eq!(s.push(&page(70, 120)), Update::Added(20));
        assert_eq!(s.pixels(), page(50, 140));
    }
    #[test]
    fn ambiguous_rows_and_size_limit() {
        let repeated = |start: usize| {
            (start..start + 80)
                .flat_map(|n| [n as u32 % 8; 40])
                .collect::<Vec<_>>()
        };
        let mut s = Stitcher::new(40, &repeated(0)).unwrap();
        assert_eq!(s.push(&repeated(3)), Update::Unmatched);
        assert!(Stitcher::new(0, &[]).is_none());
        let mut s = Stitcher::new(80, &page(0, MAX_HEIGHT)).unwrap();
        assert_eq!(s.push(&page(10, MAX_HEIGHT)), Update::Limit);
        assert_eq!(s.height(), MAX_HEIGHT);
    }

    #[test]
    fn matches_repainted_text_and_ignores_stationary_chrome() {
        let document = |offset: usize, tint: u32| {
            (0..384 * 240)
                .map(|p| {
                    let (x, y) = (p % 384, p / 384);
                    let row = offset + y;
                    let ink = if y < 24 || x < 60 || y >= 220 {
                        0x555555
                    } else if row % 24 < 13 && (x * 29 + row * 17 + row / 24 * 137) % 317 < 138 {
                        0x222222
                    } else {
                        0xfafafa
                    };
                    ink + tint
                })
                .collect::<Vec<u32>>()
        };
        let first = document(0, 0);
        let next = document(86, 0x030303);
        assert!(alignment(&signatures(&first, 384, 368), &signatures(&next, 384, 368)).is_none());
        let mut s = Stitcher::new(384, &first).unwrap();
        assert_eq!(s.push(&next), Update::Added(86));
        assert_eq!(s.push(&document(86, 0)), Update::Unchanged);
        assert_eq!(s.push(&document(172, 0)), Update::Added(86));
        assert_eq!(s.height(), 412);
        assert_eq!(s.push(&document(86, 0x020202)), Update::Unmatched);
        assert_eq!(s.height(), 412);
    }

    // Explorer detail view: the document moves up, the narrow thumb moves
    // down on a fixed rail, and the column header stays at the top.
    fn explorer(offset: usize, top: usize, scale: usize, track: u32) -> Vec<u32> {
        let w = 144 * scale;
        let h = 240 * scale;
        let mut pixels = vec![track; w * h];
        for y in 0..h {
            let row = &mut pixels[y * w..(y + 1) * w];
            let doc_y = if y < 18 * scale { y } else { y + offset };
            for (x, c) in row[..w - 16 * scale].iter_mut().enumerate() {
                *c = ((doc_y * 257 + x) as u32) & 0xffffff;
            }
            // A permanent separator beside the moving scrollbar.
            row[w - 16 * scale] = 0xaaaaaa;
            if (top..top + 100 * scale).contains(&y) {
                let c = if y == top || y == top + 100 * scale - 1 {
                    0x929292
                } else {
                    0x858585
                };
                row[w - 9 * scale..w - 7 * scale].fill(c);
            }
        }
        pixels
    }

    #[test]
    fn moving_thumb_does_not_repeat_in_output() {
        for (scale, track) in [(1, 0xf0f0f0), (2, 0x242424)] {
            let w = 144 * scale;
            let mut s = Stitcher::new(w, &explorer(0, 17 * scale, scale, track)).unwrap();
            for (offset, top) in [(64, 44), (128, 71), (192, 98), (211, 106)] {
                assert!(matches!(
                    s.push(&explorer(offset * scale, top * scale, scale, track)),
                    Update::Added(_)
                ));
            }
            assert_eq!(s.height(), 451 * scale);
            for (y, row) in s.pixels().chunks_exact(w).enumerate() {
                assert!(
                    row[w - 16 * scale + 1..].iter().all(|&p| p == track),
                    "thumb at y={y}"
                );
                assert_eq!(row[w - 16 * scale], 0xaaaaaa);
                assert_eq!(
                    row[w - 16 * scale - 1],
                    (y * 257 + w - 16 * scale - 1) as u32
                );
            }
        }
    }

    #[test]
    fn static_right_edge_is_not_erased() {
        let first = explorer(0, 17, 1, 0xf0f0f0);
        let mut s = Stitcher::new(144, &first).unwrap();
        assert_eq!(s.push(&explorer(0, 50, 1, 0xf0f0f0)), Update::Unchanged);
        assert_eq!(s.pixels(), first);
        assert_eq!(s.push(&explorer(64, 17, 1, 0xf0f0f0)), Update::Added(64));
        assert_eq!(s.pixels()[24 * 144 + 135], 0x858585);
    }
}
