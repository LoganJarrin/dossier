//! Composer attachments. Everything is checked here: count, sizes, names and,
//! for images, the bytes themselves (png / jpeg / gif / webp only). Each file
//! is written into the thread's worktree as `.dossier/attachments/<uuid>-<name>`,
//! inside the path guard so the agent may read it; `.dossier/` is kept out of
//! git through the repository's `info/exclude` (never its `.gitignore`).
//! Images also go to Claude as base64 image blocks; other files are named in
//! the prompt by their worktree-relative path.

use std::fs::OpenOptions;
use std::io::Write as _;
use std::path::{Component, Path, PathBuf};

use base64::Engine as _;
use serde::Deserialize;
use serde_json::{json, Value};

use crate::core::error::{AppError, AppResult};

/// Where attachments live, relative to the worktree root.
pub const DIR: &str = ".dossier/attachments";
/// The line `info/exclude` gets.
const EXCLUDE_LINE: &str = ".dossier/";
pub const MAX_COUNT: usize = 10;
pub const MAX_IMAGE_BYTES: usize = 5 * 1024 * 1024;
pub const MAX_FILE_BYTES: usize = 20 * 1024 * 1024;
pub const MAX_TOTAL_BYTES: usize = 40 * 1024 * 1024;
const MAX_NAME_CHARS: usize = 80;
const IMAGE_EXTS: &[&str] = &["png", "jpg", "jpeg", "gif", "webp"];

/// One attachment as the webview sends it: the picked or pasted file's name
/// and its bytes in base64. Rust never reads a path the webview chose.
#[derive(Deserialize, specta::Type, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct AttachmentInput {
    pub name: String,
    /// Standard base64 of the bytes.
    pub data: String,
}

/// An attachment that passed the checks, ready to write.
#[derive(Debug, PartialEq)]
pub struct Checked {
    /// The cleaned file name (without the uuid prefix).
    pub name: String,
    pub bytes: Vec<u8>,
    /// `image/png` etc. for an image Claude gets as a block; None for a file.
    pub media_type: Option<&'static str>,
}

/// What was written: worktree-relative paths.
#[derive(Debug, Default, PartialEq)]
pub struct Staged {
    pub images: Vec<String>,
    pub files: Vec<String>,
}

/// The image type the bytes start with, by magic number.
pub fn sniff_image(b: &[u8]) -> Option<&'static str> {
    if b.starts_with(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]) {
        Some("image/png")
    } else if b.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Some("image/jpeg")
    } else if b.starts_with(b"GIF87a") || b.starts_with(b"GIF89a") {
        Some("image/gif")
    } else if b.len() >= 12 && &b[..4] == b"RIFF" && &b[8..12] == b"WEBP" {
        Some("image/webp")
    } else {
        None
    }
}

/// A file name safe to put on disk and in a prompt: refused when it is a
/// path or empty, otherwise reduced to letters, digits, `.`, `-` and `_`,
/// without leading dots, at most 80 characters (the extension kept).
pub fn clean_name(raw: &str) -> AppResult<String> {
    let raw = raw.trim();
    if raw.is_empty() || raw.contains(['/', '\\', '\0']) || raw == "." || raw == ".." {
        return Err(AppError::invalid(format!("\"{}\" is not a file name", raw.chars().take(60).collect::<String>())));
    }
    let mut out = String::new();
    for ch in raw.chars() {
        let keep = ch.is_ascii_alphanumeric() || matches!(ch, '.' | '-' | '_');
        let ch = if keep { ch } else { '-' };
        if ch == '-' && out.ends_with('-') {
            continue;
        }
        out.push(ch);
    }
    let out = out.trim_start_matches(['.', '-']).trim_end_matches('-').to_string();
    let out = if out.is_empty() || out.chars().all(|c| c == '.') { "attachment".to_string() } else { out };
    if out.chars().count() <= MAX_NAME_CHARS {
        return Ok(out);
    }
    let ext = out.rsplit_once('.').map(|(_, e)| e).filter(|e| !e.is_empty() && e.len() <= 10).unwrap_or("");
    let keep = MAX_NAME_CHARS - if ext.is_empty() { 0 } else { ext.len() + 1 };
    let stem: String = out.chars().take(keep).collect();
    Ok(if ext.is_empty() { stem } else { format!("{stem}.{ext}") })
}

fn extension(name: &str) -> String {
    name.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase()).unwrap_or_default()
}

/// Decode and check every attachment before anything is written; one bad
/// attachment refuses the whole message.
pub fn check(inputs: &[AttachmentInput]) -> AppResult<Vec<Checked>> {
    if inputs.len() > MAX_COUNT {
        return Err(AppError::invalid(format!("attach at most {MAX_COUNT} files to one message")));
    }
    let mut total = 0usize;
    let mut out = Vec::with_capacity(inputs.len());
    for input in inputs {
        let name = clean_name(&input.name)?;
        // Base64 is 4 bytes per 3; refuse before decoding something huge.
        if input.data.len() / 4 * 3 > MAX_FILE_BYTES + 3 {
            return Err(AppError::invalid(format!("{name} is over the {} MB limit for files", MAX_FILE_BYTES / (1024 * 1024))));
        }
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(input.data.trim())
            .map_err(|_| AppError::invalid(format!("{name} could not be read")))?;
        if bytes.is_empty() {
            return Err(AppError::invalid(format!("{name} is empty")));
        }
        let media_type = sniff_image(&bytes);
        if media_type.is_none() && IMAGE_EXTS.contains(&extension(&name).as_str()) {
            return Err(AppError::invalid(format!("{name} is named like an image but isn't a PNG, JPEG, GIF or WebP")));
        }
        let cap = if media_type.is_some() { MAX_IMAGE_BYTES } else { MAX_FILE_BYTES };
        if bytes.len() > cap {
            let what = if media_type.is_some() { "images" } else { "files" };
            return Err(AppError::invalid(format!("{name} is over the {} MB limit for {what}", cap / (1024 * 1024))));
        }
        total += bytes.len();
        if total > MAX_TOTAL_BYTES {
            return Err(AppError::invalid(format!("attachments are over {} MB in all", MAX_TOTAL_BYTES / (1024 * 1024))));
        }
        out.push(Checked { name, bytes, media_type });
    }
    Ok(out)
}

/// `info/exclude` with `.dossier/` added; None when it is already there.
pub fn exclude_with(existing: &str) -> Option<String> {
    let has = existing.lines().map(str::trim).any(|l| matches!(l, ".dossier/" | "/.dossier/" | ".dossier" | "/.dossier"));
    if has {
        return None;
    }
    let mut s = existing.to_string();
    if !s.is_empty() && !s.ends_with('\n') {
        s.push('\n');
    }
    s.push_str("# Dossier composer attachments\n");
    s.push_str(EXCLUDE_LINE);
    s.push('\n');
    Some(s)
}

/// Make sure git ignores `.dossier/` in this worktree. A linked worktree's
/// `.git` is a file, so git itself says where `info/exclude` is (the main
/// repository's, which every worktree of it reads).
async fn ensure_excluded(worktree: &Path) -> AppResult<()> {
    let out = super::super::git::git(worktree, &["rev-parse", "--git-path", "info/exclude"]).await?;
    let path = PathBuf::from(out.trim());
    let path = if path.is_absolute() { path } else { worktree.join(path) };
    tokio::task::spawn_blocking(move || -> AppResult<()> {
        let existing = match std::fs::read_to_string(&path) {
            Ok(s) => s,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
            Err(e) => return Err(e.into()),
        };
        if let Some(next) = exclude_with(&existing) {
            if let Some(dir) = path.parent() {
                std::fs::create_dir_all(dir)?;
            }
            std::fs::write(&path, next)?;
        }
        Ok(())
    })
    .await
    .map_err(|e| AppError::Internal(format!("updating info/exclude failed: {e}")))?
}

/// Write checked attachments into the worktree. The attachments folder must
/// resolve inside the worktree (a symlinked `.dossier` is refused) and each
/// file is created fresh, never written through an existing path.
pub fn write_into(worktree: &Path, checked: Vec<Checked>) -> AppResult<Staged> {
    let mut staged = Staged::default();
    if checked.is_empty() {
        return Ok(staged);
    }
    let root = worktree.canonicalize().map_err(|e| AppError::invalid(format!("the thread's worktree is missing: {e}")))?;
    let dir = root.join(DIR);
    // Each level must be a real folder: a symlink the agent planted is never followed.
    for level in [root.join(".dossier"), dir.clone()] {
        match std::fs::symlink_metadata(&level) {
            Ok(m) if m.file_type().is_symlink() || !m.is_dir() => {
                return Err(AppError::invalid(format!("{} is not a plain folder; remove it and try again", level.strip_prefix(&root).unwrap_or(&level).display())));
            }
            Ok(_) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => std::fs::create_dir(&level)?,
            Err(e) => return Err(e.into()),
        }
    }
    if !dir.canonicalize()?.starts_with(&root) {
        return Err(AppError::invalid(".dossier/attachments points outside the worktree; remove it and try again"));
    }
    for c in checked {
        let file = format!("{}-{}", uuid::Uuid::new_v4().simple(), c.name);
        let mut f = OpenOptions::new().write(true).create_new(true).open(dir.join(&file))?;
        f.write_all(&c.bytes)?;
        let rel = format!("{DIR}/{file}");
        if c.media_type.is_some() {
            staged.images.push(rel);
        } else {
            staged.files.push(rel);
        }
    }
    Ok(staged)
}

/// Exclude `.dossier/` from git and write attachments that `check` already
/// passed (a new thread checks before it makes its worktree).
pub async fn stage_checked(worktree: &Path, checked: Vec<Checked>) -> AppResult<Staged> {
    if checked.is_empty() {
        return Ok(Staged::default());
    }
    ensure_excluded(worktree).await?;
    let wt = worktree.to_path_buf();
    tokio::task::spawn_blocking(move || write_into(&wt, checked))
        .await
        .map_err(|e| AppError::Internal(format!("writing attachments failed: {e}")))?
}

/// The prompt with the attached files listed by worktree-relative path.
pub fn with_file_list(prompt: &str, files: &[String]) -> String {
    if files.is_empty() {
        return prompt.to_string();
    }
    let list = files.iter().map(|f| format!("- {f}")).collect::<Vec<_>>().join("\n");
    format!("{}\n\nAttached files (paths relative to the worktree root; read them as needed):\n{list}", prompt.trim_end())
}

/// A stored image path is a plain relative path under `.dossier/attachments/`.
pub fn is_attachment_path(rel: &str) -> bool {
    let p = Path::new(rel);
    rel.starts_with(&format!("{DIR}/")) && p.components().all(|c| matches!(c, Component::Normal(_)))
}

/// Image blocks for Claude's user message, read from the worktree at send
/// time. A path that isn't an attachment, or a file that is gone, too big
/// or not an image any more, is skipped and logged.
pub fn image_blocks(worktree: &Path, images: &[String]) -> Vec<Value> {
    let Ok(root) = worktree.canonicalize() else {
        log::warn!("agents: the worktree {} is missing, so no images were sent", worktree.display());
        return Vec::new();
    };
    let folder = root.join(DIR);
    images
        .iter()
        .filter_map(|rel| {
            // Resolved first: a file the agent swapped for a symlink out of the folder is not read.
            let real = is_attachment_path(rel).then(|| root.join(rel).canonicalize().ok()).flatten().filter(|p| p.starts_with(&folder));
            let Some(real) = real else {
                log::warn!("agents: skipped an image that is missing or outside the attachments folder: {rel}");
                return None;
            };
            let bytes = match std::fs::read(&real) {
                Ok(b) => b,
                Err(e) => {
                    log::warn!("agents: could not read attached image {rel}: {e}");
                    return None;
                }
            };
            let media_type = sniff_image(&bytes).filter(|_| bytes.len() <= MAX_IMAGE_BYTES)?;
            let data = base64::engine::general_purpose::STANDARD.encode(&bytes);
            Some(json!({ "type": "image", "source": { "type": "base64", "media_type": media_type, "data": data } }))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const PNG: &[u8] = &[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 0, 0, 0, 13];

    fn input(name: &str, bytes: &[u8]) -> AttachmentInput {
        AttachmentInput { name: name.into(), data: base64::engine::general_purpose::STANDARD.encode(bytes) }
    }

    #[test]
    fn names_are_cleaned_or_refused() {
        assert_eq!(clean_name("Screen Shot 2026-11-28 at 4.30 PM.png").unwrap(), "Screen-Shot-2026-11-28-at-4.30-PM.png");
        assert_eq!(clean_name(".env").unwrap(), "env");
        assert_eq!(clean_name("résumé.pdf").unwrap(), "r-sum-.pdf");
        assert_eq!(clean_name("***").unwrap(), "attachment");
        for bad in ["", "  ", "../etc/passwd", "a/b.txt", "a\\b.txt", "..", "nul\0.txt"] {
            assert!(matches!(clean_name(bad), Err(AppError::Invalid(_))), "{bad:?}");
        }
        let long = format!("{}.txt", "x".repeat(200));
        let short = clean_name(&long).unwrap();
        assert_eq!(short.chars().count(), MAX_NAME_CHARS);
        assert!(short.ends_with(".txt"));
    }

    #[test]
    fn images_are_known_by_their_bytes() {
        assert_eq!(sniff_image(PNG), Some("image/png"));
        assert_eq!(sniff_image(&[0xFF, 0xD8, 0xFF, 0xE0]), Some("image/jpeg"));
        assert_eq!(sniff_image(b"GIF89a...."), Some("image/gif"));
        assert_eq!(sniff_image(b"RIFF\0\0\0\0WEBPVP8 "), Some("image/webp"));
        assert_eq!(sniff_image(b"<svg xmlns"), None);
        assert_eq!(sniff_image(b"RIFF\0\0\0\0WAVE"), None);
    }

    #[test]
    fn checks_sizes_counts_and_disguised_images() {
        let ok = check(&[input("shot.png", PNG), input("notes.md", b"# hi")]).unwrap();
        assert_eq!(ok[0].media_type, Some("image/png"));
        assert_eq!((ok[1].name.as_str(), ok[1].media_type), ("notes.md", None));

        let big_image = [PNG, &vec![0u8; MAX_IMAGE_BYTES][..]].concat();
        assert!(matches!(check(&[input("big.png", &big_image)]), Err(AppError::Invalid(m)) if m.contains("5 MB")));
        assert!(check(&[input("big.bin", &vec![1u8; MAX_IMAGE_BYTES + 10])]).is_ok(), "a non-image may pass 5 MB");
        assert!(matches!(check(&[input("fake.png", b"not a png")]), Err(AppError::Invalid(_))));
        assert!(matches!(check(&[input("empty.txt", b"")]), Err(AppError::Invalid(_))));
        assert!(matches!(check(&[AttachmentInput { name: "x.txt".into(), data: "%%%".into() }]), Err(AppError::Invalid(_))));
        let many: Vec<_> = (0..=MAX_COUNT).map(|i| input(&format!("{i}.txt"), b"x")).collect();
        assert!(matches!(check(&many), Err(AppError::Invalid(_))));
        let huge = AttachmentInput { name: "huge.bin".into(), data: "A".repeat(MAX_FILE_BYTES / 3 * 4 + 400) };
        assert!(matches!(check(&[huge]), Err(AppError::Invalid(m)) if m.contains("20 MB")));
    }

    #[test]
    fn the_exclude_line_is_added_once() {
        assert_eq!(exclude_with("").unwrap(), "# Dossier composer attachments\n.dossier/\n");
        assert_eq!(exclude_with("*.log").unwrap(), "*.log\n# Dossier composer attachments\n.dossier/\n");
        assert_eq!(exclude_with("*.log\n.dossier/\n"), None);
        assert_eq!(exclude_with("/.dossier\n"), None);
    }

    #[test]
    fn files_land_in_the_worktree_and_images_become_blocks() {
        let wt = std::env::temp_dir().join(format!("dossier-attach-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&wt);
        std::fs::create_dir_all(&wt).unwrap();
        let staged = write_into(&wt, check(&[input("shot.png", PNG), input("log file.txt", b"boom")]).unwrap()).unwrap();
        assert_eq!((staged.images.len(), staged.files.len()), (1, 1));
        assert!(staged.files[0].starts_with(".dossier/attachments/") && staged.files[0].ends_with("-log-file.txt"));
        assert_eq!(std::fs::read(wt.join(&staged.files[0])).unwrap(), b"boom");

        let blocks = image_blocks(&wt, &[staged.images[0].clone(), "../outside.png".into(), ".dossier/attachments/gone.png".into(), staged.files[0].clone()]);
        assert_eq!(blocks.len(), 1, "only the real image is sent");
        assert_eq!(blocks[0]["type"], "image");
        assert_eq!(blocks[0]["source"]["media_type"], "image/png");
        assert_eq!(blocks[0]["source"]["data"], base64::engine::general_purpose::STANDARD.encode(PNG));
        assert_eq!(write_into(&wt, Vec::new()).unwrap(), Staged::default());

        #[cfg(unix)]
        {
            let evil = std::env::temp_dir().join(format!("dossier-attach-evil-{}", std::process::id()));
            let wt2 = std::env::temp_dir().join(format!("dossier-attach-2-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&evil);
            let _ = std::fs::remove_dir_all(&wt2);
            std::fs::create_dir_all(&evil).unwrap();
            std::fs::create_dir_all(&wt2).unwrap();
            std::os::unix::fs::symlink(&evil, wt2.join(".dossier")).unwrap();
            assert!(matches!(write_into(&wt2, check(&[input("a.txt", b"x")]).unwrap()), Err(AppError::Invalid(_))));
            assert!(std::fs::read_dir(&evil).unwrap().next().is_none(), "nothing written through the link");
            std::fs::write(evil.join("outside.png"), PNG).unwrap();
            std::os::unix::fs::symlink(evil.join("outside.png"), wt.join(".dossier/attachments/swapped.png")).unwrap();
            assert!(image_blocks(&wt, &[".dossier/attachments/swapped.png".into()]).is_empty(), "a link out of the folder is not read");
            let _ = std::fs::remove_dir_all(&evil);
            let _ = std::fs::remove_dir_all(&wt2);
        }
        let _ = std::fs::remove_dir_all(&wt);
    }

    #[test]
    fn attachment_paths_stay_in_the_folder() {
        assert!(is_attachment_path(".dossier/attachments/abc-shot.png"));
        assert!(!is_attachment_path(".dossier/attachments/../../etc/passwd"));
        assert!(!is_attachment_path("/etc/passwd"));
        assert!(!is_attachment_path("src/main.rs"));
        assert_eq!(with_file_list("Look", &[]), "Look");
        assert_eq!(with_file_list("Look\n", &[".dossier/attachments/a-x.txt".into()]), "Look\n\nAttached files (paths relative to the worktree root; read them as needed):\n- .dossier/attachments/a-x.txt");
    }
}
