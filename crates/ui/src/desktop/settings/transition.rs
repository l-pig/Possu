//! Transparent CPUI layer for the short CSS blur portion of a section switch.
use super::*;

pub(super) struct Raster {
    context: cpui::Context,
    surface: cpui::Offscreen,
    scale: f32,
}
struct Layer(El);
impl cpui::App for Layer {
    fn ui(&mut self, ui: &mut cpui::Ui<'_>) {
        self.0
            .still()
            .draw_inner(ui, None, &mut Tx::default(), false);
    }
}
pub(super) fn filtered(
    cache: &mut Option<Raster>,
    page: El,
    scale: f32,
    sigma: f32,
    dark: bool,
) -> El {
    let sigma = sigma * scale;
    // Below this radius even the nearest neighbour carries less than 1/255.
    if sigma < 0.29 {
        return page;
    }
    if cache.as_ref().is_none_or(|r| r.scale != scale) {
        let Ok(surface) = cpui::Offscreen::with_fonts(PANE_WIDTH, 636., scale, &host::fonts())
        else {
            return page;
        };
        *cache = Some(Raster {
            surface: surface.transparent(true),
            scale,
            context: cpui::Context::new(native_theme(dark)),
        });
    }
    let raster = cache.as_mut().unwrap();
    raster.context.frame(&mut raster.surface, &mut Layer(page));
    let frame = raster.surface.snapshot();
    let rgba = blur(&frame.pixels, frame.width as usize, sigma);
    let bitmap = cpui::Bitmap::from_rgba(frame.width, frame.height, rgba).unwrap();
    el().size(PANE_WIDTH, 636.).pixels(&bitmap)
}

// Separable Gaussian over premultiplied ARGB. Pack four channels in independent
// 16-bit lanes, with weights summing to 256 so the accumulators cannot overflow.
fn blur(src: &[u32], width: usize, sigma: f32) -> Vec<u8> {
    let radius = (sigma * 3.).ceil() as usize;
    let weights: Vec<_> = (0..=radius)
        .map(|i| (-0.5 * (i as f32 / sigma).powi(2)).exp())
        .collect();
    let norm = 256. / (2. * weights.iter().sum::<f32>() - 1.);
    let mut k: Vec<_> = weights.iter().map(|v| (v * norm).round() as u64).collect();
    k[0] = 256 - 2 * k[1..].iter().sum::<u64>();
    const MASK: u64 = 0x00ff00ff00ff00ff;
    let pass = |src: &[u32], dst: &mut [u32], step: usize| {
        let lanes = |p: u32| ((p as u64) | ((p as u64) << 24)) & MASK;
        let len = if step == 1 { width } else { src.len() / width };
        for (i, out) in dst.iter_mut().enumerate() {
            let pos = (i / step) % len;
            if pos >= radius
                && pos + radius < len
                && (1..=radius).all(|j| src[i - j * step] == src[i] && src[i + j * step] == src[i])
            {
                *out = src[i];
                continue;
            }
            let mut sum = lanes(src[i]) * k[0];
            for (j, &weight) in k.iter().enumerate().skip(1) {
                if pos >= j {
                    sum += lanes(src[i - j * step]) * weight;
                }
                if pos + j < len {
                    sum += lanes(src[i + j * step]) * weight;
                }
            }
            let p = ((sum + 0x0080008000800080) >> 8) & MASK;
            *out = (p | (p >> 24)) as u32;
        }
    };
    let mut tmp = vec![0; src.len()];
    let mut dst = vec![0; src.len()];
    pass(src, &mut tmp, 1);
    pass(&tmp, &mut dst, width);
    let mut rgba = Vec::with_capacity(src.len() * 4);
    for p in dst {
        let [a, r, g, b] = p.to_be_bytes();
        if a == 255 || a == 0 {
            rgba.extend([r, g, b, a]);
            continue;
        }
        let unpack = |c: u8| ((c as u32 * 255) / a.max(1) as u32).min(255) as u8;
        rgba.extend([unpack(r), unpack(g), unpack(b), a]);
    }
    rgba
}
