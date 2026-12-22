//! The music box's list of songs as the office's admin keeps it (docs/desktop/OFFICE.md, "The songs of
//! the box"). Until the admin changes something the box has the songs compiled in (`songs.json`), so a
//! newer server may bring new ones; from the first change on the list is the admin's own, kept in
//! `office.json`, until they put the compiled-in one back.
//!
//! This server has no internet, so it cannot ask YouTube for anything: the admin types a song's name,
//! artist and length beside its link.

use std::collections::BTreeSet;

use crate::music::Song;
use crate::state::State;

/// The most songs the box holds: every client gets the whole list with each presence answer.
pub const MAX_SONGS: usize = 100;
/// The most characters of a song's title, and of its artist.
pub const MAX_SONG_TEXT: usize = 80;
/// The shortest and the longest song, in seconds.
pub const SONG_SECONDS: std::ops::RangeInclusive<u64> = 10..=1_800;

/// A song as the admin's form gives it, checked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SongForm {
    pub video: String,
    pub title: String,
    pub artist: String,
    pub seconds: u64,
}

impl SongForm {
    /// Reads the form's four fields; the error is for the admin, in the page's Turkish.
    pub fn read(
        link: &str,
        title: &str,
        artist: &str,
        length: &str,
    ) -> Result<SongForm, &'static str> {
        let video = video_of(link).ok_or(
            "Bağlantı bir YouTube videosunun adresi olmalı: https://www.youtube.com/watch?v=… ya da https://youtu.be/… gibi.",
        )?;
        let title = one_line(title).ok_or("Şarkının adı 1 ile 80 karakter arasında olmalı.")?;
        let artist = one_line(artist).ok_or("Sanatçının adı 1 ile 80 karakter arasında olmalı.")?;
        let seconds = seconds_of(length).ok_or(
            "Süre dakika:saniye olarak yazılmalı, örneğin 3:45; en az 0:10, en çok 30:00 olabilir.",
        )?;
        Ok(SongForm {
            video,
            title,
            artist,
            seconds,
        })
    }
}

/// Whether `text` looks like a YouTube video's id, as every app checks it too.
fn is_video(text: &str) -> bool {
    text.len() == 11
        && text
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

/// The id of the video a YouTube address leads to; an id alone is taken as well.
pub fn video_of(link: &str) -> Option<String> {
    let link = link.trim();
    if is_video(link) {
        return Some(link.to_owned());
    }
    let rest = link
        .strip_prefix("https://")
        .or_else(|| link.strip_prefix("http://"))
        .unwrap_or(link);
    let rest = rest.split('#').next().unwrap_or_default();
    let (address, query) = rest.split_once('?').unwrap_or((rest, ""));
    let mut parts = address.split('/');
    let host = parts.next().unwrap_or_default().to_ascii_lowercase();
    let first = parts.next().unwrap_or_default();
    let video = match host.as_str() {
        "youtu.be" | "www.youtu.be" => first,
        "youtube.com"
        | "www.youtube.com"
        | "m.youtube.com"
        | "music.youtube.com"
        | "www.youtube-nocookie.com" => match first {
            "watch" => query.split('&').find_map(|pair| pair.strip_prefix("v="))?,
            "embed" | "shorts" | "live" | "v" => parts.next().unwrap_or_default(),
            _ => return None,
        },
        _ => return None,
    };
    is_video(video).then(|| video.to_owned())
}

/// `text` as one line of 1 to [`MAX_SONG_TEXT`] characters without control characters.
fn one_line(text: &str) -> Option<String> {
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let fits = (1..=MAX_SONG_TEXT).contains(&text.chars().count());
    (fits && !text.chars().any(char::is_control)).then_some(text)
}

/// The seconds of a length as a clock shows it, `3:45`, when a song can last that long.
fn seconds_of(length: &str) -> Option<u64> {
    let (minutes, seconds) = length.trim().split_once([':', '.'])?;
    let number = |text: &str| {
        let digits = (1..=2).contains(&text.len()) && text.bytes().all(|b| b.is_ascii_digit());
        digits.then(|| text.parse::<u64>().ok()).flatten()
    };
    let seconds = number(seconds).filter(|n| seconds.len() == 2 && *n < 60)?;
    let whole = number(minutes)? * 60 + seconds;
    SONG_SECONDS.contains(&whole).then_some(whole)
}

/// A length as [`seconds_of`] reads it back.
pub fn length_text(seconds: u64) -> String {
    format!("{}:{:02}", seconds / 60, seconds % 60)
}

/// The id of a song the admin added: the video's, spelled so that a request may carry it
/// (`protocol::parse_music_play` takes lower-case letters, digits and dots only).
fn id_for(video: &str) -> String {
    let hex: String = video.bytes().map(|byte| format!("{byte:02x}")).collect();
    format!("yt.{hex}")
}

/// A list from `office.json` without what cannot be a song of the box, so a file edited by hand never
/// sends the apps one they cannot play. No song is there twice.
pub(crate) fn checked(songs: Vec<Song>) -> Vec<Song> {
    let mut ids = BTreeSet::new();
    let mut videos = BTreeSet::new();
    let mut kept: Vec<Song> = songs
        .into_iter()
        .filter(|song| {
            let id = !song.id.is_empty()
                && song.id.len() <= 48
                && song
                    .id
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'.');
            id && is_video(&song.video)
                && one_line(&song.title).as_ref() == Some(&song.title)
                && one_line(&song.artist).as_ref() == Some(&song.artist)
                && SONG_SECONDS.contains(&song.seconds)
                && ids.insert(song.id.clone())
                && videos.insert(song.video.clone())
        })
        .collect();
    kept.truncate(MAX_SONGS);
    kept
}

impl State {
    /// The songs in the box: the admin's own list, or the compiled-in one while there is none.
    pub fn songs(&self) -> &[Song] {
        self.songs
            .as_deref()
            .unwrap_or(&self.catalog().music().songs)
    }

    /// Whether the admin changed the list, so it no longer follows the compiled-in one.
    pub fn songs_changed(&self) -> bool {
        self.songs.is_some()
    }

    /// Puts a song in the box, at the end of the list, and says so (`true`). One whose video is in the
    /// box already gets the new name, artist and length instead and keeps its place (`false`); a play
    /// of it lasts as long as it did. The error is for the admin, in the page's Turkish.
    pub fn save_song(&mut self, form: SongForm, now: u64) -> Result<bool, &'static str> {
        let mut songs = self.songs().to_vec();
        let what = format!("{} · {}", form.artist, form.title);
        let known = songs.iter_mut().find(|song| song.video == form.video);
        let added = known.is_none();
        if let Some(song) = known {
            song.title = form.title;
            song.artist = form.artist;
            song.seconds = form.seconds;
        } else if songs.len() >= MAX_SONGS {
            return Err("Kutuda en çok 100 şarkı olabilir. Önce birini silin.");
        } else {
            songs.push(Song {
                id: id_for(&form.video),
                title: form.title,
                artist: form.artist,
                video: form.video,
                seconds: form.seconds,
            });
        }
        if songs != self.songs() {
            self.songs = Some(songs);
            let verb = if added { "eklendi" } else { "değişti" };
            self.note_act("", format!("Müzik kutusunda şarkı {verb}: {what}."), now);
        }
        Ok(added)
    }

    /// Takes a song out of the box and returns it. Playing, it stops for everyone; waiting, its coin
    /// goes back.
    pub fn remove_song(&mut self, id: &str, now: u64) -> Option<Song> {
        let mut songs = self.songs().to_vec();
        let at = songs.iter().position(|song| song.id == id)?;
        let gone = songs.remove(at);
        self.songs = Some(songs);
        self.drop_plays_not_in_the_box(now);
        let what = format!("{} · {}", gone.artist, gone.title);
        self.note_act("", format!("Müzik kutusundan şarkı silindi: {what}."), now);
        Some(gone)
    }

    /// Puts the compiled-in list back in place of the admin's; what is not on it stops as when removed.
    pub fn reset_songs(&mut self, now: u64) {
        if self.songs.take().is_none() {
            return;
        }
        self.drop_plays_not_in_the_box(now);
        self.note_act("", "Müzik kutusu standart listeye döndü.".to_owned(), now);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::music::{Play, MUSIC_GAP_MS};
    use crate::protocol;
    use crate::state::Wallet;
    use serde_json::json;

    const T0: u64 = 1_765_190_000_000;

    fn form(video: &str, title: &str) -> SongForm {
        SongForm::read(video, title, "Ada", "3:20").unwrap()
    }

    #[test]
    fn a_link_in_any_of_youtubes_spellings_names_its_video() {
        for link in [
            "dQw4w9WgXcQ",
            " https://www.youtube.com/watch?v=dQw4w9WgXcQ ",
            "https://www.youtube.com/watch?list=PL1&v=dQw4w9WgXcQ&t=42s",
            "http://m.youtube.com/watch?v=dQw4w9WgXcQ#x",
            "https://music.youtube.com/watch?v=dQw4w9WgXcQ&si=abc",
            "https://youtu.be/dQw4w9WgXcQ?si=abc",
            "youtu.be/dQw4w9WgXcQ",
            "https://www.youtube.com/shorts/dQw4w9WgXcQ",
            "https://www.youtube.com/embed/dQw4w9WgXcQ?rel=0",
        ] {
            assert_eq!(video_of(link).as_deref(), Some("dQw4w9WgXcQ"), "{link}");
        }
        for link in [
            "",
            "https://example.com/watch?v=dQw4w9WgXcQ",
            "https://youtube.com.example.com/watch?v=dQw4w9WgXcQ",
            "https://www.youtube.com/playlist?list=PL1",
            "https://www.youtube.com/watch?v=short",
            "https://www.youtube.com/watch?v=dQw4w9WgXc<",
        ] {
            assert_eq!(video_of(link), None, "{link}");
        }
    }

    #[test]
    fn a_length_is_minutes_and_seconds() {
        assert_eq!(seconds_of("3:45"), Some(225));
        assert_eq!(seconds_of(" 03.05 "), Some(185));
        assert_eq!(seconds_of("30:00"), Some(1_800));
        for bad in [
            "", "225", "3:5", "3:60", "0:09", "30:01", "-1:20", "a:10", "1:02:03",
        ] {
            assert_eq!(seconds_of(bad), None, "{bad}");
        }
        assert_eq!(length_text(185), "3:05");
    }

    #[test]
    fn a_form_says_what_is_wrong_with_it() {
        let ok = SongForm::read("dQw4w9WgXcQ", "  Bir \n şarkı ", "Ada", "3:20").unwrap();
        assert_eq!(ok.title, "Bir şarkı");
        let long = "a".repeat(MAX_SONG_TEXT + 1);
        for (link, title, artist, length, word) in [
            ("x", "a", "b", "3:20", "Bağlantı"),
            ("dQw4w9WgXcQ", " ", "b", "3:20", "Şarkının"),
            ("dQw4w9WgXcQ", "a", long.as_str(), "3:20", "Sanatçının"),
            ("dQw4w9WgXcQ", "a", "b", "3", "Süre"),
        ] {
            let why = SongForm::read(link, title, artist, length).unwrap_err();
            assert!(why.starts_with(word), "{why}");
        }
    }

    #[test]
    fn the_admins_list_is_theirs_until_the_standard_one_is_put_back() {
        let mut state = State::default();
        let standard = state.songs().to_vec();
        assert!(!state.songs_changed());
        assert_eq!(state.save_song(form("newSong_-01", "Yeni"), T0), Ok(true));
        assert!(state.songs_changed());
        let added = state.songs().last().unwrap().clone();
        assert_eq!(state.songs().len(), standard.len() + 1);
        // An app can ask for it by its id.
        let body = json!({ "protocol": 1, "user": "a", "install": "i1", "song": added.id });
        assert!(protocol::parse_music_play(body.to_string().as_bytes()).is_ok());

        // The same video again changes it where it stands; a compiled-in one too, keeping its id.
        assert_eq!(state.save_song(form("newSong_-01", "Başka"), T0), Ok(false));
        assert_eq!(
            state.save_song(form(&standard[0].video, "Ad"), T0),
            Ok(false)
        );
        assert_eq!(state.songs().len(), standard.len() + 1);
        assert_eq!(state.songs().last().unwrap().title, "Başka");
        assert_eq!(state.songs()[0].id, standard[0].id);
        assert_eq!(state.songs()[0].title, "Ad");
        let changes = state.changes();
        assert_eq!(state.save_song(form("newSong_-01", "Başka"), T0), Ok(false));
        assert_eq!(state.changes(), changes, "nothing new, nothing noted");

        assert_eq!(state.remove_song(&standard[1].id, T0).unwrap(), standard[1]);
        assert_eq!(state.remove_song(&standard[1].id, T0), None);
        let read = State::from_file(&state.to_file()).unwrap();
        assert_eq!(read.songs(), state.songs(), "kept over a restart");

        state.reset_songs(T0);
        assert!(!state.songs_changed());
        assert_eq!(state.songs(), standard);
        let text: serde_json::Value = serde_json::from_slice(&state.to_file()).unwrap();
        assert!(text.get("songs").is_none(), "follows the build again");
    }

    #[test]
    fn the_box_holds_only_so_many_and_may_be_empty() {
        let mut state = State::default();
        let ids: Vec<String> = state.songs().iter().map(|song| song.id.clone()).collect();
        for id in ids {
            state.remove_song(&id, T0).unwrap();
        }
        assert!(state.songs().is_empty());
        assert!(State::from_file(&state.to_file())
            .unwrap()
            .songs()
            .is_empty());
        for n in 0..MAX_SONGS {
            let video = format!("video{n:06}");
            assert_eq!(state.save_song(form(&video, "a"), T0), Ok(true));
        }
        assert!(state.save_song(form("dQw4w9WgXcQ", "a"), T0).is_err());
        assert_eq!(state.save_song(form("video000003", "b"), T0), Ok(false));
    }

    #[test]
    fn a_song_taken_out_stops_and_the_ones_after_it_come_forward() {
        let mut state = State::default();
        let songs = state.songs().to_vec();
        let play = |id: u64, by: &str, start: u64| Play {
            id,
            song: songs[id as usize].id.clone(),
            by: by.into(),
            start,
            seconds: 100,
        };
        for user in ["a", "b", "c"] {
            state.wallets.insert(user.into(), Wallet::default());
        }
        let coins = |state: &State, user: &str| state.wallet(user).unwrap().coins;
        let (one, two, three) = (T0, T0 + 103_000, T0 + 206_000);
        state.plays = vec![play(0, "a", one), play(1, "b", two), play(2, "c", three)];

        // The waiting one: its coin goes back and the last takes its place.
        state.remove_song(&songs[1].id, T0 + 10_000).unwrap();
        assert_eq!(coins(&state, "b"), 1);
        let left: Vec<(u64, u64)> = state.plays.iter().map(|p| (p.id, p.start)).collect();
        assert_eq!(left, [(0, one), (2, two)]);

        // The one that plays: heard already, so its coin is spent; the next starts after the gap.
        state.remove_song(&songs[0].id, T0 + 20_000).unwrap();
        assert_eq!((coins(&state, "a"), coins(&state, "c")), (0, 0));
        assert_eq!(state.plays[0].start, T0 + 20_000 + MUSIC_GAP_MS);

        // One nobody put on changes nothing of what plays.
        let before = state.plays.clone();
        state.remove_song(&songs[5].id, T0 + 60_000).unwrap();
        assert_eq!(state.plays, before);
    }

    #[test]
    fn a_file_edited_by_hand_gives_only_songs_an_app_can_play() {
        let song = |id: &str, video: &str, seconds: u64| json!({ "id": id, "title": "a", "artist": "b", "video": video, "seconds": seconds });
        let file = json!({ "schemaVersion": 1, "songs": [
            song("ok", "dQw4w9WgXcQ", 60), song("ok", "dQw4w9WgXcX", 60), song("same.video", "dQw4w9WgXcQ", 60),
            song("Bad Id", "dQw4w9WgXcY", 60), song("bad.video", "https://x", 60), song("endless", "dQw4w9WgXcZ", 99_999),
        ] });
        let state = State::from_file(file.to_string().as_bytes()).unwrap();
        let ids: Vec<&str> = state.songs().iter().map(|song| song.id.as_str()).collect();
        assert_eq!(ids, ["ok"]);
    }
}
