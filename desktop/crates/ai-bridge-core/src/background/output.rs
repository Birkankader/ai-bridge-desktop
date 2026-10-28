//! A background task's output file: where it may be, and its last 200,000 characters.
//!
//! Ports `backend/src/core/features/loadBackgroundTaskOutput.ts` with its two test files
//! (`loadBackgroundTaskOutput.test.ts`, `loadBackgroundTaskOutput.bounded-read.test.ts`).
//!
//! A plain Bash task writes its log directly under the tmp root (issue #347). A backgrounded
//! Agent or Task advertises a path under the tmp root that is really a link to its own JSONL
//! transcript under the Claude config directory's `projects/.../subagents/` (issue #383). So a real
//! output path may legitimately resolve under either root, and nothing else is readable: the path
//! is issued by the app but round-trips through the window, so it is checked again here.

use super::BackgroundRoots;
use crate::search::fs::{at_or_inside, real_path};
use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

/// How much of a long-running task's log is returned in one shot, in characters (UTF-16 units).
pub const MAX_CHARS: usize = 200_000;

/// UTF-8 needs at most three bytes per UTF-16 unit. One extra character proves truncation and
/// three more bytes cover a partial leading code point. Disk reads stay bounded even for
/// multi-gigabyte logs.
pub const MAX_BYTES: u64 = (MAX_CHARS as u64 + 1) * 3 + 3;

/// `BackgroundTaskOutput`
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BackgroundTaskOutput {
    pub text: String,
    pub truncated: bool,
}

impl BackgroundTaskOutput {
    fn empty() -> Self {
        Self {
            text: String::new(),
            truncated: false,
        }
    }
}

/// The real path of a task's output file, when it exists and is under the tmp root or under the
/// Claude projects directory; `None` for a file that is not written yet, or that is somewhere
/// else.
pub fn resolve_background_task_output(
    roots: &BackgroundRoots,
    output_file: &Path,
) -> Option<PathBuf> {
    if output_file.as_os_str().is_empty() {
        return None;
    }
    let tmp_root = real_path(&roots.tmp_base).ok()?;
    let projects_root = real_path(&roots.projects_dir()).ok();
    // Not written yet (the task just started) is not an error, there is just nothing to show.
    let real = real_path(output_file).ok()?;
    let under_tmp = at_or_inside(&tmp_root, &real);
    let under_projects = projects_root
        .as_deref()
        .is_some_and(|root| at_or_inside(root, &real));
    (under_tmp || under_projects).then_some(real)
}

/// The last [`MAX_CHARS`] UTF-16 units of `text`. A cut that would land inside a surrogate pair
/// drops the whole pair: a half of a character cannot be carried in a Rust string, and a lone
/// surrogate would only reach the window as a replacement character.
pub(crate) fn tail(text: &str) -> &str {
    let units: usize = text.chars().map(char::len_utf16).sum();
    if units <= MAX_CHARS {
        return text;
    }
    let skip = units - MAX_CHARS;
    let mut seen = 0;
    for (index, c) in text.char_indices() {
        if seen >= skip {
            return &text[index..];
        }
        seen += c.len_utf16();
    }
    ""
}

/// The last [`MAX_BYTES`] bytes of a file of `size` bytes, read in as many reads as it takes.
/// A log the task truncates while it is read just ends early.
pub(crate) fn read_tail<R: Read + Seek>(reader: &mut R, size: u64) -> io::Result<(Vec<u8>, u64)> {
    let length = size.min(MAX_BYTES);
    let start = size - length;
    reader.seek(SeekFrom::Start(start))?;
    let mut buffer = vec![0u8; length as usize];
    let mut filled = 0;
    while filled < buffer.len() {
        let read = reader.read(&mut buffer[filled..])?;
        if read == 0 {
            break;
        }
        filled += read;
    }
    buffer.truncate(filled);
    Ok((buffer, start))
}

fn output_of(bytes: &[u8], start: u64) -> BackgroundTaskOutput {
    let text = String::from_utf8_lossy(bytes);
    let kept = tail(&text);
    BackgroundTaskOutput {
        truncated: start > 0 || kept.len() < text.len(),
        text: kept.to_owned(),
    }
}

/// Read a task's raw output file. Anything unreadable is an empty output, not an error.
pub fn load_background_task_output(
    roots: &BackgroundRoots,
    output_file: &Path,
) -> BackgroundTaskOutput {
    let Some(real) = resolve_background_task_output(roots, output_file) else {
        return BackgroundTaskOutput::empty();
    };
    let read = File::open(&real).and_then(|mut file| {
        let size = file.metadata()?.len();
        read_tail(&mut file, size)
    });
    match read {
        Ok((bytes, start)) => output_of(&bytes, start),
        Err(_) => BackgroundTaskOutput::empty(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Fixture {
        _tmp_dir: tempfile::TempDir,
        _config_dir: tempfile::TempDir,
        tmp: PathBuf,
        config: PathBuf,
        roots: BackgroundRoots,
    }

    /// A tmp root with a `tasks` folder, and a separate Claude config directory with `projects`.
    fn fixture() -> Fixture {
        let tmp_dir = tempfile::tempdir().unwrap();
        let config_dir = tempfile::tempdir().unwrap();
        let tmp = real_path(tmp_dir.path()).unwrap();
        let config = real_path(config_dir.path()).unwrap();
        std::fs::create_dir_all(tmp.join("tasks")).unwrap();
        std::fs::create_dir_all(config.join("projects")).unwrap();
        let roots = BackgroundRoots::new(&tmp, &config);
        Fixture {
            _tmp_dir: tmp_dir,
            _config_dir: config_dir,
            tmp,
            config,
            roots,
        }
    }

    fn load(f: &Fixture, file: &Path) -> BackgroundTaskOutput {
        load_background_task_output(&f.roots, file)
    }

    #[test]
    fn reads_the_output_file_content_when_it_is_under_the_tmp_root() {
        let f = fixture();
        let file = f.tmp.join("tasks").join("b1.output");
        std::fs::write(
            &file,
            "count: 1
count: 2
[exited with code 0]
",
        )
        .unwrap();
        assert_eq!(
            load(&f, &file),
            BackgroundTaskOutput {
                text: "count: 1
count: 2
[exited with code 0]
"
                .into(),
                truncated: false
            }
        );
    }

    #[test]
    fn returns_empty_when_the_file_does_not_exist_yet() {
        let f = fixture();
        assert_eq!(
            load(&f, &f.tmp.join("tasks").join("missing.output")),
            BackgroundTaskOutput::empty()
        );
    }

    #[test]
    fn returns_empty_for_an_empty_output_file_name() {
        let f = fixture();
        assert_eq!(load(&f, Path::new("")), BackgroundTaskOutput::empty());
    }

    #[test]
    fn rejects_an_output_file_outside_the_tmp_root() {
        let f = fixture();
        let outside = tempfile::tempdir().unwrap();
        let secret = outside.path().join("secret.output");
        std::fs::write(&secret, "top secret").unwrap();
        assert_eq!(load(&f, &secret), BackgroundTaskOutput::empty());
        assert_eq!(resolve_background_task_output(&f.roots, &secret), None);
    }

    #[test]
    fn rejects_a_path_that_climbs_out_of_the_tmp_root() {
        let f = fixture();
        let sibling = tempfile::tempdir_in(f.tmp.parent().unwrap()).unwrap();
        std::fs::write(sibling.path().join("secret.output"), "top secret").unwrap();
        let sneaky = f
            .tmp
            .join("tasks")
            .join("..")
            .join("..")
            .join(sibling.path().file_name().unwrap())
            .join("secret.output");
        assert!(sneaky.exists());
        assert_eq!(load(&f, &sneaky), BackgroundTaskOutput::empty());
    }

    /// The path a backgrounded agent advertises: a link under the tmp root to its transcript.
    fn advertise(real: &Path, tasks: &Path) -> Option<PathBuf> {
        let link = tasks.join("a1.output");
        if symlink_file(real, &link).is_ok() {
            return Some(link);
        }
        // Creating a file link needs privileges on Windows. A directory junction needs none, but
        // cannot point at a file, so link the transcript's directory: the path still reaches the
        // projects root only through a link.
        #[cfg(windows)]
        {
            let linked_dir = tasks.join("subagents-link");
            if junction(real.parent()?, &linked_dir).is_ok() {
                return Some(linked_dir.join(real.file_name()?));
            }
        }
        None
    }

    #[cfg(unix)]
    fn symlink_file(target: &Path, link: &Path) -> io::Result<()> {
        std::os::unix::fs::symlink(target, link)
    }

    #[cfg(windows)]
    fn symlink_file(target: &Path, link: &Path) -> io::Result<()> {
        std::os::windows::fs::symlink_file(target, link)
    }

    /// A junction, made with the command every Windows has.
    #[cfg(windows)]
    fn junction(target: &Path, link: &Path) -> io::Result<()> {
        let status = std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(link)
            .arg(target)
            .stdout(std::process::Stdio::null())
            .status()?;
        status
            .success()
            .then_some(())
            .ok_or_else(|| io::Error::other("mklink failed"))
    }

    /// An advertised path that is really a link into the Claude projects directory (issue #383).
    #[test]
    fn follows_a_link_whose_target_is_under_the_projects_root() {
        let f = fixture();
        let transcripts = ["projects", "-private-tmp-demo", "sess1", "subagents"]
            .iter()
            .fold(f.config.clone(), |path, part| path.join(part));
        std::fs::create_dir_all(&transcripts).unwrap();
        let real = transcripts.join("agent-a1.jsonl");
        std::fs::write(
            &real,
            "{\"type\":\"user\",\"uuid\":\"u1\"}
",
        )
        .unwrap();

        let Some(output_file) = advertise(&real, &f.tmp.join("tasks")) else {
            eprintln!("skipped: this machine cannot create links");
            return;
        };
        assert_eq!(
            load(&f, &output_file),
            BackgroundTaskOutput {
                text: "{\"type\":\"user\",\"uuid\":\"u1\"}
"
                .into(),
                truncated: false
            }
        );
        // The same file without the link is readable too: it is under the projects root.
        assert!(resolve_background_task_output(&f.roots, &real).is_some());
    }

    #[test]
    fn truncates_and_flags_truncated_when_the_log_exceeds_the_cap_keeping_the_tail() {
        let f = fixture();
        let file = f.tmp.join("tasks").join("big.output");
        std::fs::write(&file, format!("{}TAIL_MARKER", "x".repeat(200_000))).unwrap();
        let output = load(&f, &file);
        assert!(output.truncated);
        assert!(output.text.ends_with("TAIL_MARKER"));
        assert_eq!(output.text.chars().count(), 200_000);
    }

    // 2-byte, 3-byte (BMP) and 4-byte (surrogate pair) UTF-8 characters.
    #[test]
    fn preserves_the_exact_unicode_tail_across_the_byte_window() {
        for character in ["ş", "€", "😀"] {
            let f = fixture();
            let file = f.tmp.join("unicode.output");
            let text = format!("{}\nTAIL", character.repeat(650_003));
            std::fs::write(&file, &text).unwrap();
            let output = load(&f, &file);
            assert!(output.truncated, "{character}");
            // The last 200,000 UTF-16 units. For the astral character that cut falls inside a
            // pair, and the half pair is dropped (JavaScript kept a lone surrogate).
            let expected = tail(&text);
            assert_eq!(output.text, expected, "{character}");
            let units: usize = output.text.chars().map(char::len_utf16).sum();
            assert!((199_999..=200_000).contains(&units), "{character}: {units}");
            assert!(output.text.ends_with("\nTAIL"));
        }
    }

    #[test]
    fn does_not_mistake_multibyte_content_at_the_character_limit_for_truncation() {
        let f = fixture();
        let file = f.tmp.join("limit.output");
        let text = "€".repeat(200_000); // 3 bytes per character in UTF-8
        std::fs::write(&file, &text).unwrap();
        assert_eq!(
            load(&f, &file),
            BackgroundTaskOutput {
                text,
                truncated: false
            }
        );
    }

    #[test]
    fn tail_cuts_on_a_character_boundary_by_utf16_length() {
        assert_eq!(tail("short"), "short");
        let text = format!("😀{}", "a".repeat(MAX_CHARS - 1));
        // One unit too many, and the cut falls inside the emoji: the whole emoji goes.
        assert_eq!(tail(&text), "a".repeat(MAX_CHARS - 1));
        let exact = format!("{}{}", "😀", "a".repeat(MAX_CHARS - 2));
        assert_eq!(tail(&exact), exact);
    }

    /// A log of any size, without the bytes: `x` everywhere and `TAIL` at the very end.
    struct FakeLog {
        size: u64,
        position: u64,
        bytes_read: u64,
        reads: usize,
        short_reads: bool,
    }

    impl FakeLog {
        fn new(size: u64, short_reads: bool) -> Self {
            Self {
                size,
                position: 0,
                bytes_read: 0,
                reads: 0,
                short_reads,
            }
        }
    }

    impl Read for FakeLog {
        fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
            let remaining = self.size.saturating_sub(self.position) as usize;
            let mut count = buffer.len().min(remaining);
            if self.short_reads {
                count = count.min(16_384);
            }
            for (offset, byte) in buffer[..count].iter_mut().enumerate() {
                let at = self.position + offset as u64;
                *byte = if at >= self.size - 4 {
                    b"TAIL"[(at - (self.size - 4)) as usize]
                } else {
                    b'x'
                };
            }
            self.position += count as u64;
            self.bytes_read += count as u64;
            self.reads += 1;
            Ok(count)
        }
    }

    impl Seek for FakeLog {
        fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
            match to {
                SeekFrom::Start(at) => self.position = at,
                _ => unreachable!("only absolute seeks"),
            }
            Ok(self.position)
        }
    }

    #[test]
    fn reads_less_than_601_kb_from_a_huge_log() {
        for size in [8 * 1024 * 1024u64, 1024 * 1024 * 1024] {
            let mut log = FakeLog::new(size, false);
            let (bytes, start) = read_tail(&mut log, size).unwrap();
            let output = output_of(&bytes, start);
            assert_eq!(output.text, format!("{}TAIL", "x".repeat(199_996)));
            assert!(output.truncated);
            assert!(log.bytes_read < 601_000, "{}", log.bytes_read);
        }
    }

    #[test]
    fn completes_partial_reads_without_including_unread_buffer_bytes() {
        let mut log = FakeLog::new(8 * 1024 * 1024, true);
        let (bytes, start) = read_tail(&mut log, 8 * 1024 * 1024).unwrap();
        let output = output_of(&bytes, start);
        assert_eq!(output.text, format!("{}TAIL", "x".repeat(199_996)));
        assert!(log.bytes_read < 601_000);
        assert!(log.reads > 1);
    }

    #[test]
    fn a_log_that_shrinks_while_it_is_read_just_ends_early() {
        struct Shrinking(u64);
        impl Read for Shrinking {
            fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
                let count = buffer.len().min(self.0 as usize);
                buffer[..count].fill(b'y');
                self.0 -= count as u64;
                Ok(count)
            }
        }
        impl Seek for Shrinking {
            fn seek(&mut self, _: SeekFrom) -> io::Result<u64> {
                Ok(0)
            }
        }
        let (bytes, _) = read_tail(&mut Shrinking(10), 1_000_000).unwrap();
        assert_eq!(bytes, vec![b'y'; 10]);
    }
}
