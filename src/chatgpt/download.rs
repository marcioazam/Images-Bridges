//! Image download (in-page `fetch` → base64), format check and atomic save under `out/`.

use super::selectors::{self, Element, Strategy};
use crate::browser::{ensure_private_dir, BrowserSession};
use crate::telemetry::error::{ErrorKind, FlowError};
use base64::{engine::general_purpose::STANDARD, Engine};
use serde_json::Value;
use std::{
    fs::{self, DirBuilder, OpenOptions},
    io::{ErrorKind as IoErrorKind, Write},
    os::unix::fs::{DirBuilderExt, OpenOptionsExt},
    path::{Path, PathBuf},
};

/// A user-chosen `output_dir` gets world-readable copies (the user asked for them there);
/// `out/` keeps 0600.
const OUTPUT_FILE_MODE: u32 = 0o644;
const MAX_COLLISION_SUFFIX: u32 = 10_000;

#[derive(Debug, Clone)]
pub struct SavedImage {
    pub path: PathBuf,
    pub mime: &'static str,
    pub bytes_len: usize,
    pub data: Vec<u8>,
    /// Pixel size read from the file header (SOTA-AC11); `None` when the header is unreadable.
    #[allow(dead_code)] // structuredContent of task 11
    pub dimensions: Option<(u32, u32)>,
    /// The copy under the caller's `output_dir` (SOTA-AC13), when one was asked for.
    pub output_path: Option<PathBuf>,
}

fn be16(bytes: &[u8], at: usize) -> Option<u32> {
    Some(u32::from(u16::from_be_bytes([
        *bytes.get(at)?,
        *bytes.get(at + 1)?,
    ])))
}

fn le24(bytes: &[u8], at: usize) -> Option<u32> {
    let part = bytes.get(at..at + 3)?;
    Some(u32::from(part[0]) | u32::from(part[1]) << 8 | u32::from(part[2]) << 16)
}

fn png_size(bytes: &[u8]) -> Option<(u32, u32)> {
    // signature(8) + length(4) + "IHDR" + width(4) + height(4)
    if bytes.get(12..16)? != b"IHDR" {
        return None;
    }
    let word = |at: usize| Some(u32::from_be_bytes(bytes.get(at..at + 4)?.try_into().ok()?));
    Some((word(16)?, word(20)?))
}

/// Walks the marker segments up to the first SOF0/SOF1/SOF2 (baseline, extended, progressive).
fn jpeg_size(bytes: &[u8]) -> Option<(u32, u32)> {
    let mut at = 2;
    loop {
        while *bytes.get(at)? != 0xFF {
            at += 1;
        }
        while *bytes.get(at)? == 0xFF {
            at += 1;
        }
        let marker = *bytes.get(at)?;
        at += 1;
        match marker {
            0xC0..=0xC2 => return Some((be16(bytes, at + 5)?, be16(bytes, at + 3)?)),
            0x01 | 0xD0..=0xD9 => {}
            _ => at += usize::try_from(be16(bytes, at)?).ok()?,
        }
    }
}

fn webp_size(bytes: &[u8]) -> Option<(u32, u32)> {
    let data = bytes.get(20..)?;
    match bytes.get(12..16)? {
        b"VP8 " => {
            if data.get(3..6)? != [0x9D, 0x01, 0x2A] {
                return None;
            }
            let le16 = |at: usize| {
                Some(u32::from(u16::from_le_bytes([*data.get(at)?, *data.get(at + 1)?])) & 0x3FFF)
            };
            Some((le16(6)?, le16(8)?))
        }
        b"VP8L" => {
            if *data.first()? != 0x2F {
                return None;
            }
            let bits = u32::from_le_bytes(data.get(1..5)?.try_into().ok()?);
            Some(((bits & 0x3FFF) + 1, ((bits >> 14) & 0x3FFF) + 1))
        }
        b"VP8X" => Some((le24(data, 4)? + 1, le24(data, 7)? + 1)),
        _ => None,
    }
}

/// `(width, height)` from the header of a PNG (IHDR), JPEG (SOF0–2) or WebP (VP8, VP8L, VP8X).
pub(super) fn dimensions(bytes: &[u8]) -> Option<(u32, u32)> {
    match sniff(bytes)?.0 {
        "image/png" => png_size(bytes),
        "image/jpeg" => jpeg_size(bytes),
        _ => webp_size(bytes),
    }
}

/// `(mime, extension)` from the magic number; only PNG, WebP and JPEG are accepted.
pub(super) fn sniff(bytes: &[u8]) -> Option<(&'static str, &'static str)> {
    if bytes.starts_with(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]) {
        Some(("image/png", "png"))
    } else if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Some(("image/jpeg", "jpg"))
    } else if bytes.len() >= 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        Some(("image/webp", "webp"))
    } else {
        None
    }
}

/// `<UTC-ms>-<pid>-<n>.<ext>`, `n` starting at 1.
pub(super) fn file_name(utc_ms: i64, pid: u32, n: usize, ext: &str) -> String {
    format!("{utc_ms}-{pid}-{n}.{ext}")
}

fn write_atomic(dir: &Path, name: &str, bytes: &[u8]) -> Result<PathBuf, String> {
    let target = dir.join(name);
    let temporary = dir.join(format!(".{name}.tmp"));
    let write = || -> std::io::Result<()> {
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&temporary)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        fs::rename(&temporary, &target)
    };
    write().map_err(|error| {
        let _ = fs::remove_file(&temporary);
        format!("não consegui gravar {}: {error}", target.display())
    })?;
    Ok(target)
}

/// Validates every image first (any non-PNG/WebP/JPEG fails the whole call with nothing
/// written), then saves them in order; a failed write removes the files already saved.
pub(super) fn save_all(
    out_dir: &Path,
    utc_ms: i64,
    pid: u32,
    raw: Vec<Vec<u8>>,
) -> Result<Vec<SavedImage>, String> {
    let mut kinds = Vec::with_capacity(raw.len());
    for (index, bytes) in raw.iter().enumerate() {
        kinds.push(sniff(bytes).ok_or_else(|| {
            format!(
                "a imagem {} baixada não é PNG, WebP nem JPEG ({} bytes); nada foi gravado",
                index + 1,
                bytes.len()
            )
        })?);
    }
    ensure_private_dir(out_dir)?;
    let mut saved: Vec<SavedImage> = Vec::with_capacity(raw.len());
    for (index, (bytes, (mime, ext))) in raw.into_iter().zip(kinds).enumerate() {
        let name = file_name(utc_ms, pid, index + 1, ext);
        match write_atomic(out_dir, &name, &bytes) {
            Ok(path) => saved.push(SavedImage {
                path,
                mime,
                bytes_len: bytes.len(),
                dimensions: dimensions(&bytes),
                data: bytes,
                output_path: None,
            }),
            Err(error) => {
                for image in &saved {
                    let _ = fs::remove_file(&image.path);
                }
                return Err(error);
            }
        }
    }
    Ok(saved)
}

/// Creates `dir` (0700, parents included) only when missing; an existing directory keeps its mode.
fn ensure_output_dir(dir: &Path) -> Result<(), String> {
    if dir.is_dir() {
        return Ok(());
    }
    DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(dir)
        .map_err(|error| format!("não consegui criar {}: {error}", dir.display()))
}

/// Writes `<stem>.<ext>` with `create_new` (never overwrites); on a collision tries
/// `<stem>-1.<ext>`, `<stem>-2.<ext>`, …
pub(super) fn write_unique(
    dir: &Path,
    stem: &str,
    ext: &str,
    bytes: &[u8],
) -> Result<PathBuf, String> {
    for attempt in 0..=MAX_COLLISION_SUFFIX {
        let name = match attempt {
            0 => format!("{stem}.{ext}"),
            n => format!("{stem}-{n}.{ext}"),
        };
        let target = dir.join(name);
        match OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(OUTPUT_FILE_MODE)
            .open(&target)
        {
            Ok(mut file) => {
                let written = file.write_all(bytes).and_then(|()| file.sync_all());
                return match written {
                    Ok(()) => Ok(target),
                    Err(error) => {
                        let _ = fs::remove_file(&target);
                        Err(format!("não consegui gravar {}: {error}", target.display()))
                    }
                };
            }
            Err(error) if error.kind() == IoErrorKind::AlreadyExists => {}
            Err(error) => return Err(format!("não consegui gravar {}: {error}", target.display())),
        }
    }
    Err(format!("{stem}: nomes demais em uso em {}", dir.display()))
}

/// Stem of the copy of image `n` (1-based) of `total`: the caller's `filename` (`<name>-<n>`
/// when there are several images), else the stem of the name already used under `out/`.
pub(super) fn output_stem(filename: Option<&str>, saved: &Path, n: usize, total: usize) -> String {
    match filename {
        Some(name) if total > 1 => format!("{name}-{n}"),
        Some(name) => name.to_owned(),
        None => saved
            .file_stem()
            .map_or_else(String::new, |stem| stem.to_string_lossy().into_owned()),
    }
}

/// Copies every saved image into `dir` (created when missing); a failure removes the copies
/// already made. `out/` keeps its own files either way.
pub(super) fn copy_to_output(
    dir: &Path,
    filename: Option<&str>,
    saved: &mut [SavedImage],
) -> Result<(), String> {
    ensure_output_dir(dir)?;
    let total = saved.len();
    let mut made: Vec<PathBuf> = Vec::new();
    for (index, image) in saved.iter_mut().enumerate() {
        let stem = output_stem(filename, &image.path, index + 1, total);
        let ext = image
            .path
            .extension()
            .map_or_else(String::new, |ext| ext.to_string_lossy().into_owned());
        match write_unique(dir, &stem, &ext, &image.data) {
            Ok(path) => {
                made.push(path.clone());
                image.output_path = Some(path);
            }
            Err(error) => {
                for path in made {
                    let _ = fs::remove_file(path);
                }
                for image in saved.iter_mut() {
                    image.output_path = None;
                }
                return Err(error);
            }
        }
    }
    Ok(())
}

impl BrowserSession {
    /// Downloads the generated images through the page (step `download`; `exclude` = the
    /// `src` an existing conversation already had), saves them in `out/` and, when asked,
    /// copies them to `output` = (`output_dir`, `filename`) (step `save`).
    pub(super) async fn download_images(
        &self,
        exclude: &[String],
        output: (Option<&Path>, Option<&str>),
    ) -> Result<Vec<SavedImage>, FlowError> {
        let steps = self.steps.clone();
        let raw = steps.run("download", self.fetch_images(exclude)).await?;
        let utc_ms = jiff::Timestamp::now().as_millisecond();
        steps
            .time("save", || {
                let mut saved = save_all(&self.paths.out_dir, utc_ms, std::process::id(), raw)?;
                if let (Some(dir), filename) = output {
                    copy_to_output(dir, filename, &mut saved)?;
                }
                Ok::<_, String>(saved)
            })
            .map_err(FlowError::from)
    }

    async fn fetch_images(&self, exclude: &[String]) -> Result<Vec<Vec<u8>>, FlowError> {
        let value = self
            .evaluate(&selectors::generated_images_script(exclude))
            .await?;
        let mut sources: Vec<String> = serde_json::from_value(value)
            .map_err(|error| format!("Could not read the generated images: {error}"))?;
        if sources.is_empty() {
            sources = self.aria_image_sources().await?;
            sources.retain(|src| !exclude.contains(src));
            if !sources.is_empty() {
                self.note_strategy(Element::GalleryImage, Strategy::Aria);
            }
        } else {
            self.note_strategy(Element::GalleryImage, Strategy::Css);
        }
        if sources.is_empty() {
            return Err(FlowError::new(
                ErrorKind::NoImage,
                format!(
                    "seletor `{}` não encontrado: nenhuma imagem pronta para baixar",
                    selectors::GALLERY_IMAGE_SELECTOR
                ),
            ));
        }
        let invalid = |message: String| FlowError::new(ErrorKind::DownloadInvalid, message);
        let mut raw = Vec::with_capacity(sources.len());
        for (index, source) in sources.iter().enumerate() {
            let encoded = self
                .evaluate(&selectors::fetch_image_script(source))
                .await
                .map_err(|error| {
                    invalid(format!("falha ao baixar a imagem {}: {error}", index + 1))
                })?;
            let Value::String(encoded) = encoded else {
                return Err(invalid(format!(
                    "falha ao baixar a imagem {}: resposta vazia",
                    index + 1
                )));
            };
            raw.push(STANDARD.decode(encoded).map_err(|error| {
                invalid(format!(
                    "falha ao baixar a imagem {}: base64 inválido ({error})",
                    index + 1
                ))
            })?);
        }
        Ok(raw)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    const PNG: &[u8] = &[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 1, 2, 3];

    #[test]
    fn sniff_detects_the_three_formats_and_rejects_the_rest() {
        assert_eq!(sniff(PNG), Some(("image/png", "png")));
        assert_eq!(
            sniff(&[0xFF, 0xD8, 0xFF, 0xE0, 0]),
            Some(("image/jpeg", "jpg"))
        );
        assert_eq!(
            sniff(b"RIFF\x10\0\0\0WEBPVP8 "),
            Some(("image/webp", "webp"))
        );
        assert_eq!(sniff(b"RIFF\x10\0\0\0WAVEfmt "), None);
        assert_eq!(sniff(b"RIFF"), None);
        assert_eq!(sniff(b"GIF89a"), None);
        assert_eq!(sniff(b"<html></html>"), None);
        assert_eq!(sniff(&[0x89, b'P', b'N', b'G']), None);
        assert_eq!(sniff(&[]), None);
    }

    #[test]
    fn file_names_follow_the_pattern() {
        assert_eq!(
            file_name(1_700_000_000_123, 42, 1, "png"),
            "1700000000123-42-1.png"
        );
    }

    #[test]
    fn save_all_writes_private_files_and_returns_the_bytes() {
        let tmp = tempfile::tempdir().unwrap();
        let out = tmp.path().join("out");
        let saved = save_all(&out, 7, 9, vec![PNG.to_vec(), b"\xFF\xD8\xFFabc".to_vec()]).unwrap();
        assert_eq!(saved.len(), 2);
        assert_eq!(saved[0].path, out.join("7-9-1.png"));
        assert_eq!(saved[0].mime, "image/png");
        assert_eq!(saved[0].bytes_len, PNG.len());
        assert_eq!(saved[1].path, out.join("7-9-2.jpg"));
        assert_eq!(fs::read(&saved[0].path).unwrap(), PNG);
        let mode = |path: &Path| fs::metadata(path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(&saved[0].path), 0o600);
        assert_eq!(mode(&out), 0o700);
        let leftovers = fs::read_dir(&out).unwrap().count();
        assert_eq!(leftovers, 2, "no temporary file may remain");
    }

    #[test]
    fn save_all_rejects_an_invalid_image_without_writing_anything() {
        let tmp = tempfile::tempdir().unwrap();
        let out = tmp.path().join("out");
        let error = save_all(&out, 7, 9, vec![PNG.to_vec(), b"<html>".to_vec()]).unwrap_err();
        assert!(error.contains("imagem 2"), "{error}");
        assert!(!out.exists() || fs::read_dir(&out).unwrap().count() == 0);
    }

    fn png_header(width: u32, height: u32) -> Vec<u8> {
        let mut bytes = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 0, 0, 0, 13];
        bytes.extend_from_slice(b"IHDR");
        bytes.extend_from_slice(&width.to_be_bytes());
        bytes.extend_from_slice(&height.to_be_bytes());
        bytes
    }

    #[test]
    fn dimensions_from_a_png_header() {
        assert_eq!(dimensions(&png_header(1024, 1536)), Some((1024, 1536)));
        assert_eq!(dimensions(PNG), None, "truncated header");
        let mut not_ihdr = png_header(1, 1);
        not_ihdr[12] = b'X';
        assert_eq!(dimensions(&not_ihdr), None);
    }

    #[test]
    fn dimensions_from_a_jpeg_after_other_segments() {
        // SOI, APP0 (length 4), SOF0 (precision 8, height 300, width 500)
        let mut jpeg = vec![0xFF, 0xD8, 0xFF, 0xE0, 0, 4, 0xAA, 0xBB];
        jpeg.extend_from_slice(&[0xFF, 0xC0, 0, 11, 8, 0x01, 0x2C, 0x01, 0xF4, 3]);
        assert_eq!(dimensions(&jpeg), Some((500, 300)));
        let progressive = [0xFF, 0xD8, 0xFF, 0xC2, 0, 11, 8, 0x00, 0x10, 0x00, 0x20, 3];
        assert_eq!(dimensions(&progressive), Some((32, 16)));
        assert_eq!(dimensions(&[0xFF, 0xD8, 0xFF, 0xE0, 0, 4, 0, 0]), None);
        assert_eq!(dimensions(&[0xFF, 0xD8, 0xFF]), None);
    }

    fn webp(chunk: &[u8; 4], payload: &[u8]) -> Vec<u8> {
        let mut bytes = b"RIFF\0\0\0\0WEBP".to_vec();
        bytes.extend_from_slice(chunk);
        bytes.extend_from_slice(&u32::try_from(payload.len()).unwrap().to_le_bytes());
        bytes.extend_from_slice(payload);
        bytes
    }

    #[test]
    fn dimensions_from_the_three_webp_flavours() {
        // lossy: frame tag(3) + start code + 14-bit width/height (top 2 bits are scale)
        let lossy = webp(
            b"VP8 ",
            &[0, 0, 0, 0x9D, 0x01, 0x2A, 0x40, 0x41, 0x20, 0x41],
        );
        assert_eq!(dimensions(&lossy), Some((0x140, 0x120)));
        // lossless: 0x2F + 14 bits of width-1 + 14 bits of height-1
        let bits: u32 = 99 | (49 << 14);
        let mut payload = vec![0x2F];
        payload.extend_from_slice(&bits.to_le_bytes());
        assert_eq!(dimensions(&webp(b"VP8L", &payload)), Some((100, 50)));
        // extended: flags(4) + 24-bit canvas width-1 and height-1
        let extended = webp(b"VP8X", &[0, 0, 0, 0, 0xFF, 0x03, 0x00, 0xFF, 0x01, 0x00]);
        assert_eq!(dimensions(&extended), Some((1024, 512)));
        assert_eq!(dimensions(&webp(b"VP8 ", &[0; 4])), None);
        assert_eq!(dimensions(&webp(b"ABCD", &[0; 12])), None);
    }

    fn image(path: &str) -> SavedImage {
        SavedImage {
            path: PathBuf::from(path),
            mime: "image/png",
            bytes_len: PNG.len(),
            data: PNG.to_vec(),
            dimensions: None,
            output_path: None,
        }
    }

    #[test]
    fn output_names_never_collide_and_use_create_new() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("novo/sub");
        for expected in ["gato.png", "gato-1.png", "gato-2.png"] {
            let mut saved = vec![image("/out/1-2-1.png")];
            copy_to_output(&dir, Some("gato"), &mut saved).unwrap();
            assert_eq!(saved[0].output_path, Some(dir.join(expected)));
        }
        let mode = |path: &Path| fs::metadata(path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(&dir), 0o700, "created directory is private");
        assert_eq!(mode(&dir.join("gato.png")), 0o644);
        assert_eq!(fs::read(dir.join("gato-1.png")).unwrap(), PNG);
    }

    #[test]
    fn several_images_get_numbered_names_and_the_out_name_is_the_default() {
        let tmp = tempfile::tempdir().unwrap();
        let mut saved = vec![image("/out/7-9-1.png"), image("/out/7-9-2.png")];
        copy_to_output(tmp.path(), Some("par"), &mut saved).unwrap();
        assert_eq!(saved[0].output_path, Some(tmp.path().join("par-1.png")));
        assert_eq!(saved[1].output_path, Some(tmp.path().join("par-2.png")));
        let mut again = vec![image("/out/7-9-1.png")];
        copy_to_output(tmp.path(), None, &mut again).unwrap();
        assert_eq!(again[0].output_path, Some(tmp.path().join("7-9-1.png")));
        let mut twice = vec![image("/out/7-9-1.png")];
        copy_to_output(tmp.path(), None, &mut twice).unwrap();
        assert_eq!(twice[0].output_path, Some(tmp.path().join("7-9-1-1.png")));
    }

    #[test]
    fn existing_output_dir_keeps_its_mode_and_a_failed_copy_leaves_nothing() {
        let tmp = tempfile::tempdir().unwrap();
        fs::set_permissions(tmp.path(), fs::Permissions::from_mode(0o755)).unwrap();
        let mut saved = vec![image("/out/1.png")];
        copy_to_output(tmp.path(), Some("a"), &mut saved).unwrap();
        let mode = fs::metadata(tmp.path()).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o755);
        // a file where the directory should be: nothing is copied
        let blocker = tmp.path().join("arquivo");
        fs::write(&blocker, b"x").unwrap();
        let mut blocked = vec![image("/out/1.png")];
        assert!(copy_to_output(&blocker.join("sub"), Some("a"), &mut blocked).is_err());
        assert!(blocked[0].output_path.is_none());
    }
}
