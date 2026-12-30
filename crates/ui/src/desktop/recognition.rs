//! File and network access stays outside the pure smart input recognizers.
use super::*;
use possu_platform::clipboard::{Content, Image};
use possu_plugins::smart::{
    self, Suggestion,
    fx::{BUNDLED, Rates},
};
use std::{
    io::Read,
    path::Path,
    time::{Duration, Instant},
};

const MAX_XML: u64 = 64 * 1024;
const FEED: &str = "https://www.ecb.europa.eu/stats/eurofxref/eurofxref-daily.xml";
fn fetch_rates() -> Option<Rates> {
    #[expect(
        deprecated,
        reason = "The ring provider supports the MinGW build. Only the fixed public ECB feed is requested."
    )]
    let tls = ureq::tls::TlsConfig::builder()
        .unversioned_rustls_crypto_provider(std::sync::Arc::new(
            rustls::crypto::ring::default_provider(),
        ))
        .build();
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .tls_config(tls)
        .https_only(true)
        .max_redirects(0)
        .timeout_global(Some(Duration::from_secs(8)))
        .build()
        .into();
    let xml = agent
        .get(FEED)
        .call()
        .ok()?
        .body_mut()
        .with_config()
        .limit(MAX_XML)
        .read_to_string()
        .ok()?;
    let rates = Rates::parse(&xml)?;
    if rates.date < BUNDLED.date {
        return None;
    }
    Some(rates)
}

#[derive(Default)]
pub(super) struct State {
    rates: Option<Rates>,
    attempted: Option<Instant>,
    paste_busy: bool,
    file_busy: bool,
    pending: Option<(PathBuf, u64)>,
}
impl Launcher {
    // CPUI still handles plain text. Only publish image results when neither
    // a text paste nor another edit has changed the query in the meantime.
    pub(super) fn paste_qr(&mut self) {
        if crate::visual()
            || self.recognition.paste_busy
            || self.tab != 0
            || !self.query.text.is_empty()
        {
            return;
        }
        self.recognition.paste_busy = true;
        let epoch = self.hide_epoch;
        let seq = self.seq;
        let handle = self.handle.clone();
        thread::spawn(move || {
            let code = possu_platform::clipboard::System::open()
                .ok()
                .and_then(|mut cb| cb.media())
                .as_ref()
                .and_then(read_qr);
            handle.update(move |s, _| {
                s.recognition.paste_busy = false;
                if let Some(text) = code
                    && s.seq == seq
                    && s.hide_epoch == epoch
                    && !s.clips.active
                    && s.transform.is_none()
                    && s.settings.is_none()
                    && s.browser.is_none()
                    && s.query.text.is_empty()
                {
                    s.query = TextEdit::new("二维码");
                    s.search();
                    s.smart = vec![Suggestion::qr(text)];
                    s.close_preview();
                }
            });
        });
    }

    pub(super) fn recognize(&mut self) {
        self.recognition.pending = None;
        self.smart.clear();
        if self.tab != 0 || self.page != 0 || !self.commands().is_empty() {
            return;
        }
        self.smart = smart::recognize_with_rates(
            &self.query.text,
            self.recognition.rates.as_ref().unwrap_or(&BUNDLED),
        );
        if crate::visual() {
            return;
        }
        let Some(item) = self.smart.first() else {
            return;
        };
        if item.tool == "fx"
            && self
                .recognition
                .attempted
                .is_none_or(|last| last.elapsed() >= Duration::from_secs(6 * 3600))
        {
            self.recognition.attempted = Some(Instant::now());
            let handle = self.handle.clone();
            thread::spawn(move || {
                let rates = fetch_rates();
                handle.update(move |s, _| {
                    let Some(rates) = rates else {
                        s.recognition.attempted =
                            Instant::now().checked_sub(Duration::from_secs(6 * 3600 - 300));
                        return;
                    };
                    if s.recognition
                        .rates
                        .as_ref()
                        .is_some_and(|old| old.date >= rates.date)
                    {
                        return;
                    }
                    if let Some(old) = s.smart.first_mut().filter(|r| r.tool == "fx")
                        && let Some(mut new) = smart::recognize_with_rates(&s.query.text, &rates)
                            .pop()
                            .filter(|r| r.tool == "fx")
                    {
                        if old.value.split_whitespace().last()
                            != new.value.split_whitespace().last()
                        {
                            new.toggle();
                        }
                        *old = new;
                    }
                    s.recognition.rates = Some(rates);
                });
            });
        } else if item.tool == "path" {
            let path = PathBuf::from(&item.value);
            if is_image(&path) {
                self.recognition.pending = Some((path, self.seq));
                self.start_qr_file();
            }
        }
    }
    // One reader at a time. A newer query replaces the queued path.
    fn start_qr_file(&mut self) {
        if self.recognition.file_busy {
            return;
        }
        let Some((path, seq)) = self.recognition.pending.take() else {
            return;
        };
        self.recognition.file_busy = true;
        let handle = self.handle.clone();
        thread::spawn(move || {
            let result = read_qr_file(&path);
            handle.update(move |s, _| {
                s.recognition.file_busy = false;
                if s.seq == seq
                    && !s.clips.active
                    && s.transform.is_none()
                    && let Some(text) = result
                    && s.smart.first().is_some_and(|v| v.tool == "path")
                {
                    if s.selected > 0 {
                        s.selected += 1;
                    }
                    s.smart.insert(0, Suggestion::qr(text));
                }
                s.start_qr_file();
            });
        });
    }
}

fn is_image(path: &Path) -> bool {
    path.is_absolute()
        && !path.as_os_str().as_encoded_bytes().starts_with(br"\\")
        && !path.as_os_str().as_encoded_bytes().starts_with(b"//")
        && path
            .extension()
            .and_then(|v| v.to_str())
            .is_some_and(|ext| {
                ["png", "jpg", "jpeg"]
                    .iter()
                    .any(|kind| kind.eq_ignore_ascii_case(ext))
            })
}
fn read_qr_file(path: &Path) -> Option<String> {
    const MAX_FILE: u64 = 16 * 1024 * 1024;
    if !is_image(path) {
        return None;
    }
    let meta = path.symlink_metadata().ok()?;
    if !meta.is_file() || meta.len() > MAX_FILE {
        return None;
    }
    let mut bytes = vec![];
    std::fs::File::open(path)
        .ok()?
        .take(MAX_FILE + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    if bytes.len() as u64 > MAX_FILE {
        return None;
    }
    let mut reader = image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .ok()?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(8192);
    limits.max_image_height = Some(8192);
    limits.max_alloc = Some(64 * 1024 * 1024);
    reader.limits(limits);
    let img = reader.decode().ok()?.into_luma8();
    scan(img.width(), img.height(), |x, y| img.get_pixel(x, y).0[0])
}
pub(super) fn read_qr(content: &Content) -> Option<String> {
    match content {
        Content::Files(paths) if paths.len() == 1 => read_qr_file(&paths[0]),
        Content::Image(Image {
            width,
            height,
            rgba,
        }) => scan(*width, *height, |x, y| {
            let i = ((y * width + x) * 4) as usize;
            let px = &rgba[i..i + 4];
            let luma =
                (77 * u32::from(px[0]) + 150 * u32::from(px[1]) + 29 * u32::from(px[2])) >> 8;
            (255 - (255 - luma) * u32::from(px[3]) / 255) as u8
        }),
        _ => None,
    }
}
fn scan(w: u32, h: u32, luma: impl Fn(u32, u32) -> u8) -> Option<String> {
    let step = w.max(h).div_ceil(1600).max(1);
    if w.min(h) / step < 21 {
        return None;
    }
    let mut img = rqrr::PreparedImage::prepare_from_greyscale(
        (w / step) as usize,
        (h / step) as usize,
        |x, y| luma(x as u32 * step, y as u32 * step),
    );
    img.detect_grids().into_iter().take(8).find_map(|grid| {
        let (_, text) = grid.decode().ok()?;
        (!text.trim().is_empty() && !text.contains('\0')).then_some(text)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn qr_stays_text() {
        let payload = "https://example.org/qr";
        let code = qrcode::QrCode::new(payload).unwrap();
        let size = ((code.width() + 8) * 6) as u32;
        let image = image::RgbaImage::from_fn(size, size, |x, y| {
            let (x, y) = ((x / 6) as usize, (y / 6) as usize);
            let inside = 4..code.width() + 4;
            let v = if inside.contains(&x)
                && inside.contains(&y)
                && code[(x - 4, y - 4)] == qrcode::Color::Dark
            {
                0
            } else {
                255
            };
            image::Rgba([v, v, v, 255])
        });
        let item = Content::image(size, size, image.clone().into_raw()).unwrap();
        let result = Suggestion::qr(read_qr(&item).unwrap());
        assert_eq!(result.tool, "qr");
        assert_eq!(result.value, payload);
        let file = tempfile::Builder::new().suffix(".png").tempfile().unwrap();
        image.save(file.path()).unwrap();
        assert_eq!(read_qr_file(file.path()).as_deref(), Some(payload));
    }
    #[test]
    #[ignore = "external ECB reference data, no user input"]
    fn public_feed() {
        assert!(fetch_rates().is_some());
    }
}
