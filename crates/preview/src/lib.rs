#![cfg(windows)]
#![forbid(unsafe_code)]
//! Bounded text excerpts for the launcher preview pane.
mod size;
pub use size::{FolderSummary, measure, measure_with_summary};
use std::fs;

fn document_text(path: &std::path::Path) -> Option<String> {
    use quick_xml::{Reader, events::Event};
    use std::io::Read;
    let mut archive = zip::ZipArchive::new(fs::File::open(path).ok()?).ok()?;
    let entry = archive.by_name("word/document.xml").ok()?;
    let mut reader = Reader::from_reader(std::io::BufReader::new(entry.take(512 * 1024)));
    let mut output = String::new();
    let mut buf = Vec::new();
    let mut inside = false;
    while output.len() < 620 {
        match reader.read_event_into(&mut buf).ok()? {
            Event::Start(e) if e.name().as_ref() == b"w:t" => inside = true,
            Event::Text(e) if inside => output.push_str(&e.decode().ok()?),
            Event::End(e) if e.name().as_ref() == b"w:t" => inside = false,
            Event::End(e) if e.name().as_ref() == b"w:p" => output.push(' '),
            Event::Eof => break,
            _ => {}
        }
        buf.clear();
    }
    (!output.is_empty()).then(|| output.chars().take(108).collect())
}

pub fn preview(path: &std::path::Path) -> String {
    use std::io::Read;
    let Ok(meta) = fs::symlink_metadata(path) else {
        return "无法读取文件信息".into();
    };
    let size = format!("{} 字节", meta.len());
    let extension = path
        .extension()
        .and_then(|v| v.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    if !meta.is_file() || !possu_files::attributes(&meta).can_read() {
        return format!("{size} · 暂无文本预览");
    }
    if extension == "docx" {
        return document_text(path).unwrap_or_else(|| "无法提取文档正文".into());
    }
    if !matches!(
        extension.as_str(),
        "txt" | "md" | "json" | "toml" | "rs" | "log" | "csv"
    ) {
        return format!("{size} · 暂无文本预览");
    }
    let mut buf = Vec::new();
    if fs::File::open(path)
        .and_then(|f| f.take(2048).read_to_end(&mut buf))
        .is_err()
    {
        return format!("{size} · 暂无文本预览");
    }
    let excerpt: String = String::from_utf8_lossy(&buf)
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(108)
        .collect();
    format!("{size}  {excerpt}")
}

#[test]
fn text_excerpt_preserves_size_and_collapses_whitespace() {
    let path = std::env::temp_dir().join(format!("possu-preview-{}.txt", std::process::id()));
    fs::write(&path, "本地  预览").unwrap();
    let result = preview(&path);
    fs::remove_file(path).unwrap();
    assert_eq!(result, "14 字节  本地 预览");
}

#[test]
fn docx_preview_reads_only_document_text() {
    use std::io::Write;
    let path = std::env::temp_dir().join(format!("possu-preview-{}.docx", std::process::id()));
    let mut doc = zip::ZipWriter::new(fs::File::create_new(&path).unwrap());
    doc.start_file(
        "word/document.xml",
        zip::write::SimpleFileOptions::default(),
    )
    .unwrap();
    doc.write_all("<w:p><w:t>跨平台</w:t><w:t>预览</w:t></w:p>".as_bytes())
        .unwrap();
    drop(doc.finish().unwrap());
    let text = preview(&path);
    fs::remove_file(path).unwrap();
    assert_eq!(text.trim(), "跨平台预览");
}
