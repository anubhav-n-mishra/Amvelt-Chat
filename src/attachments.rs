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
}
pub fn pick() -> Result<Attachment, String> {
    let mut path = vec![0u16; 32768];
    let filter = "Images (PNG, JPEG)\0*.png;*.jpg;*.jpeg\0\0"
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
            format!("Image picker failed ({error})")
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
        return Err("Choose an image smaller than 16 MiB.".into());
    }
    let mut reader = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|e| e.to_string())?;
    if !matches!(
        reader.format(),
        Some(image::ImageFormat::Png | image::ImageFormat::Jpeg)
    ) {
        return Err("Choose a PNG or JPEG image.".into());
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
        name: path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .chars()
            .take(120)
            .collect(),
        data: base64::engine::general_purpose::STANDARD.encode(output.into_inner()),
    })
}
