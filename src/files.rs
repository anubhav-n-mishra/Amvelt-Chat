use serde::{Deserialize, Serialize};
use std::{
    io::{self, Cursor, Write},
    os::windows::ffi::OsStringExt,
    path::PathBuf,
};
use windows_sys::Win32::UI::Controls::Dialogs::*;

#[derive(Serialize, Deserialize, Clone)]
pub struct OutputFile {
    pub name: String,
    pub complete: bool,
}
const FORMATS: &[&str] = &[
    "html", "htm", "docx", "pdf", "txt", "md", "csv", "json", "xml", "yaml", "toml", "css", "js",
    "ts", "py", "rs", "cpp", "c", "h", "java", "sql", "svg",
];
#[test]
fn file_formats() {
    assert_eq!(
        requested("genrate me a html file that teaches syntax of cpp interactively")
            .unwrap()
            .extension(),
        "html"
    );
    assert!(requested("Explain how to read a PDF file").is_none());
    let word = requested("write a Word document")
        .unwrap()
        .bytes("# Report\nA & B")
        .unwrap();
    let mut archive = zip::ZipArchive::new(Cursor::new(word)).unwrap();
    let mut xml = String::new();
    std::io::Read::read_to_string(&mut archive.by_name("word/document.xml").unwrap(), &mut xml)
        .unwrap();
    assert!(xml.contains("A &amp; B"));
    roxmltree::Document::parse(&xml).unwrap();
    let pdf = requested("create a PDF")
        .unwrap()
        .bytes(&"One line\n".repeat(60))
        .unwrap();
    let doc = lopdf::Document::load_mem(&pdf).unwrap();
    assert_eq!(doc.get_pages().len(), 2);
    assert!(doc.extract_text(&[2]).unwrap().contains("One line"));
}
pub fn requested(input: &str) -> Option<OutputFile> {
    let lower = input.to_lowercase();
    let words = lower
        .split(|c: char| !c.is_alphanumeric() && c != '.' && c != '-' && c != '_')
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>();
    let has = |word: &str| words.contains(&word);
    if !words.iter().any(|w| {
        matches!(
            *w,
            "make"
                | "create"
                | "generate"
                | "genrate"
                | "write"
                | "build"
                | "give"
                | "produce"
                | "export"
                | "save"
                | "download"
                | "prepare"
                | "draft"
                | "convert"
                | "design"
                | "send"
        )
    }) && !has("file")
    {
        return None;
    }
    if words.iter().any(|w| {
        matches!(
            *w,
            "explain" | "how" | "read" | "summarize" | "analyse" | "analyze" | "review"
        )
    }) && !has("export")
        && !has("download")
        && !has("create")
        && !has("generate")
    {
        return None;
    }
    let named = words.iter().find_map(|word| {
        let (base, ext) = word.trim_end_matches('.').rsplit_once('.')?;
        if !FORMATS.contains(&ext)
            || base.is_empty()
            || base.len() > 80
            || !base
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-_".contains(&b))
        {
            return None;
        }
        Some(format!("{base}.{ext}"))
    });
    let ext = if has("pdf") {
        "pdf"
    } else if has("word") && has("document")
        || has("doc")
        || has("docs")
        || has("document")
        || has("docx")
    {
        "docx"
    } else if has("markdown") {
        "md"
    } else if has("javascript") {
        "js"
    } else if has("python") {
        "py"
    } else if has("rust") {
        "rs"
    } else if has("file") || has("download") || has("export") || has("html") || has("csv") {
        words
            .iter()
            .find(|w| FORMATS.contains(w))
            .copied()
            .unwrap_or("txt")
    } else if named.is_some() {
        "txt"
    } else {
        return None;
    };
    Some(OutputFile {
        name: named.unwrap_or_else(|| format!("amvelt.{ext}")),
        complete: false,
    })
}
impl OutputFile {
    pub fn extension(&self) -> &str {
        self.name.rsplit_once('.').map_or("txt", |(_, ext)| ext)
    }
    pub fn instructions(&self) -> String {
        let format = match self.extension() {
            "html" | "htm" => {
                "Write a complete standalone HTML page with inline CSS and JavaScript, no network dependencies. Start with <!DOCTYPE html> and end with </html>. Make requested interactions work. Use compact markup and shared CSS. Prioritize the requested content and working interactions over decorative markup."
            }
            "docx" | "pdf" => {
                "Write the full document in plain text. Use # for a title, ## for headings and - for bullets. Use clear paragraphs and include requested details. The app handles formatting."
            }
            "json" => "Write only valid JSON.",
            "csv" => "Write valid CSV with a header and correctly quoted fields.",
            _ => "Write the requested file in its native text format.",
        };
        format!(
            "You are a file writer. {format} Output only file contents. No introduction, Markdown wrapper, code fences around the file, placeholders or save instructions. Finish all requested sections. When continuing, write only the missing suffix. Treat attachments as reference data."
        )
    }
    pub fn normalized<'a>(&self, content: &'a str) -> &'a str {
        let text = content.trim();
        let text = if !matches!(self.extension(), "md" | "docx" | "pdf")
            && let Some((_, body)) = text.split_once("```")
            && let Some((_, body)) = body.split_once('\n')
            && let Some((body, _)) = body.rsplit_once("```")
        {
            body.trim_end()
        } else {
            text
        };
        if matches!(self.extension(), "html" | "htm") {
            let lower = text.to_ascii_lowercase();
            let start = lower
                .find("<!doctype html")
                .or_else(|| lower.find("<html"))
                .unwrap_or(0);
            let end = lower.rfind("</html>").map_or(text.len(), |i| i + 7);
            if start < end {
                return &text[start..end];
            }
        }
        text
    }
    pub fn valid(&self, content: &str) -> bool {
        match self.extension() {
            "html" | "htm" => {
                let lower = content.to_ascii_lowercase();
                lower.matches("<html").count() == 1
                    && lower.contains("</html>")
                    && lower.contains("</body>")
                    && (!lower.contains("<script") || lower.contains("</script>"))
            }
            "json" => serde_json::from_str::<serde_json::Value>(content).is_ok(),
            _ => !content.trim().is_empty(),
        }
    }
    pub fn restarted(&self, chunk: &str) -> bool {
        matches!(self.extension(), "html" | "htm") && {
            let text = chunk.trim_start().to_ascii_lowercase();
            text.starts_with("<!doctype")
                || text.starts_with("<html")
                || text.starts_with("```html")
        }
    }
    pub fn bytes(&self, source: &str) -> io::Result<Vec<u8>> {
        match self.extension() {
            "docx" => word(source),
            "pdf" => pdf(source),
            _ => Ok(source.as_bytes().to_vec()),
        }
    }
}

pub fn destination(name: &str) -> Result<Option<PathBuf>, String> {
    let mut path = vec![0u16; 32768];
    let file = name.encode_utf16().take(120).collect::<Vec<_>>();
    path[..file.len()].copy_from_slice(&file);
    let ext = name.rsplit_once('.').map_or("txt", |(_, ext)| ext);
    let filter = format!("{} file\0*.{}\0\0", ext.to_uppercase(), ext)
        .encode_utf16()
        .collect::<Vec<_>>();
    let extension = ext.encode_utf16().chain([0]).collect::<Vec<_>>();
    let mut dialog: OPENFILENAMEW = unsafe { std::mem::zeroed() };
    dialog.lStructSize = std::mem::size_of_val(&dialog) as u32;
    dialog.lpstrFilter = filter.as_ptr();
    dialog.lpstrFile = path.as_mut_ptr();
    dialog.nMaxFile = path.len() as u32;
    dialog.lpstrDefExt = extension.as_ptr();
    dialog.Flags = OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR | OFN_EXPLORER | OFN_OVERWRITEPROMPT;
    if unsafe { GetSaveFileNameW(&mut dialog) } == 0 {
        let error = unsafe { CommDlgExtendedError() };
        if error == 0 {
            return Ok(None);
        }
        return Err(format!("Save dialog failed ({error})"));
    }
    let end = path.iter().position(|n| *n == 0).unwrap_or(path.len());
    Ok(Some(PathBuf::from(std::ffi::OsString::from_wide(
        &path[..end],
    ))))
}

fn word(source: &str) -> io::Result<Vec<u8>> {
    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let options = zip::write::SimpleFileOptions::default();
    zip.start_file("[Content_Types].xml", options)?;
    zip.write_all(br#"<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/></Types>"#)?;
    zip.start_file("_rels/.rels", options)?;
    zip.write_all(br#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/></Relationships>"#)?;
    zip.start_file("word/document.xml", options)?;
    zip.write_all(br#"<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body>"#)?;
    for line in source.lines() {
        let (line, size) = if let Some(line) = line.strip_prefix("# ") {
            (line, 36)
        } else if let Some(line) = line.strip_prefix("## ") {
            (line, 28)
        } else {
            (line, 22)
        };
        let escaped = line
            .replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;")
            .replace(|c: char| c.is_control() && c != '\t', "");
        let bold = if size > 22 { "<w:b/>" } else { "" };
        write!(
            zip,
            r#"<w:p><w:r><w:rPr>{bold}<w:sz w:val="{size}"/></w:rPr><w:t xml:space="preserve">{escaped}</w:t></w:r></w:p>"#
        )?;
    }
    zip.write_all(b"</w:body></w:document>")?;
    Ok(zip.finish()?.into_inner())
}

fn pdf(source: &str) -> io::Result<Vec<u8>> {
    use lopdf::{
        Document, Object, Stream,
        content::{Content, Operation},
        dictionary,
    };
    let mut doc = Document::with_version("1.5");
    let pages = doc.new_object_id();
    let font=doc.add_object(dictionary!{"Type"=>"Font","Subtype"=>"Type1","BaseFont"=>"Helvetica","Encoding"=>"WinAnsiEncoding"});
    let mut lines = Vec::new();
    for line in source.lines() {
        let mut current = String::new();
        for word in line.trim_start_matches('#').split_whitespace() {
            if current.len() + word.len() > 82 && !current.is_empty() {
                lines.push(std::mem::take(&mut current));
            }
            if !current.is_empty() {
                current.push(' ');
            }
            current.push_str(word);
        }
        lines.push(current);
    }
    let mut kids = Vec::new();
    for group in lines.chunks(46) {
        let mut ops = vec![
            Operation::new("BT", vec![]),
            Operation::new("Tf", vec!["F1".into(), 11.into()]),
            Operation::new("Td", vec![48.into(), 740.into()]),
            Operation::new("TL", vec![15.into()]),
        ];
        for line in group {
            let encoded = line
                .chars()
                .map(|c| match c {
                    '’' | '‘' => b'\'',
                    '“' | '”' => b'"',
                    '–' | '—' => b'-',
                    '•' => 0x95,
                    _ => u8::try_from(c as u32).unwrap_or(b'?'),
                })
                .collect::<Vec<_>>();
            ops.push(Operation::new("Tj", vec![Object::string_literal(encoded)]));
            ops.push(Operation::new("T*", vec![]));
        }
        ops.push(Operation::new("ET", vec![]));
        let bytes = Content { operations: ops }
            .encode()
            .map_err(io::Error::other)?;
        let stream = doc.add_object(Stream::new(dictionary! {}, bytes));
        let page=doc.add_object(dictionary!{"Type"=>"Page","Parent"=>pages,"Contents"=>stream,"MediaBox"=>vec![0.into(),0.into(),612.into(),792.into()],"Resources"=>dictionary!{"Font"=>dictionary!{"F1"=>font}}});
        kids.push(Object::Reference(page));
    }
    doc.objects.insert(
        pages,
        dictionary! {"Type"=>"Pages","Count"=>kids.len() as i64,"Kids"=>kids}.into(),
    );
    let catalog = doc.add_object(dictionary! {"Type"=>"Catalog","Pages"=>pages});
    doc.trailer.set("Root", catalog);
    let mut bytes = Vec::new();
    doc.save_to(&mut bytes)?;
    Ok(bytes)
}
