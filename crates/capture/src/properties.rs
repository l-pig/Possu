use crate::{color::Hsv, model::Area};
pub fn area(x: i32, y: i32, w: i32, h: i32) -> Area {
    Area {
        l: x,
        t: y,
        r: x + w,
        b: y + h,
    }
}
#[derive(Clone, Copy, PartialEq)]
pub enum Field {
    Size,
    Hex,
    Plane,
    Hue,
}

pub struct Edit {
    pub field: Field,
    pub before: u32,
    pub text: String,
    pub replace: bool,
    pub hsv: Hsv,
    pub panel: Area,
}
// Stitch e3a54b2d: geometry is shared by drawing and pointer handling.
impl Edit {
    pub const WIDTH: i32 = 224;
    pub const HEIGHT: i32 = 339;
    pub fn scale(&self, n: i32) -> i32 {
        (n * self.panel.w() + Self::WIDTH / 2) / Self::WIDTH
    }
    pub fn plane(&self) -> Area {
        self.cell(13, 39, 198, 112)
    }
    pub fn hue(&self) -> Area {
        self.cell(13, 161, 198, 10)
    }
    pub fn original(&self) -> Area {
        self.cell(13, 181, 90, 38)
    }
    pub fn hex_box(&self) -> Area {
        self.cell(13, 229, 198, 24)
    }
    pub fn confirm(&self) -> Area {
        self.cell(169, 302, 42, 24)
    }
    pub fn cancel(&self) -> Area {
        self.cell(120, 302, 48, 24)
    }

    pub fn cell(&self, x: i32, y: i32, w: i32, h: i32) -> Area {
        let d = |n| self.scale(n);
        area(self.panel.l + d(x), self.panel.t + d(y), d(w), d(h))
    }
    pub fn value(&self) -> Option<u32> {
        if self.field == Field::Size {
            self.text.parse::<u32>().ok().map(|v| v.clamp(1, 24))
        } else {
            parse_hex(&self.text)
        }
    }
    pub fn sync(&mut self) {
        self.text = format!("{:06X}", self.hsv.rgb());
        self.replace = true;
    }
}
pub fn parse_hex(text: &str) -> Option<u32> {
    let text = text.trim();
    let hex = text.strip_prefix('#').unwrap_or(text);
    (hex.len() == 6 && hex.bytes().all(|b| b.is_ascii_hexdigit()))
        .then(|| u32::from_str_radix(hex, 16).ok())
        .flatten()
}
