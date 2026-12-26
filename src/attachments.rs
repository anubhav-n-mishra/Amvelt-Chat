use base64::Engine;
use image::ImageReader;
use serde::{Deserialize, Serialize};
use std::{
    io::{Cursor, Read},
    os::windows::ffi::OsStringExt,
    path::{Path, PathBuf},
};
use windows_sys::Win32::UI::Controls::Dialogs::*;

#[derive(Serialize, Deserialize)]
pub struct Attachment {
    pub name: String,
    pub data: String,
    #[serde(default, skip_serializing_if = "Kind::is_image")]
    pub kind: Kind,
}
#[derive(Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    #[default]
    Image,
    Pdf,
    Text,
}
impl Kind {
    pub fn is_image(&self) -> bool {
        *self == Self::Image
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Image => "Image",
            Self::Pdf => "PDF",
            Self::Text => "Text",
        }
    }
}
pub fn pick() -> Result<Attachment, String> {
    let mut path = vec![0u16; 32768];
    let filter = "Supported files\0*.png;*.jpg;*.jpeg;*.pdf;*.txt;*.md;*.csv;*.log\0Images\0*.png;*.jpg;*.jpeg\0Documents\0*.pdf;*.txt;*.md;*.csv;*.log\0\0"
        .encode_utf16()
        .collect::<Vec<_>>();
    let mut dialog: OPENFILENAMEW = unsafe { std::mem::zeroed() };
    dialog.lStructSize = std::mem::size_of_val(&dialog) as u32;
    dialog.lpstrFilter = filter.as_ptr();
    dialog.lpstrFile = path.as_mut_ptr();
    dialog.nMaxFile = path.len() as u32;
    dialog.Flags = OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR | OFN_EXPLORER;
    if unsafe { GetOpenFileNameW(&mut dialog) } == 0 {
        let error = unsafe { CommDlgExtendedError() };
        return Err(if error == 0 {
            String::new()
        } else {
            format!("File picker failed ({error})")
        });
    }
    let end = path.iter().position(|n| *n == 0).unwrap_or(path.len());
    read(&PathBuf::from(std::ffi::OsString::from_wide(&path[..end])))
}
pub fn read(path: &Path) -> Result<Attachment, String> {
    const LIMIT: u64 = 16 * 1024 * 1024;
    let mut bytes = Vec::new();
    std::fs::File::open(path)
        .and_then(|file| file.take(LIMIT + 1).read_to_end(&mut bytes))
        .map_err(|e| e.to_string())?;
    if bytes.len() as u64 > LIMIT {
        return Err("Choose a file no larger than 16 MiB.".into());
    }
    let name = path
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .chars()
        .take(120)
        .collect();
    let extension = path
        .extension()
        .unwrap_or_default()
        .to_string_lossy()
        .to_ascii_lowercase();
    if extension == "pdf" {
        return Ok(Attachment {
            name,
            data: pdf_text(&bytes)?,
            kind: Kind::Pdf,
        });
    }
    if matches!(extension.as_str(), "txt" | "md" | "csv" | "log") {
        let text = std::str::from_utf8(&bytes)
            .map_err(|_| "This text file must use UTF-8 encoding.")?
            .trim_start_matches('\u{feff}');
        if text.trim().is_empty() {
            return Err("This text file is empty.".into());
        }
        if text.len() > 262144 {
            return Err("Text attachments are limited to 256 KiB.".into());
        }
        return Ok(Attachment {
            name,
            data: text.into(),
            kind: Kind::Text,
        });
    }
    let mut reader = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|e| e.to_string())?;
    if !matches!(
        reader.format(),
        Some(image::ImageFormat::Png | image::ImageFormat::Jpeg)
    ) {
        return Err("Choose a PDF, UTF-8 text file, PNG, or JPEG.".into());
    }
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(8192);
    limits.max_image_height = Some(8192);
    limits.max_alloc = Some(96 * 1024 * 1024);
    reader.limits(limits);
    let image = reader
        .decode()
        .map_err(|e| format!("Could not read image: {e}"))?
        .thumbnail(1600, 1600);
    let mut output = Cursor::new(Vec::new());
    image
        .write_to(&mut output, image::ImageFormat::Png)
        .map_err(|e| e.to_string())?;
    Ok(Attachment {
        name,
        data: base64::engine::general_purpose::STANDARD.encode(output.into_inner()),
        kind: Kind::Image,
    })
}

fn pdf_text(bytes: &[u8]) -> Result<String, String> {
    let document =
        lopdf::Document::load_mem(bytes).map_err(|e| format!("Could not open PDF: {e}"))?;
    if document.is_encrypted() {
        return Err("Unlock this PDF before attaching it.".into());
    }
    let pages = document.get_pages();
    if pages.len() > 100 {
        return Err("Attach a PDF with up to 100 pages.".into());
    }
    let mut text = String::new();
    for page in pages.keys() {
        let extracted = document.extract_text(&[*page]).unwrap_or_default();
        if !extracted.trim().is_empty() {
            text.push_str(&format!("\n[Page {page}]\n"));
            text.push_str(extracted.trim());
            if text.len() > 262144 {
                return Err("PDF text exceeds 256 KiB. Attach a smaller page range.".into());
            }
        }
    }
    if text.is_empty() {
        return Err("This PDF has no extractable text. Scanned PDFs need OCR first.".into());
    }
    Ok(text)
}

pub fn excerpts(file: &Attachment, query: &str) -> Vec<String> {
    let query = query.to_lowercase();
    let terms = query
        .split(|c: char| !c.is_alphanumeric())
        .filter(|word| word.len() > 3)
        .collect::<std::collections::BTreeSet<_>>();
    let mut candidates = Vec::new();
    for section in file.data.split("\n[Page ").filter(|s| !s.trim().is_empty()) {
        let (label, text) = if file.kind == Kind::Pdf {
            section.split_once("]\n").unwrap_or(("", section))
        } else {
            ("", section)
        };
        let chars = text.chars().collect::<Vec<_>>();
        for start in (0..chars.len()).step_by(420) {
            let excerpt = chars[start..(start + 520).min(chars.len())]
                .iter()
                .collect::<String>();
            let lower = excerpt.to_lowercase();
            let score = terms.iter().filter(|word| lower.contains(**word)).count();
            let excerpt = if label.is_empty() {
                excerpt
            } else {
                format!("[Page {label}] {excerpt}")
            };
            candidates.push((score, excerpt));
        }
    }
    candidates.sort_by_key(|a| std::cmp::Reverse(a.0));
    candidates
        .into_iter()
        .take(2)
        .map(|(_, text)| text)
        .collect()
}

#[cfg(test)]
#[test]
fn extracts_pdf_text_with_page_reference() {
    use lopdf::{Document, Object, Stream, dictionary};
    let mut doc = Document::with_version("1.4");
    let pages = doc.new_object_id();
    let font=doc.add_object(dictionary!{"Type"=>"Font","Subtype"=>"Type1","BaseFont"=>"Helvetica","Encoding"=>"WinAnsiEncoding"});
    let stream = doc.add_object(Stream::new(
        dictionary! {},
        b"BT /F1 12 Tf 50 50 Td (Mars has two moons.) Tj ET".to_vec(),
    ));
    let page=doc.add_object(dictionary!{"Type"=>"Page","Parent"=>pages,"Contents"=>stream,"MediaBox"=>vec![0.into(),0.into(),300.into(),300.into()],
        "Resources"=>dictionary!{"Font"=>dictionary!{"F1"=>font}}});
    doc.objects.insert(
        pages,
        dictionary! {"Type"=>"Pages","Kids"=>vec![Object::Reference(page)],"Count"=>1}.into(),
    );
    let root = doc.add_object(dictionary! {"Type"=>"Catalog","Pages"=>pages});
    doc.trailer.set("Root", root);
    let mut bytes = vec![];
    doc.save_to(&mut bytes).unwrap();
    let text = pdf_text(&bytes).unwrap();
    assert!(
        text.contains("[Page 1]") && text.contains("Mars has two moons."),
        "{text}"
    );
}
