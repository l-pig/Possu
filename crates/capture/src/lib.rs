//! Screenshot geometry, editing and software rasterization on a caller-owned canvas.
#![forbid(unsafe_code)]
pub mod brush;
pub mod codec;
pub mod color;
pub mod eraser;
#[cfg(all(windows, feature = "overlay"))]
pub mod keyboard;
pub mod measure;
#[cfg(all(windows, feature = "overlay"))]
pub mod modal;
pub mod model;
pub mod mosaic;
#[cfg(feature = "ocr")]
pub mod ocr;
#[cfg(all(windows, feature = "overlay"))]
pub mod overlay;
#[cfg(all(windows, feature = "overlay"))]
pub mod pin;
pub mod pixels;
pub mod properties;
pub mod raster;
pub mod scale;
#[cfg(all(windows, feature = "screen"))]
pub mod screen;
pub mod scroll;
pub mod text;
pub mod video;
pub mod window;

/// Stream one RGB row at a time, without allocating another full-resolution frame.
pub fn encode_png(
    canvas: &mut impl raster::Canvas,
    out: impl std::io::Write,
) -> Result<(), png::EncodingError> {
    use std::io::{ErrorKind, Write};
    let (w, h) = canvas.dimensions();
    let pixels = canvas.pixels();
    if w <= 0 || h <= 0 || (w as usize).checked_mul(h as usize) != Some(pixels.len()) {
        return Err(std::io::Error::from(ErrorKind::InvalidInput).into());
    }
    let mut enc = png::Encoder::new(out, w as u32, h as u32);
    enc.set_color(png::ColorType::Rgb);
    let mut writer = enc.write_header()?;
    let mut stream = writer.stream_writer()?;
    let mut row = Vec::with_capacity(w as usize * 3);
    for line in pixels.chunks_exact(w as usize) {
        row.clear();
        for pixel in line {
            row.extend_from_slice(&pixel.to_be_bytes()[1..]);
        }
        stream.write_all(&row)?;
    }
    stream.finish()?;
    writer.finish()
}

#[test]
fn png_preserves_rgb_and_top_down_order() {
    struct Image(Vec<u32>);
    impl raster::Canvas for Image {
        fn dimensions(&self) -> (i32, i32) {
            (2, 2)
        }
        fn pixels(&mut self) -> &mut [u32] {
            &mut self.0
        }
    }
    let mut output = Vec::new();
    let mut image = Image(vec![0xff112233, 0x445566, 0x778899, 0xaabbcc]);
    encode_png(&mut image, &mut output).unwrap();
    let mut decoder = png::Decoder::new(std::io::Cursor::new(output))
        .read_info()
        .unwrap();
    let mut rgb = [0; 12];
    decoder.next_frame(&mut rgb).unwrap();
    assert_eq!(
        rgb,
        [
            0x11, 0x22, 0x33, 0x44, 0x55, 0x66, 0x77, 0x88, 0x99, 0xaa, 0xbb, 0xcc
        ]
    );
    assert!(encode_png(&mut Image(vec![0]), std::io::sink()).is_err());
}
pub mod editor;
