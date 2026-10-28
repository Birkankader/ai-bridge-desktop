//! The operating system's own sounds, for the notification sound setting.
//!
//! Ports `backend/src/system-sounds/{scanner,player}.ts` and their tests. The scanner lists the
//! sound files the OS ships, once per run (the result is cached), keyed by file name without the
//! extension; the player plays one of them by that id. A sound id is only ever resolved against
//! that scan, so the webview cannot make the app play a path of its choosing.
//!
//! | OS | Folders | Files | Played by |
//! |---|---|---|---|
//! | macOS | `/System/Library/Sounds`, `/Library/Sounds`, `~/Library/Sounds` (all merged) | `.aiff` | `afplay` |
//! | Windows | `%SystemRoot%\Media` (`C:\Windows\Media`) | `.wav` | `PlaySoundW` of winmm, in this process |
//! | Linux | the first non-empty of `/usr/share/sounds/freedesktop/stereo`, `.../alsa`, `.../sounds-events` | `.oga`, `.ogg`, `.wav` | `paplay`, else `aplay` |
//!
//! # Differences from Node
//!
//! * On Windows the sound is played by the native `PlaySoundW`, not by a PowerShell child that
//!   built a `Media.SoundPlayer`. There is no shell, so the "unsafe character in the path" guard
//!   of the PowerShell script has nothing to protect.
//! * `%SystemRoot%` is honoured where Node hard-coded `C:\Windows`.
//! * Ids are sorted case-insensitively. `localeCompare` is locale-aware; this is the same order
//!   for the plain names the OS ships.

use async_trait::async_trait;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

/// A sound the OS ships. The path never leaves the backend: the webview gets `id` and `label`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SystemSound {
    pub id: String,
    pub label: String,
    pub path: PathBuf,
}

/// Where to look and what to accept on one platform.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScanConfig {
    pub directories: Vec<PathBuf>,
    /// Lowercase, with the dot.
    pub extensions: Vec<&'static str>,
    /// Use only the first directory that yields at least one matching file; otherwise merge all.
    pub first_non_empty: bool,
}

/// `getPlatformConfig`
pub fn platform_config(
    os: super::detect::Os,
    home: Option<&Path>,
    system_root: Option<&str>,
) -> ScanConfig {
    use super::detect::Os;
    match os {
        Os::Mac => ScanConfig {
            directories: vec![
                PathBuf::from("/System/Library/Sounds"),
                PathBuf::from("/Library/Sounds"),
                home.map_or_else(
                    || PathBuf::from("Library/Sounds"),
                    |h| h.join("Library").join("Sounds"),
                ),
            ],
            extensions: vec![".aiff"],
            first_non_empty: false,
        },
        Os::Windows => ScanConfig {
            directories: vec![PathBuf::from(format!(
                "{}\\Media",
                system_root
                    .filter(|r| !r.is_empty())
                    .unwrap_or("C:\\Windows")
            ))],
            extensions: vec![".wav"],
            first_non_empty: false,
        },
        Os::Linux => ScanConfig {
            directories: vec![
                PathBuf::from("/usr/share/sounds/freedesktop/stereo"),
                PathBuf::from("/usr/share/sounds/alsa"),
                PathBuf::from("/usr/share/sounds/sounds-events"),
            ],
            extensions: vec![".oga", ".ogg", ".wav"],
            first_non_empty: true,
        },
    }
}

/// `readDirSafe`: the names in `dir`, none when it cannot be read.
fn read_dir_safe(dir: &Path) -> Vec<String> {
    std::fs::read_dir(dir)
        .map(|entries| {
            entries
                .flatten()
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .collect()
        })
        .unwrap_or_default()
}

/// `buildSounds`: the matching files of one directory, skipping ids already taken.
fn build_sounds(
    files: &[String],
    dir: &Path,
    extensions: &[&str],
    seen: &mut std::collections::HashSet<String>,
) -> Vec<SystemSound> {
    let mut sounds = Vec::new();
    for file in files {
        let path = Path::new(file);
        let Some(extension) = path
            .extension()
            .map(|e| format!(".{}", e.to_string_lossy().to_lowercase()))
        else {
            continue;
        };
        if !extensions.contains(&extension.as_str()) {
            continue;
        }
        let Some(id) = path.file_stem().map(|s| s.to_string_lossy().into_owned()) else {
            continue;
        };
        if !seen.insert(id.clone()) {
            continue;
        }
        sounds.push(SystemSound {
            label: id.clone(),
            id,
            path: dir.join(file),
        });
    }
    sounds
}

/// Case-insensitive, then lowercase before uppercase (ICU's order for ids that differ in case
/// only), then bytes.
fn compare_ids(a: &str, b: &str) -> std::cmp::Ordering {
    a.to_lowercase()
        .cmp(&b.to_lowercase())
        .then_with(|| b.cmp(a))
}

/// `scanSystemSounds` for one configuration, without the cache.
pub fn scan(config: &ScanConfig) -> Vec<SystemSound> {
    let mut seen = std::collections::HashSet::new();
    let mut results = Vec::new();
    for dir in &config.directories {
        let files = read_dir_safe(dir);
        if files.is_empty() {
            continue;
        }
        let sounds = build_sounds(&files, dir, &config.extensions, &mut seen);
        if sounds.is_empty() {
            continue;
        }
        results.extend(sounds);
        if config.first_non_empty {
            break;
        }
    }
    results.sort_by(|a, b| compare_ids(&a.id, &b.id));
    results
}

/// Plays one sound file. Injectable so tests make no noise.
#[async_trait]
pub trait SoundPlayer: Send + Sync {
    /// Start playing `sound`; return once it has started, not once it has ended. The error text is
    /// what the webview shows.
    async fn play(&self, sound: &SystemSound) -> Result<(), String>;
}

/// The scanned sounds, cached, and the player.
pub struct SystemSounds {
    config: Mutex<Option<ScanConfig>>,
    player: Mutex<Arc<dyn SoundPlayer>>,
    cache: Mutex<Option<Arc<Vec<SystemSound>>>>,
}

impl SystemSounds {
    /// This machine's sounds, played natively.
    pub fn native() -> Self {
        use super::detect::Os;
        let os = Os::current();
        let home = dirs::home_dir();
        let root = std::env::var("SystemRoot").ok();
        Self {
            config: Mutex::new(Some(platform_config(os, home.as_deref(), root.as_deref()))),
            player: Mutex::new(Arc::new(NativePlayer)),
            cache: Mutex::new(None),
        }
    }

    /// An explicit configuration (`None` is a platform with no sounds) and player.
    pub fn new(config: Option<ScanConfig>, player: Arc<dyn SoundPlayer>) -> Self {
        Self {
            config: Mutex::new(config),
            player: Mutex::new(player),
            cache: Mutex::new(None),
        }
    }

    /// Replace the player (tests make no noise).
    pub fn set_player(&self, player: Arc<dyn SoundPlayer>) {
        *self.player.lock().unwrap_or_else(|p| p.into_inner()) = player;
    }

    /// Replace what is scanned (and forget the cached scan): the handler tests list a temp folder
    /// instead of the machine's own sounds.
    #[cfg(test)]
    pub(crate) fn set_config(&self, config: Option<ScanConfig>) {
        *self.config.lock().unwrap_or_else(|p| p.into_inner()) = config;
        self.clear_cache();
    }

    /// `scanSystemSounds`: scanned once, then the cached list.
    pub async fn list(&self) -> Result<Arc<Vec<SystemSound>>, String> {
        if let Some(cached) = self.cache.lock().unwrap_or_else(|p| p.into_inner()).clone() {
            return Ok(cached);
        }
        let config = self
            .config
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clone();
        let sounds =
            tokio::task::spawn_blocking(move || config.as_ref().map(scan).unwrap_or_default())
                .await
                .map_err(|e| e.to_string())?;
        let sounds = Arc::new(sounds);
        *self.cache.lock().unwrap_or_else(|p| p.into_inner()) = Some(Arc::clone(&sounds));
        Ok(sounds)
    }

    /// `clearScanCache`
    pub fn clear_cache(&self) {
        *self.cache.lock().unwrap_or_else(|p| p.into_inner()) = None;
    }

    /// `playSystemSound`: play the scanned sound with this id.
    pub async fn play(&self, sound_id: &str) -> Result<(), String> {
        let sounds = self.list().await?;
        let sound = sounds
            .iter()
            .find(|s| s.id == sound_id)
            .ok_or_else(|| format!("Unknown sound id: {sound_id}"))?;
        let player = self
            .player
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clone();
        player.play(sound).await
    }
}

/// Plays on this machine.
pub struct NativePlayer;

#[async_trait]
impl SoundPlayer for NativePlayer {
    async fn play(&self, sound: &SystemSound) -> Result<(), String> {
        // A sound that is played in the background cannot report a missing file (`PlaySoundW` with
        // `SND_ASYNC` answers success for one), so the file is checked first.
        if tokio::fs::metadata(&sound.path).await.is_err() {
            return Err(format!("Sound file not found: {}", sound.path.display()));
        }
        play_native(sound).await
    }
}

#[cfg(windows)]
async fn play_native(sound: &SystemSound) -> Result<(), String> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Media::Audio::{PlaySoundW, SND_ASYNC, SND_FILENAME, SND_NODEFAULT};

    let wide: Vec<u16> = sound
        .path
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    // SAFETY: `wide` is NUL-terminated and lives for the call. With SND_ASYNC | SND_FILENAME the
    // string is read before PlaySoundW returns control; winmm plays on its own thread.
    let played = unsafe {
        PlaySoundW(
            wide.as_ptr(),
            std::ptr::null_mut(),
            SND_FILENAME | SND_ASYNC | SND_NODEFAULT,
        )
    };
    if played == 0 {
        return Err(format!("Could not play {}", sound.path.display()));
    }
    Ok(())
}

#[cfg(target_os = "macos")]
async fn play_native(sound: &SystemSound) -> Result<(), String> {
    use super::launch::Launcher;
    super::launch::OsLauncher
        .launch(super::launch::Launch::new(
            "afplay",
            vec![sound.path.to_string_lossy().into_owned()],
        ))
        .await
        .map_err(|e| e.0)
}

#[cfg(not(any(windows, target_os = "macos")))]
async fn play_native(sound: &SystemSound) -> Result<(), String> {
    use super::launch::{Launch, Launcher, OsLauncher};
    let path = sound.path.to_string_lossy().into_owned();
    match OsLauncher
        .launch(Launch::new("paplay", vec![path.clone()]))
        .await
    {
        Ok(()) => Ok(()),
        // paplay is not installed: try ALSA's player. Any other failure is reported.
        Err(error) if error.0.ends_with(": not found") => OsLauncher
            .launch(Launch::new("aplay", vec![path]))
            .await
            .map_err(|e| e.0),
        Err(error) => Err(error.0),
    }
}

#[cfg(test)]
mod tests {
    use super::super::detect::Os;
    use super::*;

    fn touch(dir: &Path, names: &[&str]) {
        std::fs::create_dir_all(dir).unwrap();
        for name in names {
            std::fs::write(dir.join(name), b"").unwrap();
        }
    }

    fn config(dirs: &[&Path], extensions: &[&'static str], first_non_empty: bool) -> ScanConfig {
        ScanConfig {
            directories: dirs.iter().map(|d| d.to_path_buf()).collect(),
            extensions: extensions.to_vec(),
            first_non_empty,
        }
    }

    fn ids(sounds: &[SystemSound]) -> Vec<&str> {
        sounds.iter().map(|s| s.id.as_str()).collect()
    }

    // -- the platform tables -----------------------------------------------------------------

    #[test]
    fn macos_scans_three_folders_for_aiff_and_merges_them() {
        let config = platform_config(Os::Mac, Some(Path::new("/Users/me")), None);
        assert_eq!(
            config.directories[0],
            PathBuf::from("/System/Library/Sounds")
        );
        assert_eq!(config.directories[1], PathBuf::from("/Library/Sounds"));
        assert_eq!(
            config.directories[2],
            Path::new("/Users/me").join("Library").join("Sounds")
        );
        assert_eq!(config.extensions, vec![".aiff"]);
        assert!(!config.first_non_empty);
    }

    #[test]
    fn windows_scans_the_media_folder_of_the_system_root_for_wav() {
        let config = platform_config(Os::Windows, None, None);
        assert_eq!(
            config.directories,
            vec![PathBuf::from("C:\\Windows\\Media")]
        );
        assert_eq!(config.extensions, vec![".wav"]);
        let config = platform_config(Os::Windows, None, Some("D:\\Win"));
        assert_eq!(config.directories, vec![PathBuf::from("D:\\Win\\Media")]);
        let config = platform_config(Os::Windows, None, Some(""));
        assert_eq!(
            config.directories,
            vec![PathBuf::from("C:\\Windows\\Media")]
        );
    }

    #[test]
    fn linux_uses_the_first_non_empty_of_three_folders() {
        let config = platform_config(Os::Linux, None, None);
        assert_eq!(
            config.directories,
            vec![
                PathBuf::from("/usr/share/sounds/freedesktop/stereo"),
                PathBuf::from("/usr/share/sounds/alsa"),
                PathBuf::from("/usr/share/sounds/sounds-events"),
            ]
        );
        assert_eq!(config.extensions, vec![".oga", ".ogg", ".wav"]);
        assert!(config.first_non_empty);
    }

    // -- the scanner (scanner.test.ts) ----------------------------------------------------------

    #[test]
    fn scans_every_directory_and_merges_the_results() {
        let root = tempfile::tempdir().unwrap();
        let (system, library, user) = (
            root.path().join("system"),
            root.path().join("library"),
            root.path().join("user"),
        );
        touch(&system, &["Glass.aiff", "Ping.aiff"]);
        touch(&library, &["Custom.aiff"]);
        touch(&user, &["User.aiff"]);
        let sounds = scan(&config(&[&system, &library, &user], &[".aiff"], false));
        assert_eq!(ids(&sounds), vec!["Custom", "Glass", "Ping", "User"]);
        assert_eq!(
            sounds.iter().find(|s| s.id == "Glass").unwrap().path,
            system.join("Glass.aiff")
        );
        assert_eq!(
            sounds.iter().find(|s| s.id == "User").unwrap().path,
            user.join("User.aiff")
        );
    }

    #[test]
    fn filters_out_other_extensions() {
        let root = tempfile::tempdir().unwrap();
        touch(root.path(), &["Glass.aiff", "README.txt", "foo.wav"]);
        let sounds = scan(&config(&[root.path()], &[".aiff"], false));
        assert_eq!(ids(&sounds), vec!["Glass"]);
    }

    #[test]
    fn extensions_match_case_insensitively() {
        let root = tempfile::tempdir().unwrap();
        touch(root.path(), &["Tada.WAV", "Chime.Wav"]);
        let sounds = scan(&config(&[root.path()], &[".wav"], false));
        assert_eq!(ids(&sounds), vec!["Chime", "Tada"]);
    }

    #[test]
    fn deduplicates_by_id_first_occurrence_wins() {
        let root = tempfile::tempdir().unwrap();
        let (first, second) = (root.path().join("a"), root.path().join("b"));
        touch(&first, &["Glass.aiff"]);
        touch(&second, &["Glass.aiff"]);
        let sounds = scan(&config(&[&first, &second], &[".aiff"], false));
        assert_eq!(sounds.len(), 1);
        assert_eq!(sounds[0].path, first.join("Glass.aiff"));
    }

    #[test]
    fn skips_directories_that_cannot_be_read() {
        let root = tempfile::tempdir().unwrap();
        let present = root.path().join("present");
        touch(&present, &["Glass.aiff"]);
        let missing = root.path().join("missing");
        let sounds = scan(&config(&[&present, &missing], &[".aiff"], false));
        assert_eq!(ids(&sounds), vec!["Glass"]);
    }

    #[test]
    fn id_equals_label_and_the_path_is_the_folder_joined_with_the_file() {
        let root = tempfile::tempdir().unwrap();
        touch(root.path(), &["Tink.aiff"]);
        let sounds = scan(&config(&[root.path()], &[".aiff"], false));
        assert_eq!(
            sounds,
            vec![SystemSound {
                id: "Tink".into(),
                label: "Tink".into(),
                path: root.path().join("Tink.aiff"),
            }]
        );
    }

    #[test]
    fn linux_uses_the_first_non_empty_directory_only() {
        let root = tempfile::tempdir().unwrap();
        let (stereo, alsa) = (root.path().join("stereo"), root.path().join("alsa"));
        touch(&stereo, &["bell.oga", "message.oga"]);
        touch(&alsa, &["Front_Center.wav"]);
        let sounds = scan(&config(&[&stereo, &alsa], &[".oga", ".ogg", ".wav"], true));
        assert_eq!(ids(&sounds), vec!["bell", "message"]);
        assert_eq!(
            sounds.iter().map(|s| s.path.clone()).collect::<Vec<_>>(),
            vec![stereo.join("bell.oga"), stereo.join("message.oga")]
        );
    }

    #[test]
    fn linux_falls_back_when_the_first_directory_is_empty_or_has_no_match() {
        let root = tempfile::tempdir().unwrap();
        let (empty, readme, alsa) = (
            root.path().join("empty"),
            root.path().join("readme"),
            root.path().join("alsa"),
        );
        std::fs::create_dir_all(&empty).unwrap();
        touch(&readme, &["README.txt"]);
        touch(&alsa, &["Front_Center.wav"]);
        let exts = [".oga", ".ogg", ".wav"];
        assert_eq!(
            ids(&scan(&config(&[&empty, &alsa], &exts, true))),
            vec!["Front_Center"]
        );
        assert_eq!(
            ids(&scan(&config(&[&readme, &alsa], &exts, true))),
            vec!["Front_Center"]
        );
    }

    #[test]
    fn accepts_oga_ogg_and_wav() {
        let root = tempfile::tempdir().unwrap();
        touch(root.path(), &["a.oga", "b.ogg", "c.wav", "d.mp3"]);
        let sounds = scan(&config(&[root.path()], &[".oga", ".ogg", ".wav"], true));
        assert_eq!(ids(&sounds), vec!["a", "b", "c"]);
    }

    #[test]
    fn sorts_alphabetically_by_id_ignoring_case() {
        let root = tempfile::tempdir().unwrap();
        touch(
            root.path(),
            &["Zulu.aiff", "alpha.aiff", "Mike.aiff", "Alpha2.aiff"],
        );
        let sounds = scan(&config(&[root.path()], &[".aiff"], false));
        assert_eq!(ids(&sounds), vec!["alpha", "Alpha2", "Mike", "Zulu"]);
    }

    #[test]
    fn ids_that_differ_only_in_case_put_lowercase_first() {
        assert_eq!(compare_ids("a", "A"), std::cmp::Ordering::Less);
        assert_eq!(compare_ids("b", "A"), std::cmp::Ordering::Greater);
    }

    // -- the cache and the player -----------------------------------------------------------------

    #[derive(Default)]
    struct SilentPlayer {
        played: Mutex<Vec<String>>,
        failure: Mutex<Option<String>>,
    }

    #[async_trait]
    impl SoundPlayer for SilentPlayer {
        async fn play(&self, sound: &SystemSound) -> Result<(), String> {
            self.played.lock().unwrap().push(sound.id.clone());
            match self.failure.lock().unwrap().clone() {
                Some(error) => Err(error),
                None => Ok(()),
            }
        }
    }

    fn sounds_over(root: &Path, player: Arc<SilentPlayer>) -> SystemSounds {
        SystemSounds::new(Some(config(&[root], &[".aiff"], false)), player)
    }

    #[tokio::test]
    async fn caches_the_scan_until_it_is_cleared() {
        let root = tempfile::tempdir().unwrap();
        touch(root.path(), &["Glass.aiff"]);
        let sounds = sounds_over(root.path(), Arc::default());

        let first = sounds.list().await.unwrap();
        touch(root.path(), &["Ping.aiff"]);
        let second = sounds.list().await.unwrap();
        assert!(Arc::ptr_eq(&first, &second), "served from the cache");
        assert_eq!(ids(&second), vec!["Glass"]);

        sounds.clear_cache();
        let third = sounds.list().await.unwrap();
        assert_eq!(ids(&third), vec!["Glass", "Ping"]);
    }

    #[tokio::test]
    async fn a_platform_without_sounds_lists_none() {
        let sounds = SystemSounds::new(None, Arc::<SilentPlayer>::default());
        assert!(sounds.list().await.unwrap().is_empty());
    }

    #[tokio::test]
    async fn plays_a_scanned_sound_by_id() {
        let root = tempfile::tempdir().unwrap();
        touch(root.path(), &["Glass.aiff", "Ping.aiff"]);
        let player = Arc::new(SilentPlayer::default());
        let sounds = sounds_over(root.path(), player.clone());
        sounds.play("Ping").await.unwrap();
        assert_eq!(*player.played.lock().unwrap(), vec!["Ping"]);
    }

    #[tokio::test]
    async fn an_id_outside_the_scan_is_refused_without_playing() {
        let root = tempfile::tempdir().unwrap();
        touch(root.path(), &["Glass.aiff"]);
        let player = Arc::new(SilentPlayer::default());
        let sounds = sounds_over(root.path(), player.clone());
        let error = sounds.play("Nonexistent").await.unwrap_err();
        assert_eq!(error, "Unknown sound id: Nonexistent");
        // A path is not an id.
        assert!(sounds.play("../Glass").await.is_err());
        assert!(player.played.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn the_players_error_is_the_error_text() {
        let root = tempfile::tempdir().unwrap();
        touch(root.path(), &["Glass.aiff"]);
        let player = Arc::new(SilentPlayer::default());
        *player.failure.lock().unwrap() = Some("could not start afplay".into());
        let sounds = sounds_over(root.path(), player);
        assert_eq!(
            sounds.play("Glass").await.unwrap_err(),
            "could not start afplay"
        );
    }

    #[tokio::test]
    async fn the_player_can_be_replaced() {
        let root = tempfile::tempdir().unwrap();
        touch(root.path(), &["Glass.aiff"]);
        let first = Arc::new(SilentPlayer::default());
        let second = Arc::new(SilentPlayer::default());
        let sounds = sounds_over(root.path(), first.clone());
        sounds.set_player(second.clone());
        sounds.play("Glass").await.unwrap();
        assert!(first.played.lock().unwrap().is_empty());
        assert_eq!(second.played.lock().unwrap().len(), 1);
    }

    #[tokio::test]
    async fn the_native_player_refuses_a_file_that_is_gone_and_makes_no_sound() {
        let root = tempfile::tempdir().unwrap();
        let gone = SystemSound {
            id: "gone".into(),
            label: "gone".into(),
            path: root.path().join("gone.wav"),
        };
        let error = NativePlayer.play(&gone).await.unwrap_err();
        assert!(error.starts_with("Sound file not found"), "{error}");
    }

    #[test]
    fn native_sounds_are_configured_for_this_machine() {
        let sounds = SystemSounds::native();
        let config = sounds.config.lock().unwrap().clone().expect("a config");
        assert!(!config.directories.is_empty());
        if cfg!(windows) {
            assert_eq!(config.extensions, vec![".wav"]);
        }
    }
}
