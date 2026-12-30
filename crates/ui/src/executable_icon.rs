//! Read a program's first icon group as data. Never load or execute the image.
//! Only small targeted reads, including for very large self-contained programs.
use image::{DynamicImage, ImageDecoder, codecs::ico::IcoDecoder};
use possu_core::shell::ICON_SIDE as SIDE;
use std::io::{Read, Seek, SeekFrom};

fn word(b: &[u8], i: usize) -> Option<usize> {
    Some(u16::from_le_bytes(*b.get(i..)?.first_chunk()?) as usize)
}
fn dword(b: &[u8], i: usize) -> Option<u32> {
    Some(u32::from_le_bytes(*b.get(i..)?.first_chunk()?))
}
fn read(f: &mut (impl Read + Seek), pos: u64, n: usize) -> Option<Vec<u8>> {
    if n > 512 * 1024 {
        return None;
    }
    f.seek(SeekFrom::Start(pos)).ok()?;
    let mut buf = vec![0; n];
    f.read_exact(&mut buf).ok()?;
    Some(buf)
}

struct Resources<'a, F> {
    file: &'a mut F,
    base: u64,
    rva: u32,
    size: u32,
}
impl<F: Read + Seek> Resources<'_, F> {
    fn bytes(&mut self, offset: u32, n: usize) -> Option<Vec<u8>> {
        if offset.checked_add(n.try_into().ok()?)? > self.size {
            return None;
        }
        read(self.file, self.base + u64::from(offset), n)
    }
    // PE resource directories use offsets relative to the resource root.
    fn entry(
        &mut self,
        offset: u32,
        id: Option<u32>,
        ordinal: usize,
        directory: bool,
    ) -> Option<u32> {
        let header = self.bytes(offset, 16)?;
        let count = word(&header, 12)? + word(&header, 14)?;
        if count > 4096 {
            return None;
        }
        let entries = self.bytes(offset.checked_add(16)?, count * 8)?;
        let item = entries
            .as_chunks::<8>()
            .0
            .iter()
            .filter(|e| id.is_none() || dword(*e, 0) == id)
            .nth(ordinal)?;
        let link = dword(item, 4)?;
        ((link >> 31 != 0) == directory).then_some(link & 0x7fff_ffff)
    }
    fn get(&mut self, kind: u32, id: Option<u32>, ordinal: usize) -> Option<Vec<u8>> {
        let ty = self.entry(0, Some(kind), 0, true)?;
        let name = self.entry(ty, id, ordinal, true)?;
        let lang = self.entry(name, None, 0, false)?;
        let data = self.bytes(lang, 16)?;
        self.bytes(
            dword(&data, 0)?.checked_sub(self.rva)?,
            dword(&data, 4)? as usize,
        )
    }
}
pub fn load(file: impl Read + Seek) -> Option<Vec<u8>> {
    indexed(file, 0)
}
pub fn indexed(mut file: impl Read + Seek, index: i32) -> Option<Vec<u8>> {
    let dos = read(&mut file, 0, 64)?;
    if !dos.starts_with(b"MZ") {
        return None;
    }
    let pos = u64::from(dword(&dos, 60)?);
    let pe = read(&mut file, pos, 24)?;
    if !pe.starts_with(b"PE\0\0") {
        return None;
    }
    let n = word(&pe, 6)?;
    let len = word(&pe, 20)?;
    if n > 96 || len > 4096 {
        return None;
    }
    let opt = read(&mut file, pos + 24, len)?;
    let start = match word(&opt, 0)? {
        0x10b => 96,
        0x20b => 112,
        _ => return None,
    };
    if dword(&opt, start - 4)? < 3 {
        return None;
    }
    let rva = dword(&opt, start + 16)?;
    let size = dword(&opt, start + 20)?;
    let table = read(&mut file, pos + 24 + len as u64, n * 40)?;
    for section in table.as_chunks::<40>().0 {
        let Some(delta) = rva.checked_sub(dword(section, 12)?) else {
            continue;
        };
        let Some(remaining) = dword(section, 16)?.checked_sub(delta) else {
            continue;
        };
        if remaining < size || size == 0 {
            continue;
        }
        let base = u64::from(dword(section, 20)?) + u64::from(delta);
        let mut resources = Resources {
            file: &mut file,
            base,
            rva,
            size,
        };
        let group = resources.get(
            14,
            (index < 0).then_some(index.unsigned_abs()),
            index.max(0) as usize,
        )?;
        if !group.starts_with(&[0, 0, 1, 0]) {
            return None;
        }
        let count = word(&group, 4)?;
        let item = group
            .get(6..6 + 14 * count)?
            .as_chunks::<14>()
            .0
            .iter()
            .filter(|e| e[0] == e[1])
            .min_by_key(|e| {
                let width = if e[0] == 0 { 256 } else { u32::from(e[0]) };
                (width.abs_diff(SIDE), width < SIDE, std::cmp::Reverse(e[6]))
            })?;
        let pixels = resources.get(3, Some(word(item, 12)? as u32), 0)?;
        if pixels.len() != dword(item, 8)? as usize {
            return None;
        }
        // Rebuild a single-entry ICO for image's PNG / masked DIB decoder.
        let mut ico = vec![0, 0, 1, 0, 1, 0];
        ico.extend_from_slice(&item[..12]);
        ico.extend_from_slice(&22u32.to_le_bytes());
        ico.extend(pixels);
        return decode(ico);
    }
    None
}
pub fn standalone(file: impl Read) -> Option<Vec<u8>> {
    let mut ico = Vec::new();
    let limit = 1024 * 1024;
    file.take(limit + 1).read_to_end(&mut ico).ok()?;
    if ico.len() as u64 > limit {
        return None;
    }
    decode(ico)
}
fn decode(ico: Vec<u8>) -> Option<Vec<u8>> {
    let decoder = IcoDecoder::new(std::io::Cursor::new(ico)).ok()?;
    let (w, h) = decoder.dimensions();
    if w == 0 || w != h || w > 256 {
        return None;
    }
    let img = DynamicImage::from_decoder(decoder).ok()?.into_rgba8();
    let img = if w == SIDE {
        img
    } else {
        image::imageops::resize(&img, SIDE, SIDE, image::imageops::FilterType::Lanczos3)
    };
    img.pixels().any(|p| p[3] != 0).then(|| img.into_raw())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn standalone_roundtrip() {
        use image::ImageEncoder;
        let pixels = [0x19, 0x50, 0xda, 0xff].repeat(32 * 32);
        let mut file = Vec::new();
        image::codecs::ico::IcoEncoder::new(&mut file)
            .write_image(&pixels, 32, 32, image::ExtendedColorType::Rgba8)
            .unwrap();
        assert_eq!(standalone(file.as_slice()).unwrap(), pixels);
        assert!(standalone(&file[..20]).is_none());
    }
    #[test]
    fn reject_invalid_files() {
        for n in [0, 2, 63, 64, 512] {
            let mut data = vec![255; n];
            if n >= 2 {
                data[..2].copy_from_slice(b"MZ");
            }
            assert!(load(std::io::Cursor::new(data)).is_none());
        }
    }
    #[test]
    #[ignore = "set POSSU_TEST_EXE to a local Possu build with embedded icons"]
    fn embedded_icon() {
        let file = std::fs::File::open(std::env::var_os("POSSU_TEST_EXE").unwrap()).unwrap();
        let icon = load(file).unwrap();
        assert_eq!(icon.len(), 4096);
        assert!(icon.as_chunks::<4>().0.iter().any(|p| p[3] == 0));
    }
}
