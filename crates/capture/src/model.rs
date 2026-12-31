#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Point {
    pub x: i32,
    pub y: i32,
}
pub fn toward(a: Point, b: Point, d: f32) -> Point {
    let t = d / distance(a, b).max(1.);
    pt(
        a.x + ((b.x - a.x) as f32 * t).round() as i32,
        a.y + ((b.y - a.y) as f32 * t).round() as i32,
    )
}
pub fn distance(a: Point, b: Point) -> f32 {
    ((a.x - b.x) as f32).hypot((a.y - b.y) as f32)
}
pub fn pt(x: i32, y: i32) -> Point {
    Point { x, y }
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Area {
    pub l: i32,
    pub t: i32,
    pub r: i32,
    pub b: i32,
}
impl Area {
    pub fn between(a: Point, b: Point) -> Self {
        Self {
            l: a.x.min(b.x),
            t: a.y.min(b.y),
            r: a.x.max(b.x),
            b: a.y.max(b.y),
        }
    }
    pub fn w(self) -> i32 {
        self.r - self.l
    }
    pub fn h(self) -> i32 {
        self.b - self.t
    }
    pub fn contains(self, p: Point) -> bool {
        p.x >= self.l && p.x < self.r && p.y >= self.t && p.y < self.b
    }
    pub fn clamp(self, p: Point) -> Point {
        pt(p.x.clamp(self.l, self.r), p.y.clamp(self.t, self.b))
    }
    pub fn moved(self, delta: Point, bounds: Self) -> Self {
        let x = delta.x.clamp(bounds.l - self.l, bounds.r - self.r);
        let y = delta.y.clamp(bounds.t - self.t, bounds.b - self.b);
        Self {
            l: self.l + x,
            r: self.r + x,
            t: self.t + y,
            b: self.b + y,
        }
    }
}
#[test]
fn selection_stays_on_desktop() {
    let screen = Area::between(pt(0, 0), pt(1920, 1080));
    let a = Area::between(pt(300, 400), screen.clamp(pt(-10, 20)));
    assert_eq!((a.w(), a.h()), (300, 380));
    let b = a.moved(pt(3000, -999), screen);
    assert_eq!(b, Area::between(pt(1620, 0), pt(1920, 380)));
    assert!(!b.contains(pt(1920, 100)));
}

pub const COLORS: [u32; 5] = [0xef4444, 0x2563eb, 0xf59e0b, 0x10b981, 0x0f172a];
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Tool {
    Rect,
    Oval,
    Arrow,
    Pen,
    Highlighter,
    Eraser,
    Mosaic,
    Text,
    Number,
}
pub const TOOLS: [Tool; 9] = [
    Tool::Rect,
    Tool::Oval,
    Tool::Arrow,
    Tool::Pen,
    Tool::Highlighter,
    Tool::Eraser,
    Tool::Mosaic,
    Tool::Text,
    Tool::Number,
];
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Arrow {
    #[default]
    Solid,
    Curve,
    Hollow,
    Double,
    OpenCurve,
}

impl Arrow {
    pub fn bend(self) -> f32 {
        match self {
            Self::Curve => 0.38,
            Self::OpenCurve => 0.23,
            _ => 0.,
        }
    }
    pub const STYLES: [Self; 4] = [Self::Solid, Self::Curve, Self::Hollow, Self::Double];
    pub fn next(self) -> Self {
        match self {
            Self::Solid => Self::Curve,
            Self::Curve => Self::Hollow,
            Self::Hollow => Self::Double,
            Self::Double => Self::OpenCurve,
            Self::OpenCurve => Self::Solid,
        }
    }
}

#[derive(Clone)]
pub struct Mark {
    pub dpi: i32,
    pub tool: Tool,
    pub arrow: Arrow,
    badge_radius: Option<i32>,
    pub start: Point,
    pub end: Point,
    pub path: Vec<Point>,
    pub mosaic_brush: bool,
    pub(crate) samples: Vec<crate::brush::Sample>,
    pub flex: u8,
    pub(crate) cuts: Vec<crate::eraser::Cut>,
    pub text: String,
    pub color: u32,
    pub width: i32,
}
impl Mark {
    pub fn new(tool: Tool, p: Point, color: u32, width: i32) -> Self {
        Self {
            tool,
            arrow: Arrow::default(),
            badge_radius: None,
            dpi: 96,
            start: p,
            end: p,
            path: vec![p],
            mosaic_brush: false,
            samples: Vec::new(),
            flex: 10,
            cuts: Vec::new(),
            text: String::new(),
            color,
            width,
        }
    }
    pub fn extend(&mut self, p: Point) {
        if self.tool.brush() {
            return self.brush_to(p, Default::default());
        }
        if (self.tool == Tool::Eraser || self.mosaic_brush) && self.end != p {
            self.path.push(p);
        }
        self.end = p;
    }
    pub fn valid(&self) -> bool {
        match self.tool {
            Tool::Text => !self.text.is_empty(),
            Tool::Eraser => false,
            Tool::Mosaic if self.mosaic_brush => true,
            Tool::Number | Tool::Pen | Tool::Highlighter => true,
            Tool::Arrow => self.start != self.end,
            _ => self.start.x != self.end.x && self.start.y != self.end.y,
        }
    }
}
impl Mark {
    pub fn radius(&self) -> i32 {
        self.badge_radius
            .unwrap_or_else(|| (14 * self.dpi + 48) / 96)
    }

    pub fn has_leader(&self) -> bool {
        self.tool == Tool::Number
            && distance(self.start, self.end) > (self.radius() + 3 * self.dpi / 96) as f32
    }

    /// Conservative paint bounds, including rim, head wings, and the
    /// quadratic control point (which can lie outside the endpoint box).
    pub fn step_damage(&self, clip: Area) -> Area {
        let mut a = self.badge_bounds();
        let mut pad = (self.dpi * 3 + 95) / 96 + 2;
        if self.has_leader() {
            let p = self.arrow_start();
            let q = self.end;
            let bend = self.arrow.bend();
            let cx = (p.x as f32 + q.x as f32 - (q.y - p.y) as f32 * bend) * 0.5;
            let cy = (p.y as f32 + q.y as f32 + (q.x - p.x) as f32 * bend) * 0.5;
            a.l = a.l.min(q.x).min(cx.floor() as i32);
            a.t = a.t.min(q.y).min(cy.floor() as i32);
            a.r = a.r.max(q.x).max(cx.ceil() as i32);
            a.b = a.b.max(q.y).max(cy.ceil() as i32);
            pad += ((8 + 2 * self.width).min(44) * self.dpi + 95) / 96;
        }
        Area {
            l: (a.l - pad).max(clip.l),
            t: (a.t - pad).max(clip.t),
            r: (a.r + pad).min(clip.r),
            b: (a.b + pad).min(clip.b),
        }
    }
    pub fn badge_bounds(&self) -> Area {
        let p = self.start;
        let r = self.radius();
        Area::between(pt(p.x - r, p.y - r), pt(p.x + r, p.y + r))
    }
    pub fn arrow_start(&self) -> Point {
        if !self.has_leader() {
            return self.start;
        }
        toward(self.start, self.end, self.radius() as f32)
    }
    pub fn arrow_path(&self) -> Vec<Point> {
        let p = self.arrow_start();
        let q = self.end;
        if !matches!(self.arrow, Arrow::Curve | Arrow::OpenCurve) {
            return vec![p, q];
        }
        let (dx, dy) = ((q.x - p.x) as f32, (q.y - p.y) as f32);
        let steps = ((distance(p, q) / 5.) as usize).clamp(8, 128);
        (0..=steps)
            .map(|i| {
                let t = i as f32 / steps as f32;
                let k = self.arrow.bend() * t * (1. - t);
                pt(
                    p.x + (dx * t - dy * k).round() as i32,
                    p.y + (dy * t + dx * k).round() as i32,
                )
            })
            .collect()
    }
    pub fn hit(&self, p: Point) -> bool {
        if self.mosaic_brush {
            return self.mosaic_hit(p);
        }
        if self.tool.brush() {
            return self.cut_alpha(p) < 128 && self.brush_hit(p);
        }
        if !matches!(self.tool, Tool::Number | Tool::Arrow) {
            return self.bounds().contains(p);
        }
        let tolerance = (self.width + 4) as f32 * self.dpi as f32 / 96.;
        if self.tool == Tool::Number {
            if distance(p, self.start) <= self.radius() as f32 + tolerance {
                return true;
            }
            if !self.has_leader() {
                return false;
            }
        }
        self.arrow_path().windows(2).any(|pair| {
            let [a, b] = [pair[0], pair[1]];
            let dx = (b.x - a.x) as f32;
            let dy = (b.y - a.y) as f32;
            let t = (((p.x - a.x) as f32 * dx + (p.y - a.y) as f32 * dy)
                / (dx * dx + dy * dy).max(1.))
            .clamp(0., 1.);
            distance(
                p,
                pt(a.x + (t * dx).round() as i32, a.y + (t * dy).round() as i32),
            ) <= tolerance
        })
    }

    pub fn bounds(&self) -> Area {
        if self.mosaic_brush {
            return self.mosaic_bounds();
        }
        let p = self.start;
        let mut a = match self.tool {
            Tool::Number => {
                let r = self.radius();
                let q = if self.has_leader() { self.end } else { p };
                Area {
                    l: (p.x - r).min(q.x),
                    t: (p.y - r).min(q.y),
                    r: (p.x + r).max(q.x),
                    b: (p.y + r).max(q.y),
                }
            }
            Tool::Text => {
                let size = ((self.width * self.dpi + 48) / 96).max(1);
                let n = self
                    .text
                    .chars()
                    .map(|c| if c.is_ascii() { size / 2 } else { size })
                    .sum::<i32>();
                Area::between(p, pt(p.x + n, p.y + size + 4))
            }
            Tool::Pen | Tool::Highlighter => {
                self.path.iter().fold(Area::between(p, p), |a, q| Area {
                    l: a.l.min(q.x),
                    t: a.t.min(q.y),
                    r: a.r.max(q.x),
                    b: a.b.max(q.y),
                })
            }
            _ => Area::between(p, self.end),
        };
        a.r = a.r.max(a.l + 1);
        a.b = a.b.max(a.t + 1);
        a
    }
    pub fn transformed(&self, a: Area) -> Self {
        let old = self.bounds();
        let scale = |p: Point| {
            pt(
                a.l + ((p.x - old.l) as i64 * a.w() as i64 / old.w() as i64) as i32,
                a.t + ((p.y - old.t) as i64 * a.h() as i64 / old.h() as i64) as i32,
            )
        };
        let mut m = self.clone();
        m.start = scale(self.start);
        m.end = if self.tool == Tool::Number && !self.has_leader() {
            m.start
        } else {
            scale(self.end)
        };
        for cut in &mut m.cuts {
            cut.transform(scale);
        }
        for p in &mut m.path {
            *p = scale(*p)
        }
        if a.h() != old.h() {
            match m.tool {
                Tool::Text => m.width = ((a.h() - 4) * 96 / self.dpi).clamp(1, 112),
                Tool::Number if !self.has_leader() => {
                    m.badge_radius = Some((a.h() / 2).clamp(14 * self.dpi / 96, 60 * self.dpi / 96))
                }
                _ => (),
            }
        }
        m
    }
}
enum Change {
    Group(Vec<Change>),
    Insert(usize, Mark),
    Remove(usize),
    Replace(usize, Mark),
}
impl Change {
    // Store the inverse, avoiding a snapshot of every pen stroke on each edit.
    fn apply(self, marks: &mut Vec<Mark>) -> Change {
        match self {
            Self::Group(changes) => {
                let mut inverse: Vec<_> = changes.into_iter().map(|c| c.apply(marks)).collect();
                inverse.reverse();
                Self::Group(inverse)
            }
            Self::Insert(i, m) => {
                marks.insert(i, m);
                Self::Remove(i)
            }
            Self::Remove(i) => Self::Insert(i, marks.remove(i)),
            Self::Replace(i, m) => Self::Replace(i, std::mem::replace(&mut marks[i], m)),
        }
    }
}
#[derive(Default)]
pub struct History {
    pub marks: Vec<Mark>,
    undo: Vec<Change>,
    redo: Vec<Change>,
}
impl History {
    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }
    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }
    fn apply(&mut self, change: Change) {
        self.undo.push(change.apply(&mut self.marks));
        self.redo.clear()
    }
    pub fn commit(&mut self, m: Mark) {
        if m.valid() {
            self.apply(Change::Insert(self.marks.len(), m));
        }
    }
    pub fn erase(&mut self, cut: crate::eraser::Cut) {
        let mut changes = Vec::new();
        for (i, m) in self.marks.iter().enumerate().rev() {
            match cut.effect(m) {
                (true, false) => changes.push(Change::Remove(i)),
                (true, true) => {
                    let mut next = m.clone();
                    next.cuts.push(cut.clone());
                    changes.push(Change::Replace(i, next));
                }
                _ => {}
            }
        }
        if !changes.is_empty() {
            self.apply(Change::Group(changes));
        }
    }
    pub fn delete(&mut self, i: usize) {
        self.apply(Change::Remove(i))
    }
    pub fn replace(&mut self, i: usize, m: Mark) {
        self.apply(Change::Replace(i, m))
    }
    pub fn undo(&mut self) {
        if let Some(c) = self.undo.pop() {
            self.redo.push(c.apply(&mut self.marks));
        }
    }
    pub fn redo(&mut self) {
        if let Some(c) = self.redo.pop() {
            self.undo.push(c.apply(&mut self.marks));
        }
    }
}
#[test]
fn history_keeps_layer_order() {
    let mut h = History::default();
    let mut m = Mark::new(Tool::Arrow, pt(0, 5), 0, 2);
    m.extend(pt(20, 30));
    h.commit(m.clone());
    h.commit(Mark::new(Tool::Number, pt(30, 40), 1, 2));
    h.replace(0, m.transformed(Area::between(pt(0, 0), pt(40, 50))));
    h.delete(0);
    h.undo();
    assert_eq!(h.marks[0].end, pt(40, 50));
    h.undo();
    assert_eq!(h.marks[0].start, pt(0, 5));
    h.redo();
    h.redo();
    assert_eq!(h.marks[0].tool, Tool::Number);
}
impl Area {
    pub fn handles(self) -> [Point; 8] {
        let x = (self.l + self.r) / 2;
        let y = (self.t + self.b) / 2;
        [
            pt(self.l, self.t),
            pt(x, self.t),
            pt(self.r, self.t),
            pt(self.r, y),
            pt(self.r, self.b),
            pt(x, self.b),
            pt(self.l, self.b),
            pt(self.l, y),
        ]
    }
    pub fn resize(mut self, i: usize, p: Point) -> Self {
        if matches!(i, 0 | 6 | 7) {
            self.l = p.x.min(self.r - 1)
        }
        if matches!(i, 2..=4) {
            self.r = p.x.max(self.l + 1)
        }
        if i <= 2 {
            self.t = p.y.min(self.b - 1)
        }
        if matches!(i, 4..=6) {
            self.b = p.y.max(self.t + 1)
        }
        self
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn corrections() {
        let a = Area::between(pt(0, 0), pt(40, 40));
        for (i, p) in a.handles().into_iter().enumerate() {
            assert_eq!(a.resize(i, p), a);
        }
        assert_eq!(a.resize(0, pt(55, 90)).w(), 1);
        assert_eq!(a.resize(5, pt(20, 41)).h(), 41);
    }
    #[test]
    fn annotations() {
        let mut h = History::default();
        for (i, tool) in TOOLS.into_iter().filter(|t| *t != Tool::Eraser).enumerate() {
            let mut m = Mark::new(tool, pt(1, 1), COLORS[0], 2);
            m.extend(pt(10, 11));
            m.text = "示例".into();
            h.commit(m);
            assert_eq!(h.marks.len(), i + 1);
        }
        h.undo();
        h.redo();
        assert_eq!(h.marks.len(), TOOLS.len() - 1);
        h.undo();
        h.commit(Mark::new(Tool::Rect, pt(0, 0), 0, 2));
        h.redo();
        assert_eq!(h.marks.len(), TOOLS.len() - 1);
        h.undo();
        h.commit(Mark::new(Tool::Pen, pt(1, 2), COLORS[1], 4));
        h.redo();
        assert_eq!(h.marks.last().unwrap().width, 4);
        assert_eq!(h.marks.last().unwrap().color, COLORS[1]);
    }
}

#[test]
fn step_target_moves_with_number_without_covering_other_marks() {
    let mut m = Mark::new(Tool::Number, pt(160, 120), COLORS[0], 4);
    m.extend(pt(162, 122));
    assert!(!m.has_leader());
    m.extend(pt(40, 20));
    assert!(m.hit(pt(100, 70)));
    assert!(!m.hit(pt(50, 115)));
    assert!(m.hit(m.end));
    let moved = m.transformed(
        m.bounds()
            .moved(pt(10, 20), Area::between(pt(0, 0), pt(400, 400))),
    );
    assert_eq!(moved.start, pt(170, 140));
    assert_eq!(moved.end, pt(50, 40));
    assert_eq!(moved.width, 4);
}

#[test]
fn arrow_style_cycle_and_curve_hit() {
    let mut m = Mark::new(Tool::Number, pt(100, 100), 0, 2);
    assert!(m.badge_bounds().contains(m.start));
    m.extend(pt(500, 100));
    for style in Arrow::STYLES {
        assert_eq!(m.arrow, style);
        if style == Arrow::Curve {
            assert!(m.hit(pt(307, 137)));
            assert!(!m.hit(pt(307, 100)));
        }
        m.arrow = style.next();
    }
    assert_eq!(m.arrow, Arrow::OpenCurve);
    assert_eq!(m.arrow.next(), Arrow::Solid);
}
