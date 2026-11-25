//! Options of `generate_image` beyond the prompt: validation (always before the profile lock
//! and Chrome, SOTA-AC10/AC13), the English prompt suffix (AC11) and the `attach` step that
//! hands reference images to the page's file input (AC9).

use super::{
    download::sniff,
    selectors::{self, Element, Strategy},
};
use crate::browser::BrowserSession;
use crate::telemetry::error::{ErrorKind, FlowError};
use serde::Deserialize;
use serde_json::json;
use std::{
    env, fs,
    io::Read,
    path::{Component, Path, PathBuf},
    time::Duration,
};
use tokio::time::{sleep, Instant};

pub const MAX_REFERENCES: usize = 4;
pub const MAX_REFERENCE_BYTES: u64 = 20 * 1024 * 1024;
pub const MAX_FILENAME_CHARS: usize = 100;
pub const ASPECT_RATIOS: [&str; 8] = ["1:1", "2:3", "3:2", "3:4", "4:3", "9:16", "16:9", "21:9"];
const CONVERSATION_PREFIX: &str = "https://chatgpt.com/c/";
const ATTACH_WAIT: Duration = Duration::from_secs(60);
const ATTACH_POLL: Duration = Duration::from_millis(400);
/// Consecutive ready readings before the previews count as settled.
const ATTACH_STABLE: u32 = 2;

/// The optional arguments exactly as the client sent them.
#[derive(Debug, Default, Clone)]
pub struct RawOptions {
    pub reference_images: Option<Vec<String>>,
    pub aspect_ratio: Option<String>,
    pub transparent_background: Option<bool>,
    pub conversation_url: Option<String>,
    pub output_dir: Option<String>,
    pub filename: Option<String>,
}

/// Validated options. Paths are canonical and under an allowed root.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct ImageOptions {
    pub references: Vec<PathBuf>,
    pub aspect_ratio: Option<String>,
    pub transparent: bool,
    /// `/c/<id>` of the conversation to continue.
    pub conversation_path: Option<String>,
    pub output_dir: Option<PathBuf>,
    pub filename: Option<String>,
}

/// Canonical `$HOME` and `/tmp`: the only trees reference files and `output_dir` may live in
/// (defense against a prompt-injected path; A4). A `$HOME` of `/` is ignored.
pub fn allowed_roots() -> Vec<PathBuf> {
    [
        Some(PathBuf::from("/tmp")),
        env::var_os("HOME").map(PathBuf::from),
    ]
    .into_iter()
    .flatten()
    .filter(|path| path.is_absolute())
    .filter_map(|path| fs::canonicalize(path).ok())
    .filter(|path| path.parent().is_some())
    .collect()
}

fn under_roots(path: &Path, roots: &[PathBuf]) -> bool {
    roots.iter().any(|root| path.starts_with(root))
}

fn require_absolute<'a>(field: &str, text: &'a str) -> Result<&'a Path, String> {
    if text.is_empty() || text.contains('\0') {
        return Err(format!("{field}: caminho vazio ou com NUL"));
    }
    let path = Path::new(text);
    if path.is_absolute() {
        Ok(path)
    } else {
        Err(format!("{field}: o caminho precisa ser absoluto ({text})"))
    }
}

fn validate_reference(text: &str, roots: &[PathBuf]) -> Result<PathBuf, String> {
    let field = "reference_images";
    let path = require_absolute(field, text)?;
    let real = fs::canonicalize(path).map_err(|_| format!("{field}: {text} não existe"))?;
    if !under_roots(&real, roots) {
        return Err(format!("{field}: {text} fica fora de $HOME e /tmp"));
    }
    if real.to_str().is_none() {
        return Err(format!("{field}: o caminho não é UTF-8 ({text})"));
    }
    let meta = fs::metadata(&real).map_err(|error| format!("{field}: {text}: {error}"))?;
    if !meta.is_file() {
        return Err(format!("{field}: {text} não é um arquivo"));
    }
    if meta.len() > MAX_REFERENCE_BYTES {
        return Err(format!("{field}: {text} passa de 20 MB"));
    }
    let mut head = [0u8; 12];
    let read = fs::File::open(&real)
        .and_then(|mut file| file.read(&mut head))
        .map_err(|error| format!("{field}: {text}: {error}"))?;
    if sniff(&head[..read]).is_none() {
        return Err(format!("{field}: {text} não é PNG, JPEG nem WebP"));
    }
    Ok(real)
}

fn validate_references(paths: &[String], roots: &[PathBuf]) -> Result<Vec<PathBuf>, String> {
    if !(1..=MAX_REFERENCES).contains(&paths.len()) {
        return Err(format!(
            "reference_images: envie de 1 a {MAX_REFERENCES} arquivos"
        ));
    }
    paths
        .iter()
        .map(|path| validate_reference(path, roots))
        .collect()
}

fn validate_aspect(ratio: &str) -> Result<String, String> {
    if ASPECT_RATIOS.contains(&ratio) {
        Ok(ratio.to_owned())
    } else {
        Err(format!(
            "aspect_ratio: use um de {}",
            ASPECT_RATIOS.join(", ")
        ))
    }
}

/// Only `https://chatgpt.com/c/<id>`; returns `/c/<id>`.
fn validate_conversation(url: &str) -> Result<String, String> {
    let id = url.strip_prefix(CONVERSATION_PREFIX).unwrap_or_default();
    if !id.is_empty() && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-') {
        Ok(format!("/c/{id}"))
    } else {
        Err(format!(
            "conversation_url: só {CONVERSATION_PREFIX}<id> com id [A-Za-z0-9-]+"
        ))
    }
}

/// Absolute, no `..`, and (after resolving the deepest existing ancestor, symlinks included)
/// under an allowed root. The directory itself is created at save time.
fn validate_output_dir(text: &str, roots: &[PathBuf]) -> Result<PathBuf, String> {
    let field = "output_dir";
    let path = require_absolute(field, text)?;
    if path.components().any(|part| part == Component::ParentDir) {
        return Err(format!("{field}: sem `..` ({text})"));
    }
    let mut existing = path;
    let mut missing = Vec::new();
    while !existing.exists() {
        match (existing.file_name(), existing.parent()) {
            (Some(name), Some(parent)) => {
                missing.push(name);
                existing = parent;
            }
            _ => return Err(format!("{field}: {text} não tem um ancestral existente")),
        }
    }
    let mut real = fs::canonicalize(existing).map_err(|error| format!("{field}: {error}"))?;
    if !real.is_dir() {
        return Err(format!(
            "{field}: {text} passa por algo que não é diretório"
        ));
    }
    real.extend(missing.iter().rev());
    if !under_roots(&real, roots) {
        return Err(format!("{field}: {text} fica fora de $HOME e /tmp"));
    }
    Ok(real)
}

/// A known image extension is dropped once: the saved file gets the one of its mime, so
/// `gato.png` stays `gato.png` instead of `gato.png.png`.
fn strip_image_extension(name: &str) -> &str {
    for ext in [".png", ".jpg", ".jpeg", ".webp"] {
        if let Some(stem) = name
            .len()
            .checked_sub(ext.len())
            .filter(|at| *at > 0)
            .and_then(|at| name.get(..at).zip(name.get(at..)))
            .filter(|(_, tail)| tail.eq_ignore_ascii_case(ext))
            .map(|(stem, _)| stem)
        {
            return stem;
        }
    }
    name
}

/// The extension comes from the image's mime, so `filename` is only the stem.
fn validate_filename(name: &str) -> Result<String, String> {
    let name = strip_image_extension(name);
    let bad = |why: &str| Err(format!("filename: {why}"));
    if name.trim().is_empty() {
        bad("não pode ser vazio")
    } else if name.contains('/') || name.contains('\0') || name.contains("..") {
        bad("sem `/`, `..` nem NUL")
    } else if name.starts_with('.') {
        bad("não pode começar com `.`")
    } else if name.chars().count() > MAX_FILENAME_CHARS {
        bad("até 100 caracteres")
    } else {
        Ok(name.to_owned())
    }
}

/// Every check of the optional arguments; the first failure wins.
pub fn validate(raw: &RawOptions, roots: &[PathBuf]) -> Result<ImageOptions, String> {
    Ok(ImageOptions {
        references: raw
            .reference_images
            .as_deref()
            .map(|paths| validate_references(paths, roots))
            .transpose()?
            .unwrap_or_default(),
        aspect_ratio: raw
            .aspect_ratio
            .as_deref()
            .map(validate_aspect)
            .transpose()?,
        transparent: raw.transparent_background.unwrap_or(false),
        conversation_path: raw
            .conversation_url
            .as_deref()
            .map(validate_conversation)
            .transpose()?,
        output_dir: raw
            .output_dir
            .as_deref()
            .map(|dir| validate_output_dir(dir, roots))
            .transpose()?,
        filename: raw.filename.as_deref().map(validate_filename).transpose()?,
    })
}

fn aspect_label(ratio: &str) -> &'static str {
    match ratio {
        "1:1" => "square",
        "2:3" | "3:4" => "portrait",
        "3:2" | "4:3" => "landscape",
        "9:16" => "tall",
        _ => "wide",
    }
}

/// English instructions appended to what is typed; they do not count toward the 4000 chars.
pub fn prompt_suffix(options: &ImageOptions) -> String {
    let mut suffix = String::new();
    if let Some(ratio) = &options.aspect_ratio {
        suffix.push_str(&format!(
            "\n\nAspect ratio: {ratio} ({}).",
            aspect_label(ratio)
        ));
    }
    if options.transparent {
        suffix.push_str("\n\nTransparent background (PNG with alpha), no backdrop.");
    }
    suffix
}

/// Where the conversation is opened: the scheme, host and query of the configured URL (the
/// production `https://chatgpt.com/`, or the local fixture) with the validated `/c/<id>` path.
pub fn conversation_target(base: &str, conversation_path: &str) -> String {
    let (before_query, query) = match base.split_once('?') {
        Some((head, query)) => (head, Some(query)),
        None => (base, None),
    };
    let before_query = before_query.split('#').next().unwrap_or(before_query);
    let origin_end = before_query.find("://").map_or(0, |scheme| scheme + 3);
    let origin = before_query[origin_end..]
        .find('/')
        .map_or(before_query, |slash| &before_query[..origin_end + slash]);
    match query {
        Some(query) => format!("{origin}{conversation_path}?{query}"),
        None => format!("{origin}{conversation_path}"),
    }
}

#[derive(Debug, Deserialize)]
pub(super) struct AttachReading {
    previews: usize,
    busy: bool,
}

/// Previews are ready once at least `expected` show and no spinner is left.
pub(super) fn attach_ready(reading: &AttachReading, expected: usize) -> bool {
    reading.previews >= expected && !reading.busy
}

impl BrowserSession {
    /// Step `attach`: `DOM.setFileInputFiles` on the file input, then wait for `files.len()`
    /// previews without a spinner (≤60 s). Never touches the composer text (no Ctrl+A: the
    /// `Create image` pill must survive).
    pub(super) async fn attach_references(&self, files: &[PathBuf]) -> Result<(), FlowError> {
        let fail = |message: String| FlowError::new(ErrorKind::AttachFailed, message);
        let cdp = self.cdp()?;
        let found = cdp
            .call(
                "Runtime.evaluate",
                json!({"expression": selectors::FILE_INPUT_FINDER}),
            )
            .await?;
        let object_id = found["result"]["objectId"].as_str().ok_or_else(|| {
            fail("elemento `file_input` não encontrado: nenhum input de arquivo na página".into())
        })?;
        self.note_strategy(Element::FileInput, Strategy::Css);
        let paths: Vec<&str> = files.iter().filter_map(|path| path.to_str()).collect();
        cdp.call(
            "DOM.setFileInputFiles",
            json!({"files": paths, "objectId": object_id}),
        )
        .await
        .map_err(|error| fail(format!("não consegui anexar os arquivos: {error}")))?;
        let deadline = Instant::now() + ATTACH_WAIT;
        let mut stable = 0;
        loop {
            let value = cdp.evaluate(&selectors::attach_state_script()).await?;
            let reading: AttachReading = serde_json::from_value(value)
                .map_err(|error| fail(format!("leitura dos anexos inválida: {error}")))?;
            if attach_ready(&reading, files.len()) {
                stable += 1;
                if stable >= ATTACH_STABLE {
                    self.note_strategy(Element::UploadPreview, Strategy::Css);
                    return Ok(());
                }
            } else {
                stable = 0;
            }
            if Instant::now() >= deadline {
                return Err(fail(format!(
                    "os anexos não ficaram prontos em {} s (previews vistos: {}, esperados: {}{})",
                    ATTACH_WAIT.as_secs(),
                    reading.previews,
                    files.len(),
                    if reading.busy { ", ainda enviando" } else { "" }
                )));
            }
            sleep(ATTACH_POLL).await;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    const PNG: &[u8] = &[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 0, 0, 0, 0];

    fn roots_of(dir: &Path) -> Vec<PathBuf> {
        vec![fs::canonicalize(dir).unwrap()]
    }

    fn raw_refs(paths: &[&Path]) -> RawOptions {
        RawOptions {
            reference_images: Some(paths.iter().map(|p| p.display().to_string()).collect()),
            ..RawOptions::default()
        }
    }

    #[test]
    fn no_options_validate_to_the_defaults() {
        let options = validate(&RawOptions::default(), &[]).unwrap();
        assert_eq!(options, ImageOptions::default());
        assert!(prompt_suffix(&options).is_empty());
    }

    #[test]
    fn reference_images_accept_the_three_formats_under_a_root() {
        let tmp = tempfile::tempdir().unwrap();
        let mut files = Vec::new();
        for (name, bytes) in [
            ("a.png", PNG.to_vec()),
            ("b.jpg", vec![0xFF, 0xD8, 0xFF, 0xE0, 0, 0]),
            ("c.webp", b"RIFF\x10\0\0\0WEBPVP8 ".to_vec()),
        ] {
            let path = tmp.path().join(name);
            fs::write(&path, bytes).unwrap();
            files.push(path);
        }
        let refs: Vec<&Path> = files.iter().map(PathBuf::as_path).collect();
        let options = validate(&raw_refs(&refs), &roots_of(tmp.path())).unwrap();
        assert_eq!(options.references.len(), 3);
    }

    #[test]
    fn reference_images_reject_every_bad_input() {
        let tmp = tempfile::tempdir().unwrap();
        let roots = roots_of(tmp.path());
        let good = tmp.path().join("a.png");
        fs::write(&good, PNG).unwrap();
        let text = tmp.path().join("a.txt");
        fs::write(&text, b"hello world, not an image").unwrap();
        let big = tmp.path().join("big.png");
        let file = fs::File::create(&big).unwrap();
        file.set_len(MAX_REFERENCE_BYTES + 1).unwrap();
        fs::write(tmp.path().join("small.png"), PNG).unwrap();
        let outside = tempfile::tempdir().unwrap();
        let foreign = outside.path().join("x.png");
        fs::write(&foreign, PNG).unwrap();
        let link = tmp.path().join("link.png");
        symlink(&foreign, &link).unwrap();
        let cases: Vec<(RawOptions, &str)> = vec![
            (raw_refs(&[]), "1 a 4"),
            (raw_refs(&[&good, &good, &good, &good, &good]), "1 a 4"),
            (raw_refs(&[&tmp.path().join("missing.png")]), "não existe"),
            (raw_refs(&[Path::new("relativo.png")]), "absoluto"),
            (raw_refs(&[&text]), "não é PNG"),
            (raw_refs(&[&big]), "20 MB"),
            (raw_refs(&[tmp.path()]), "não é um arquivo"),
            (raw_refs(&[&foreign]), "fora de $HOME"),
            (raw_refs(&[&link]), "fora de $HOME"),
            (raw_refs(&[&tmp.path().join("../small.png")]), "não existe"),
        ];
        for (raw, expected) in cases {
            let error = validate(&raw, &roots).unwrap_err();
            assert!(error.contains(expected), "{expected}: {error}");
        }
        let empty = RawOptions {
            reference_images: Some(vec![String::new()]),
            ..RawOptions::default()
        };
        assert!(validate(&empty, &roots).is_err());
        let nul = RawOptions {
            reference_images: Some(vec!["/tmp/a\0.png".into()]),
            ..RawOptions::default()
        };
        assert!(validate(&nul, &roots).is_err());
    }

    #[test]
    fn dot_dot_cannot_climb_out_of_a_root() {
        let outer = tempfile::tempdir().unwrap();
        let inner = outer.path().join("inner");
        fs::create_dir(&inner).unwrap();
        let escape = outer.path().join("secret.png");
        fs::write(&escape, PNG).unwrap();
        let sneaky = inner.join("..").join("secret.png");
        let error = validate(&raw_refs(&[&sneaky]), &roots_of(&inner)).unwrap_err();
        assert!(error.contains("fora de $HOME"), "{error}");
    }

    #[test]
    fn aspect_ratio_accepts_only_the_listed_values() {
        for ratio in ASPECT_RATIOS {
            let raw = RawOptions {
                aspect_ratio: Some(ratio.to_owned()),
                ..RawOptions::default()
            };
            assert!(validate(&raw, &[]).is_ok(), "{ratio}");
        }
        for bad in ["", "16:10", "16 : 9", "9:16 ", "1:2", "wide"] {
            let raw = RawOptions {
                aspect_ratio: Some(bad.to_owned()),
                ..RawOptions::default()
            };
            assert!(validate(&raw, &[]).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn conversation_url_is_only_a_chatgpt_conversation() {
        for (good, path) in [
            ("https://chatgpt.com/c/abc-123", "/c/abc-123"),
            (
                "https://chatgpt.com/c/00000000-0000-4000-8000-000000000001",
                "/c/00000000-0000-4000-8000-000000000001",
            ),
        ] {
            let raw = RawOptions {
                conversation_url: Some(good.to_owned()),
                ..RawOptions::default()
            };
            assert_eq!(
                validate(&raw, &[]).unwrap().conversation_path.as_deref(),
                Some(path)
            );
        }
        for bad in [
            "",
            "https://chatgpt.com/",
            "https://chatgpt.com/c/",
            "https://chatgpt.com/c/a/b",
            "https://chatgpt.com/c/a?x=1",
            "https://chatgpt.com/c/a#x",
            "https://chatgpt.com/c/a b",
            "http://chatgpt.com/c/abc",
            "https://chatgpt.com.evil.com/c/abc",
            "https://evil.com/https://chatgpt.com/c/abc",
            "https://chatgpt.com/g/abc",
            "https://chatgpt.com/c/ab_c",
        ] {
            let raw = RawOptions {
                conversation_url: Some(bad.to_owned()),
                ..RawOptions::default()
            };
            assert!(validate(&raw, &[]).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn output_dir_must_be_absolute_clean_and_under_a_root() {
        let tmp = tempfile::tempdir().unwrap();
        let roots = roots_of(tmp.path());
        let raw = |dir: &str| RawOptions {
            output_dir: Some(dir.to_owned()),
            ..RawOptions::default()
        };
        let real = fs::canonicalize(tmp.path()).unwrap();
        let existing = validate(&raw(&tmp.path().display().to_string()), &roots).unwrap();
        assert_eq!(existing.output_dir, Some(real.clone()));
        let nested = tmp.path().join("a/b");
        let missing = validate(&raw(&nested.display().to_string()), &roots).unwrap();
        assert_eq!(missing.output_dir, Some(real.join("a/b")));
        assert!(!nested.exists(), "validation creates nothing");
        let outside = tempfile::tempdir().unwrap();
        let link = tmp.path().join("link");
        symlink(outside.path(), &link).unwrap();
        for bad in [
            "".to_owned(),
            "relativo".to_owned(),
            "/tmp/../etc".to_owned(),
            format!("{}/../x", tmp.path().display()),
            outside.path().display().to_string(),
            link.display().to_string(),
            link.join("novo").display().to_string(),
            "/etc/azam".to_owned(),
            "/tmp/a\0b".to_owned(),
        ] {
            assert!(validate(&raw(&bad), &roots).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn a_known_image_extension_is_dropped_from_the_filename_once() {
        let name = |text: &str| {
            validate(
                &RawOptions {
                    filename: Some(text.to_owned()),
                    ..RawOptions::default()
                },
                &[],
            )
        };
        for (given, stem) in [
            ("gato.png", "gato"),
            ("gato.JPG", "gato"),
            ("gato.Jpeg", "gato"),
            ("gato.webp", "gato"),
            ("gato.png.png", "gato.png"),
            ("gato.gif", "gato.gif"),
            ("gatopng", "gatopng"),
            ("é.png", "é"),
        ] {
            assert_eq!(
                name(given).unwrap().filename.as_deref(),
                Some(stem),
                "{given}"
            );
        }
        assert!(name(".png").is_err(), "a bare extension has no stem");
        assert!(name("  .png").is_err());
    }

    #[test]
    fn filename_rules() {
        let raw = |name: &str| RawOptions {
            filename: Some(name.to_owned()),
            ..RawOptions::default()
        };
        for good in ["gato", "gato azul", "a.b", &"x".repeat(100)] {
            assert!(validate(&raw(good), &[]).is_ok(), "{good}");
        }
        for bad in [
            "",
            "   ",
            "a/b",
            "/abs",
            "..",
            "a..b",
            "../x",
            ".oculto",
            "a\0b",
            &"x".repeat(101),
        ] {
            assert!(validate(&raw(bad), &[]).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn prompt_suffix_names_the_ratio_and_the_transparency() {
        let with = |ratio: Option<&str>, transparent| ImageOptions {
            aspect_ratio: ratio.map(str::to_owned),
            transparent,
            ..ImageOptions::default()
        };
        assert_eq!(
            prompt_suffix(&with(Some("16:9"), false)),
            "\n\nAspect ratio: 16:9 (wide)."
        );
        assert_eq!(
            prompt_suffix(&with(None, true)),
            "\n\nTransparent background (PNG with alpha), no backdrop."
        );
        assert_eq!(
            prompt_suffix(&with(Some("1:1"), true)),
            "\n\nAspect ratio: 1:1 (square).\n\nTransparent background (PNG with alpha), no backdrop."
        );
        for (ratio, label) in [
            ("2:3", "portrait"),
            ("3:4", "portrait"),
            ("3:2", "landscape"),
            ("4:3", "landscape"),
            ("9:16", "tall"),
            ("21:9", "wide"),
        ] {
            assert!(prompt_suffix(&with(Some(ratio), false)).contains(&format!("({label})")));
        }
    }

    #[test]
    fn conversation_target_keeps_the_origin_and_the_query_of_the_base() {
        assert_eq!(
            conversation_target("https://chatgpt.com/", "/c/x"),
            "https://chatgpt.com/c/x"
        );
        assert_eq!(
            conversation_target("https://chatgpt.com", "/c/x"),
            "https://chatgpt.com/c/x"
        );
        assert_eq!(
            conversation_target("http://127.0.0.1:8080/?mode=ok,pill", "/c/x"),
            "http://127.0.0.1:8080/c/x?mode=ok,pill"
        );
    }

    #[test]
    fn previews_are_ready_when_enough_and_not_busy() {
        let reading = |previews, busy| AttachReading { previews, busy };
        assert!(attach_ready(&reading(2, false), 2));
        assert!(attach_ready(&reading(3, false), 2));
        assert!(!attach_ready(&reading(1, false), 2));
        assert!(!attach_ready(&reading(2, true), 2));
        assert!(!attach_ready(&reading(0, false), 1));
    }
}
