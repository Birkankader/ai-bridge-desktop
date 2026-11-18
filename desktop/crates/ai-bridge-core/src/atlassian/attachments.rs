//! The attachments of a Jira issue a chat is started from: copied to
//! `~/.ai-bridge/jira-attachments/<KEY>/<id>-<name>`, then sorted into what the chat's first
//! message carries (pictures the model sees, text it reads) and what the agent finds by its path.
//!
//! Every agent reads a file attachment from a path, and a chat's history keeps naming that path,
//! so a copy stays after the send. Like `pastes/` this is the app's own scratch space: a copy not
//! used for 30 days goes when an issue's attachments are next copied, and a key's folder goes
//! with its last file. An attachment's file never changes on the server (a new upload is a new
//! attachment), so a copy of the right size is used again instead of downloaded again.

use super::{jira, Server};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

/// The folder under the data directory.
pub const DIR: &str = "jira-attachments";
const KEEP_FOR: Duration = Duration::from_secs(30 * 24 * 60 * 60);
/// The attachments of one issue that are looked at; the rest are left on the issue's page.
pub const MAX_ATTACHMENTS: usize = 30;
/// The largest file copied; a larger one is only named.
pub const MAX_FILE_BYTES: usize = 25 * 1024 * 1024;
/// The most copied for one issue in all.
const MAX_TOTAL_BYTES: usize = 150 * 1024 * 1024;
// The built-in agent's limits for one message (`native::validate_attachments`, the store's
// 10 MiB a picture and 20 MiB in all), so a message it is given is never refused for them.
const MAX_IMAGES: usize = 4;
const MAX_IMAGE_BYTES: usize = 10 * 1024 * 1024;
const MAX_IMAGE_TOTAL: usize = 20 * 1024 * 1024;
const MAX_TEXT_FILES: usize = 10;
/// How long one document may take to be read as text before it is only named.
const READ_TIME: Duration = Duration::from_secs(30);

/// How the first message carries an attachment.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Attach {
    /// A picture the model is shown.
    Image(&'static str),
    /// A text, PDF or office file whose text the model reads.
    File,
}

/// One attachment of the issue and what became of it.
#[derive(Debug, Clone)]
pub struct Item {
    /// Jira's entry, as it came.
    pub attachment: Value,
    /// The copy on this computer.
    pub path: Option<PathBuf>,
    pub attach: Option<Attach>,
    /// Why it is not carried by the message, in words for the agent.
    pub reason: Option<String>,
    /// A picture's bytes, for the message.
    pub image: Option<Vec<u8>>,
}

impl Item {
    pub fn name(&self) -> &str {
        self.attachment["filename"].as_str().unwrap_or("file")
    }

    /// What the windows are told: Jira's entry and what became of it. A picture the message
    /// carries comes with its bytes, as the composer holds an image it attaches.
    pub fn view(&self) -> Value {
        use base64::Engine as _;
        let mut view = json!({
            "attachment": self.attachment,
            "path": self.path.as_ref().map(|path| path.to_string_lossy().into_owned()),
        });
        match self.attach {
            Some(Attach::Image(mime)) => {
                view["attach"] = json!("image");
                view["mimeType"] = json!(mime);
                if let Some(bytes) = &self.image {
                    view["base64"] = json!(base64::engine::general_purpose::STANDARD.encode(bytes));
                }
            }
            Some(Attach::File) => view["attach"] = json!("file"),
            None => {}
        }
        if let Some(reason) = &self.reason {
            view["reason"] = json!(reason);
        }
        view
    }
}

/// The picture formats the built-in agent takes, known by their first bytes (as its store checks
/// them), not by the name or the type the server gave.
pub fn image_mime(bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some("image/png")
    } else if bytes.starts_with(&[0xff, 0xd8, 0xff]) {
        Some("image/jpeg")
    } else if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        Some("image/gif")
    } else if bytes.len() >= 12 && bytes.starts_with(b"RIFF") && &bytes[8..12] == b"WEBP" {
        Some("image/webp")
    } else {
        None
    }
}

/// A file name that is safe on every system: no folder, no character Windows refuses, no dot or
/// space at its end, at most 120 characters. Nothing usable left is `file`.
pub fn safe_name(name: &str) -> String {
    let name = name.rsplit(['/', '\\']).next().unwrap_or(name);
    let mut out: String = name
        .chars()
        .map(|c| match c {
            '<' | '>' | ':' | '"' | '|' | '?' | '*' => '_',
            c if c.is_control() => '_',
            c => c,
        })
        .take(120)
        .collect();
    while out.ends_with(['.', ' ']) {
        out.pop();
    }
    let trimmed = out.trim_start_matches(['.', ' ']);
    if trimmed.is_empty() {
        "file".to_owned()
    } else {
        trimmed.to_owned()
    }
}

/// Where the copy of one attachment goes: `<root>/<KEY>/<id>-<name>`. `key` was checked as an
/// issue key, so it names one folder.
pub fn copy_path(root: &Path, key: &str, attachment: &Value) -> Option<PathBuf> {
    let id = attachment["id"]
        .as_str()
        .map(str::to_owned)
        .or_else(|| attachment["id"].as_u64().map(|id| id.to_string()))
        .filter(|id| !id.is_empty() && id.len() <= 20 && id.bytes().all(|b| b.is_ascii_digit()))?;
    let name = safe_name(attachment["filename"].as_str().unwrap_or("file"));
    Some(root.join(key).join(format!("{id}-{name}")))
}

/// A copy of `size` bytes that is already there, read back; its time is renewed, so it is kept
/// another 30 days.
fn existing(path: &Path, size: Option<u64>) -> Option<Vec<u8>> {
    let size = size?;
    let metadata = std::fs::metadata(path).ok()?;
    if !metadata.is_file() || metadata.len() != size {
        return None;
    }
    let bytes = std::fs::read(path).ok()?;
    if let Ok(file) = std::fs::File::options().write(true).open(path) {
        let _ = file.set_modified(SystemTime::now());
    }
    Some(bytes)
}

/// Write a copy: a new file beside it, then a rename, readable by the user alone.
fn write_copy(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write as _;
    let folder = path.parent().unwrap_or(Path::new("."));
    std::fs::create_dir_all(folder)?;
    let mut temporary = path.as_os_str().to_owned();
    temporary.push(format!(".{}.part", uuid::Uuid::new_v4().simple()));
    let temporary = PathBuf::from(temporary);
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let written = (|| {
        let mut file = options.open(&temporary)?;
        file.write_all(bytes)?;
        file.flush()?;
        drop(file);
        std::fs::rename(&temporary, path)
    })();
    if written.is_err() {
        let _ = std::fs::remove_file(&temporary);
    }
    written
}

/// Best effort: copies not used for [`KEEP_FOR`] go, and so does a key's folder left empty. What
/// cannot be removed now is tried again next time.
pub fn remove_old(root: &Path, now: SystemTime) {
    let Ok(keys) = std::fs::read_dir(root) else {
        return;
    };
    for key in keys.flatten() {
        if !key.file_type().is_ok_and(|kind| kind.is_dir()) {
            continue;
        }
        let Ok(files) = std::fs::read_dir(key.path()) else {
            continue;
        };
        for file in files.flatten() {
            let old = file
                .metadata()
                .and_then(|metadata| metadata.modified())
                .ok()
                .and_then(|modified| now.duration_since(modified).ok())
                .is_some_and(|age| age > KEEP_FOR);
            if old && file.file_type().is_ok_and(|kind| kind.is_file()) {
                let _ = std::fs::remove_file(file.path());
            }
        }
        // Only an empty folder is removed.
        let _ = std::fs::remove_dir(key.path());
    }
}

/// The attachments in the order they are looked at: the ones the description and comments show
/// inline first, in the order they appear, then the rest as Jira lists them.
pub fn in_order(issue: &Value) -> Vec<Value> {
    let mut attachments = jira::attachments(issue);
    let inline = jira::inline_names(issue);
    let place = |attachment: &Value| {
        let name = attachment["filename"].as_str().unwrap_or("");
        inline
            .iter()
            .position(|known| known == name)
            .unwrap_or(inline.len())
    };
    // A stable sort: the ones not shown inline keep Jira's order.
    attachments.sort_by_key(place);
    attachments
}

fn size_of(attachment: &Value) -> Option<u64> {
    attachment["size"].as_u64()
}

/// Copy an issue's attachments (or find the copies made before) and decide what the first
/// message carries. A failure of one attachment is that attachment's reason, never the whole
/// answer's.
pub async fn collect(server: &Server, issue: &Value, key: &str, root: &Path) -> Vec<Item> {
    let attachments = in_order(issue);
    let mut items = Vec::new();
    let mut copied = 0usize;
    let mut image_bytes = 0usize;
    let mut images = 0usize;
    let mut files: Vec<Value> = Vec::new();
    for (at, attachment) in attachments.into_iter().enumerate() {
        let mut item = Item {
            attachment,
            path: None,
            attach: None,
            reason: None,
            image: None,
        };
        if at >= MAX_ATTACHMENTS {
            item.reason = Some(format!(
                "not copied: only the first {MAX_ATTACHMENTS} attachments are; it is on the issue's page"
            ));
            items.push(item);
            continue;
        }
        let Some(path) = copy_path(root, key, &item.attachment) else {
            item.reason = Some("not copied: Jira gave it no id".into());
            items.push(item);
            continue;
        };
        let size = size_of(&item.attachment);
        let too_large = size.is_some_and(|size| size > MAX_FILE_BYTES as u64);
        let over_total = copied + size.unwrap_or(0) as usize > MAX_TOTAL_BYTES;
        if too_large || over_total {
            item.reason = Some(format!(
                "not copied: larger than {} MiB; it is on the issue's page",
                if too_large {
                    MAX_FILE_BYTES
                } else {
                    MAX_TOTAL_BYTES
                } / (1024 * 1024)
            ));
            items.push(item);
            continue;
        }
        let bytes = match existing(&path, size) {
            Some(bytes) => bytes,
            None => match jira::attachment_file(server, &item.attachment, MAX_FILE_BYTES).await {
                Ok(download) => {
                    if let Err(error) = write_copy(&path, &download.bytes) {
                        item.reason = Some(format!("not copied: {error}"));
                        items.push(item);
                        continue;
                    }
                    download.bytes
                }
                Err(error) => {
                    item.reason = Some(format!("could not be downloaded: {error}"));
                    items.push(item);
                    continue;
                }
            },
        };
        copied += bytes.len();
        item.path = Some(path.clone());
        if let Some(mime) = image_mime(&bytes) {
            if images == MAX_IMAGES {
                item.reason = Some(format!(
                    "a picture not shown with the message: it carries at most {MAX_IMAGES}"
                ));
            } else if bytes.len() > MAX_IMAGE_BYTES || image_bytes + bytes.len() > MAX_IMAGE_TOTAL {
                item.reason = Some("a picture too large to be shown with the message".into());
            } else {
                images += 1;
                image_bytes += bytes.len();
                item.attach = Some(Attach::Image(mime));
                item.image = Some(bytes);
            }
            items.push(item);
            continue;
        }
        if files.len() == MAX_TEXT_FILES {
            item.reason = Some(format!(
                "not read with the message: it carries at most {MAX_TEXT_FILES} files"
            ));
            items.push(item);
            continue;
        }
        // Read as the built-in agent reads an attached file, together with the ones taken
        // before, so the message as a whole is one it takes.
        let candidate = json!({"type":"file","absolutePath":path.to_string_lossy()});
        let mut set = files.clone();
        set.push(candidate.clone());
        let read = tokio::time::timeout(
            READ_TIME,
            tokio::task::spawn_blocking(move || crate::native::validate_attachments(&set)),
        )
        .await;
        match read {
            Ok(Ok(Ok(()))) => {
                files.push(candidate);
                item.attach = Some(Attach::File);
            }
            Ok(Ok(Err(_))) => {
                item.reason =
                    Some("not text the message can carry (a binary file, or too long)".into());
            }
            _ => item.reason = Some("took too long to read as text".into()),
        }
        items.push(item);
    }
    let root = root.to_owned();
    let _ = tokio::task::spawn_blocking(move || remove_old(&root, SystemTime::now())).await;
    items
}

/// The lines the model reads about the attachments: what each is and how the agent gets it.
pub fn brief(items: &[Item], shown: bool) -> String {
    if items.is_empty() {
        return String::new();
    }
    let mut lines = vec!["\nAttachments:".to_owned()];
    let mut picture = 0;
    for item in items {
        let mime = item.attachment["mimeType"]
            .as_str()
            .unwrap_or("unknown type");
        let what = match item.attach {
            Some(Attach::Image(_)) => {
                picture += 1;
                if shown {
                    format!("a picture given to the agent with the message; it is picture {picture} after this text")
                } else {
                    "a picture given to the agent with the message".to_owned()
                }
            }
            Some(Attach::File) => "given to the agent with the message as text it reads".to_owned(),
            None => format!(
                "{}{}",
                item.reason
                    .as_deref()
                    .unwrap_or("not given with the message"),
                if item.path.is_some() {
                    "; the agent finds the file by its path"
                } else {
                    ""
                }
            ),
        };
        lines.push(format!("- {} ({mime}): {what}", item.name()));
    }
    lines.join("\n") + "\n"
}

/// The end of the first message, written by the app, not the model: the issue, the branch and
/// where each copied attachment is.
pub fn footer(base: &str, key: &str, branch: Option<&str>, items: &[Item]) -> String {
    let mut out = format!(
        "---\nJira: {key} · {}/browse/{key}\n",
        base.trim_end_matches('/')
    );
    if let Some(branch) = branch {
        out.push_str(&format!("Branch: {branch}\n"));
    }
    let copied: Vec<String> = items
        .iter()
        .filter_map(|item| {
            let path = item.path.as_ref()?;
            Some(format!("- {}: {}", item.name(), path.display()))
        })
        .collect();
    if !copied.is_empty() {
        out.push_str(&format!(
            "Attachments, copied to this computer:\n{}\n",
            copied.join("\n")
        ));
    }
    let missing: Vec<String> = items
        .iter()
        .filter(|item| item.path.is_none())
        .map(|item| {
            format!(
                "- {}: {}",
                item.name(),
                item.reason.as_deref().unwrap_or("not copied")
            )
        })
        .collect();
    if !missing.is_empty() {
        out.push_str(&format!(
            "Attachments not copied:\n{}\n",
            missing.join("\n")
        ));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_is_known_by_its_first_bytes() {
        assert_eq!(image_mime(b"\x89PNG\r\n\x1a\nrest"), Some("image/png"));
        assert_eq!(image_mime(&[0xff, 0xd8, 0xff, 0xe0]), Some("image/jpeg"));
        assert_eq!(image_mime(b"GIF89a.."), Some("image/gif"));
        assert_eq!(image_mime(b"RIFF\0\0\0\0WEBPVP8 "), Some("image/webp"));
        assert_eq!(
            image_mime(b"BM......"),
            None,
            "a bitmap the agent does not take"
        );
        assert_eq!(image_mime(b"plain text"), None);
    }

    #[test]
    fn a_name_from_the_server_names_one_file_in_one_folder() {
        assert_eq!(safe_name("ekran görüntüsü.png"), "ekran görüntüsü.png");
        assert_eq!(safe_name("../../etc/passwd"), "passwd");
        assert_eq!(safe_name("C:\\x\\a:b?.txt"), "a_b_.txt");
        assert_eq!(safe_name("..."), "file");
        assert_eq!(safe_name("name. "), "name");
        assert_eq!(safe_name(&"x".repeat(300)).len(), 120);
        let root = Path::new("/data");
        let path = copy_path(root, "PRJ-1", &json!({"id":"10001","filename":"a/b.png"})).unwrap();
        assert_eq!(path, root.join("PRJ-1").join("10001-b.png"));
        assert!(copy_path(root, "PRJ-1", &json!({"id":"../1","filename":"a"})).is_none());
        assert!(copy_path(root, "PRJ-1", &json!({"filename":"a"})).is_none());
    }

    #[test]
    fn the_pictures_the_issue_shows_come_first() {
        let issue = json!({"fields":{
        "description":"Hata burada! Bakın: !second.png|thumbnail! ve !first.png!",
        "comment":{"comments":[{"body":"Bir de !third.png!"}]},
        "attachment":[
            {"id":"1","filename":"other.txt"},
            {"id":"2","filename":"first.png"},
            {"id":"3","filename":"third.png"},
            {"id":"4","filename":"second.png"},
            {"id":"5","filename":"last.log"}
        ]}});
        let names: Vec<String> = in_order(&issue)
            .iter()
            .map(|a| a["filename"].as_str().unwrap().to_owned())
            .collect();
        assert_eq!(
            names,
            [
                "second.png",
                "first.png",
                "third.png",
                "other.txt",
                "last.log"
            ]
        );
    }

    #[test]
    fn only_copies_past_their_time_go_and_an_empty_folder_with_them() {
        let dir = tempfile::tempdir().unwrap();
        let kept = dir.path().join("PRJ-1").join("1-a.txt");
        write_copy(&kept, b"a").unwrap();
        remove_old(dir.path(), SystemTime::now());
        assert!(kept.exists());
        remove_old(
            dir.path(),
            SystemTime::now() + KEEP_FOR + Duration::from_secs(60),
        );
        assert!(!kept.exists());
        assert!(!dir.path().join("PRJ-1").exists());
    }

    #[test]
    fn a_copy_of_the_right_size_is_used_again() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("1-a.txt");
        write_copy(&path, b"abc").unwrap();
        assert_eq!(existing(&path, Some(3)).as_deref(), Some(&b"abc"[..]));
        assert!(
            existing(&path, Some(4)).is_none(),
            "another size is downloaded again"
        );
        assert!(
            existing(&path, None).is_none(),
            "an unknown size is downloaded again"
        );
    }
}
