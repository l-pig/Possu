//! HSV components range from 0 to 1. Keep hue independent of saturation
//! so dragging through grey or black does not reset the chosen hue.
#[derive(Clone, Copy, Debug)]
pub struct Hsv {
    pub h: f32,
    pub s: f32,
    pub v: f32,
}

impl Hsv {
    pub fn from_rgb(rgb: u32) -> Self {
        let [_, r, g, b] = rgb.to_be_bytes().map(|c| c as f32 / 255.);
        let v = r.max(g).max(b);
        let span = v - r.min(g).min(b);
        let h = if span == 0. {
            0.
        } else if v == r {
            ((g - b) / span).rem_euclid(6.)
        } else if v == g {
            2. + (b - r) / span
        } else {
            4. + (r - g) / span
        };
        Self {
            h: h / 6.,
            s: if v == 0. { 0. } else { span / v },
            v,
        }
    }
    pub fn rgb(self) -> u32 {
        let sector = self.h * 6.;
        let v = self.v;
        let low = v * (1. - self.s);
        let up = low + (v - low) * sector.fract();
        let down = v - (v - low) * sector.fract();
        let rgb = match sector as u8 {
            0 | 6 => [v, up, low],
            1 => [down, v, low],
            2 => [low, v, up],
            3 => [low, down, v],
            4 => [up, low, v],
            _ => [v, low, down],
        };
        let [r, g, b] = rgb.map(|c| (c * 255.).round() as u8);
        u32::from_be_bytes([0, r, g, b])
    }
}

#[test]
fn color_round_trip() {
    for rgb in (0..=0xffffff)
        .step_by(211)
        .chain([0xffffff, 0xff0000, 0x00ff00, 0x0000ff, 0xaaaaaa])
    {
        assert_eq!(Hsv::from_rgb(rgb).rgb(), rgb);
    }
}
