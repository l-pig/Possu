//! Detect a narrow thumb on a flat right-hand rail. Content moves up when
//! scrolling down, while the thumb moves down. A single frame proves neither.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Rail {
    left: usize,
    right: usize,
    background: u32,
}

#[derive(Clone, Copy)]
struct Thumb {
    rail: Rail,
    top: usize,
    bottom: usize,
}

impl Thumb {
    fn height(self) -> usize {
        self.bottom - self.top
    }

    fn find(frame: &[u32], width: usize) -> Option<Self> {
        let height = frame.len() / width;
        let mut best = None;
        for left in (width.saturating_sub(48).max(2)..width - 2).rev() {
            let mut y = 0;
            while y < height {
                let row = &frame[y * width..(y + 1) * width];
                let bg = row[left - 1] & 0xffffff;
                if row[left] & 0xffffff == bg || row[left - 2] & 0xffffff != bg {
                    y += 1;
                    continue;
                }
                let mut right = left + 1;
                while right < width && right - left <= 24 && row[right] & 0xffffff != bg {
                    right += 1;
                }
                if right + 1 >= width || right - left > 24 || row[right + 1] & 0xffffff != bg {
                    y += 1;
                    continue;
                }
                let rail = Rail {
                    left,
                    right,
                    background: bg,
                };
                let top = y;
                y += 1;
                while y < height && rail.occupied(&frame[y * width..(y + 1) * width]) {
                    y += 1;
                }
                if y - top < 12.max((right - left) * 2) || top == 0 || y == height {
                    continue;
                }
                // Rounded caps can be narrower than the body. Include them
                // only when both ends terminate in uninterrupted track.
                let mut t = top;
                while t > 0
                    && top - t < right - left
                    && rail.cap(&frame[(t - 1) * width..t * width])
                {
                    t -= 1;
                }
                let mut b = y;
                while b < height
                    && b - y < right - left
                    && rail.cap(&frame[b * width..(b + 1) * width])
                {
                    b += 1;
                }
                if t == 0
                    || b == height
                    || ![t - 1, b].into_iter().all(|j| {
                        frame[j * width + left - 2..j * width + right + 2]
                            .iter()
                            .all(|p| p & 0xffffff == bg)
                    })
                {
                    continue;
                }
                let candidate = Self {
                    rail,
                    top: t,
                    bottom: b,
                };
                if best.is_none_or(|old: Self| candidate.height() > old.height()) {
                    best = Some(candidate);
                }
            }
        }
        best
    }
}
impl Rail {
    fn occupied(self, row: &[u32]) -> bool {
        let bg = self.background;
        row[self.left - 1] & 0xffffff == bg
            && row[self.right] & 0xffffff == bg
            && row[self.left..self.right]
                .iter()
                .all(|p| p & 0xffffff != bg)
    }
    fn cap(self, row: &[u32]) -> bool {
        let mid = (self.left + self.right) / 2;
        row[self.left - 1] & 0xffffff == self.background
            && row[self.right] & 0xffffff == self.background
            && row[mid] & 0xffffff != self.background
    }
}

#[derive(Default)]
pub(super) struct Tracker {
    last: Option<Thumb>,
    confirmed: Option<Rail>,
    pending: Vec<(usize, usize)>,
}
impl Tracker {
    pub(super) fn start(frame: &[u32], width: usize) -> Self {
        let mut tracker = Self::default();
        if let Some(t) = Thumb::find(frame, width) {
            tracker.last = Some(t);
            tracker.pending.push((t.top, t.bottom));
        }
        tracker
    }
    // Keep the samples at identical x positions throughout the capture.
    pub(super) fn match_width(&self, width: usize) -> usize {
        let fallback = width - 16.min(width / 10);
        self.last
            .map_or(fallback, |t| fallback.min(t.rail.left.max(width / 2)))
    }

    pub(super) fn accepted(
        &mut self,
        frame: &[u32],
        width: usize,
        output: &mut [u32],
        seam: usize,
    ) {
        let offset = (output.len() - frame.len()) / width;
        // Keep only portions that survived the splice, including frames
        // where the scrollbar rounded a small scroll to zero movement.
        let cut = offset + seam;
        self.pending.retain_mut(|(start, end)| {
            *end = (*end).min(cut);
            *start < *end
        });
        let Some(t) = Thumb::find(frame, width) else {
            return;
        };
        let rail = t.rail;
        let previous = self.last.replace(t);
        if let Some(old) = previous {
            if old.rail != rail || old.height().abs_diff(t.height()) > 2 || t.top < old.top {
                self.pending.clear();
                self.confirmed = None;
            } else if t.top > old.top && t.bottom > old.bottom {
                self.confirmed = Some(rail);
            }
        }
        if t.bottom > seam {
            self.pending
                .push((offset + t.top.max(seam), offset + t.bottom));
        }
        if self.confirmed == Some(rail) {
            for (start, end) in self.pending.drain(..) {
                for row in output[start * width..end * width].chunks_exact_mut(width) {
                    if rail.cap(row) {
                        let bg = row[rail.left - 1];
                        row[rail.left..rail.right].fill(bg);
                    }
                }
            }
        }
    }
}
