//! Offline recognition of a rendered crop. No OS services or model downloads.
use crate::{model::Area, pixels::Image, raster::Canvas};
use image::RgbaImage;
use pure_onnx_ocr::{OcrEngineBuilder, OcrError};

pub struct Selection(RgbaImage);

impl Selection {
    pub fn from_canvas(frame: &mut impl Canvas, crop: Area) -> Option<Self> {
        let pixels = Image::of(frame)?.rgba(crop)?;
        RgbaImage::from_raw(crop.w() as u32, crop.h() as u32, pixels).map(Self)
    }

    pub fn recognize(self) -> Result<String, OcrError> {
        if self.0.width() < 4 || self.0.height() < 4 {
            return Ok(String::new());
        }
        let engine = OcrEngineBuilder::new()
            .det_model_bytes(possu_core::asset!("assets/ocr/det.onnx"))
            .rec_model_bytes(possu_core::asset!("assets/ocr/rec.onnx"))
            .det_config_yaml(possu_core::asset_text!("assets/ocr/det.yml"))
            .rec_config_yaml(possu_core::asset_text!("assets/ocr/rec.yml"))
            .det_limit_side_len(1600)
            .inference_threads(4)
            .build()?;
        // The detector rounds dimensions to multiples of 32. Give a tight line
        // room on both sides without sampling outside the rendered selection.
        let (w, h) = self.0.dimensions();
        let input = if w.min(h) < 64 {
            let mut padded = RgbaImage::from_pixel(w + 32, h + 32, image::Rgba([255; 4]));
            image::imageops::replace(&mut padded, &self.0, 16, 16);
            padded
        } else {
            self.0
        };
        let results = engine.run_from_image(&input.into())?;
        let mut spans = Vec::new();
        for result in results {
            if result.confidence >= 0.5 && !result.text.trim().is_empty() {
                let points = &result.bounding_box.exterior().0;
                let (tl, br) = (points[0], points[2]);
                spans.push((tl.x, (tl.y + br.y) / 2., (br.y - tl.y).abs(), result.text));
            }
        }
        Ok(reading_order(spans))
    }
}

// Group nearby baselines before sorting columns. Contour discovery order can be reversed.
fn reading_order(mut spans: Vec<(f64, f64, f64, String)>) -> String {
    spans.sort_by(|a, b| a.1.total_cmp(&b.1));
    let mut lines = Vec::new();
    let mut rest = spans.as_mut_slice();
    while let Some((_, y, height, _)) = rest.first() {
        let n = rest.iter().take_while(|s| s.1 - y <= height * 0.5).count();
        let (line, next) = rest.split_at_mut(n);
        line.sort_by(|a, b| a.0.total_cmp(&b.0));
        lines.push(
            line.iter()
                .map(|s| s.3.trim())
                .collect::<Vec<_>>()
                .join(" "),
        );
        rest = next;
    }
    lines.join("\r\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{model::pt, raster::caption};

    struct Page(Vec<u32>);
    impl Canvas for Page {
        fn dimensions(&self) -> (i32, i32) {
            (480, 240)
        }
        fn pixels(&mut self) -> &mut [u32] {
            &mut self.0
        }
    }

    #[test]
    fn columns_and_lines() {
        assert_eq!(
            reading_order(vec![
                (10., 50., 16., "二".into()),
                (80., 20., 16., "B".into()),
                (10., 21., 16., "A".into())
            ]),
            "A B\r\n二"
        );
    }

    #[test]
    fn single_line_selection() {
        let bounds = Area::between(pt(0, 0), pt(480, 240));
        for (background, ink) in [(0xffffff, 0), (0, 0xffffff)] {
            let mut page = Page(vec![background; 480 * 240]);
            for (y, line) in [(40, "Visual Studio Code"), (62, "EXCLUDED")] {
                caption(&mut page, bounds, pt(240, y), line, 16, false, ink);
            }
            let text = Selection::from_canvas(&mut page, Area::between(pt(0, 29), pt(480, 51)))
                .unwrap()
                .recognize()
                .unwrap();
            assert_eq!(text.replace(' ', ""), "VisualStudioCode");
        }
    }

    #[test]
    fn offline_selection() {
        let mut page = Page(vec![0xffffff; 480 * 240]);
        let bounds = Area::between(pt(0, 0), pt(480, 240));
        for (y, line) in [(40, "文字识别"), (120, "Hello 123"), (200, "EXCLUDED")] {
            caption(&mut page, bounds, pt(240, y), line, 40, false, 0);
        }
        let text = Selection::from_canvas(&mut page, Area::between(pt(0, 0), pt(480, 160)))
            .unwrap()
            .recognize()
            .unwrap();
        assert_eq!(text.replace(' ', ""), "文字识别\r\nHello123");
        page.0.fill(0xffffff);
        assert_eq!(
            Selection::from_canvas(&mut page, bounds)
                .unwrap()
                .recognize()
                .unwrap(),
            ""
        );
    }
}
