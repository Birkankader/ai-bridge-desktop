//! The office's music box (docs/desktop/OFFICE.md, "The music box"): a list of songs, coins bought
//! with tokens, and the songs people put on, which play one after another for the whole office.
//!
//! This server needs no internet and plays nothing. A song is only a YouTube video's id with how long
//! it lasts (`songs.json`, compiled in, until the admin keeps a list of their own, `songs.rs`); every app plays the video itself, from when a play started
//! on this server's clock, so everyone hears the same moment.

use serde::{Deserialize, Serialize};

use crate::foosball::FoosballView;
use crate::protocol::{MusicCoin, MusicPlay, PROTOCOL};
use crate::state::{Refusal, ShopView, State};

const SONGS: &str = include_str!("songs.json");

/// The most songs waiting or playing at once, everyone's together.
pub const MUSIC_QUEUE: usize = 6;
/// The most songs one person may have waiting or playing at once.
pub const MUSIC_QUEUE_EACH: usize = 2;
/// Quiet before every song, so each app has its player open when the song starts.
pub const MUSIC_GAP_MS: u64 = 3_000;

/// One song of the box.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Song {
    pub id: String,
    pub title: String,
    pub artist: String,
    /// The id of the YouTube video that is the song: the end of its link.
    pub video: String,
    pub seconds: u64,
}

/// The box as `songs.json` has it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SongBook {
    /// Tokens for one coin; one coin plays one song, or one game of foosball (`foosball.rs`).
    pub coin_price: u64,
    pub songs: Vec<Song>,
}

impl SongBook {
    /// The compiled-in box. A file that does not parse is caught by this crate's tests; were it to
    /// reach a build, the box is empty rather than the server down.
    pub fn built_in() -> SongBook {
        serde_json::from_str(SONGS).unwrap_or_default()
    }
}

/// A song someone put on: everything about it follows from when it starts and how long it lasts.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Play {
    /// Its own id, never given again.
    pub id: u64,
    pub song: String,
    /// Who put it on, the person id the room uses.
    pub by: String,
    /// When it starts, milliseconds since the Unix epoch: soon after it was put on, or after the song
    /// before it.
    pub start: u64,
    /// How long it lasts, copied from the box when it was put on.
    pub seconds: u64,
}

impl Play {
    pub fn end(&self) -> u64 {
        self.start.saturating_add(self.seconds.saturating_mul(1000))
    }

    /// Whether it is still to be heard at `now`: waiting or playing.
    pub fn unfinished(&self, now: u64) -> bool {
        self.end() > now
    }
}

/// The box as a caller sees it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MusicView {
    pub coin_price: u64,
    /// What a coin costs without the campaign that makes it cheaper now; absent while none does.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub coin_was: Option<u64>,
    /// The caller's own coins.
    pub coins: u32,
    pub songs: Vec<Song>,
    /// The song that plays and the ones waiting, in the order they play.
    pub plays: Vec<Play>,
}

/// The answer to `POST /v1/music/coin` and `/v1/music/play`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct MusicAnswer {
    pub protocol: u64,
    pub shop: ShopView,
    /// Absent while the admin turned the box off: a coin is sold for the foosball table alone then.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub music: Option<MusicView>,
    /// The foosball table, which takes the same coins; absent while the admin closed it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub foosball: Option<FoosballView>,
}

impl State {
    /// Sells the caller one coin for their tokens, while the box or the foosball table takes one.
    pub fn buy_coin(&mut self, buy: &MusicCoin) -> Result<(), Refusal> {
        match self.may_use_music(&buy.user, &buy.install) {
            Err(Refusal::MusicOff) if self.foosball.rules.on => {}
            answer => answer?,
        }
        let (price, _) = self.coin_price();
        let wallet = self
            .wallets
            .get_mut(&buy.user)
            .filter(|wallet| wallet.balance() >= price)
            .ok_or(Refusal::NotEnough)?;
        wallet.coins = wallet.coins.checked_add(1).ok_or(Refusal::TooMany)?;
        wallet.spent = wallet.spent.saturating_add(price);
        self.changes += 1;
        self.note_spent(&buy.user, price);
        Ok(())
    }

    /// Puts a song on for one of the caller's coins and returns it. It starts at once, or after the
    /// last song waiting. A refusal takes no coin.
    pub fn play_song(&mut self, play: &MusicPlay, now: u64) -> Result<Play, Refusal> {
        self.forget_old_plays(now);
        self.may_use_music(&play.user, &play.install)?;
        let seconds = self
            .songs()
            .iter()
            .find(|song| song.id == play.song)
            .map(|song| song.seconds)
            .ok_or(Refusal::UnknownSong)?;
        if self.plays.iter().any(|kept| kept.song == play.song) {
            return Err(Refusal::SongWaiting);
        }
        if self.plays.len() >= MUSIC_QUEUE {
            return Err(Refusal::MusicFull);
        }
        let theirs = self.plays.iter().filter(|kept| kept.by == play.user);
        if theirs.count() >= MUSIC_QUEUE_EACH {
            return Err(Refusal::TooManySongs);
        }
        let wallet = self
            .wallets
            .get_mut(&play.user)
            .filter(|wallet| wallet.coins > 0)
            .ok_or(Refusal::NoCoin)?;
        wallet.coins -= 1;
        let after = self.plays.iter().map(Play::end).fold(now, u64::max);
        let id = self.next_play.max(1);
        self.next_play = id.saturating_add(1);
        let put_on = Play {
            id,
            song: play.song.clone(),
            by: play.user.clone(),
            start: after.saturating_add(MUSIC_GAP_MS),
            seconds,
        };
        self.plays.push(put_on.clone());
        self.changes += 1;
        Ok(put_on)
    }

    /// The box as `caller` sees it at `now`; `None` while the admin turned it off.
    pub fn music_for(&self, caller: &str, now: u64) -> Option<MusicView> {
        let (coin_price, coin_was) = self.coin_price();
        self.scene.music.then(|| MusicView {
            coin_price,
            coin_was,
            coins: self.wallets.get(caller).map_or(0, |wallet| wallet.coins),
            songs: self.songs().to_vec(),
            plays: self
                .plays
                .iter()
                .filter(|play| play.unfinished(now))
                .cloned()
                .collect(),
        })
    }

    /// The answer to a coin or a song of `caller`.
    pub fn music_answer(&mut self, caller: &str, now: u64) -> MusicAnswer {
        MusicAnswer {
            protocol: PROTOCOL,
            shop: self.shop_for(caller),
            music: self.music_for(caller, now),
            foosball: self.foosball_for(caller, now),
        }
    }

    /// Drops the songs that ended by `now`: nothing shows or counts them any more, so the change
    /// count is left alone.
    pub fn forget_old_plays(&mut self, now: u64) {
        self.plays.retain(|play| play.unfinished(now));
    }

    /// Takes every song off the box, for when the admin turns it off. The coin of a song that had not
    /// started goes back to the one who put it on.
    pub(crate) fn stop_music(&mut self, now: u64) {
        let gone = std::mem::take(&mut self.plays);
        self.give_coins_back(gone, now);
    }

    /// Takes the songs off that the admin took out of the box, their coins given back as in
    /// [`State::stop_music`], and moves the ones that waited behind them forward.
    pub(crate) fn drop_plays_not_in_the_box(&mut self, now: u64) {
        let (kept, gone): (Vec<Play>, Vec<Play>) = std::mem::take(&mut self.plays)
            .into_iter()
            .partition(|play| self.songs().iter().any(|song| song.id == play.song));
        self.plays = kept;
        if gone.is_empty() {
            return;
        }
        self.give_coins_back(gone, now);
        let mut after = now;
        for play in &mut self.plays {
            if play.start > now {
                play.start = play.start.min(after.saturating_add(MUSIC_GAP_MS));
            }
            after = after.max(play.end());
        }
    }

    fn give_coins_back(&mut self, gone: Vec<Play>, now: u64) {
        for play in gone {
            if play.start <= now {
                continue;
            }
            if let Some(wallet) = self.wallets.get_mut(&play.by) {
                wallet.coins = wallet.coins.saturating_add(1);
            }
        }
    }

    fn may_use_music(&self, user: &str, install: &str) -> Result<(), Refusal> {
        if !self.knows(user, install) {
            return Err(Refusal::UnknownInstall);
        }
        if self.is_banned(user) {
            return Err(Refusal::Banned);
        }
        if self.is_muted(user) {
            return Err(Refusal::Muted);
        }
        if !self.scene.music {
            return Err(Refusal::MusicOff);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::foosball::Rules;
    use crate::protocol;
    use crate::scene::Scene;
    use crate::state::Wallet;
    use serde_json::json;
    use std::collections::BTreeSet;

    const T0: u64 = 1_765_190_000_000;

    fn coin(user: &str) -> MusicCoin {
        MusicCoin {
            user: user.into(),
            install: "i1".into(),
        }
    }

    fn put(user: &str, song: &str) -> MusicPlay {
        MusicPlay {
            user: user.into(),
            install: "i1".into(),
            song: song.into(),
        }
    }

    /// `a`, `b`, `c` and `d` in the room, each with tokens for five coins.
    fn office() -> State {
        let mut state = State::default();
        let price = state.catalog().music().coin_price;
        for user in ["a", "b", "c", "d"] {
            let body = json!({
                "protocol": 1, "user": user, "name": user, "install": "i1", "state": "idle", "usage": {}
            });
            let presence = protocol::parse_presence(body.to_string().as_bytes()).unwrap();
            state.presence(&presence, T0, jiff::civil::date(2026, 12, 8));
            state.wallets.insert(
                user.into(),
                Wallet {
                    granted: price * 5,
                    ..Wallet::default()
                },
            );
        }
        state
    }

    fn songs(state: &State) -> Vec<String> {
        let songs = &state.catalog().music().songs;
        songs.iter().map(|song| song.id.clone()).collect()
    }

    #[test]
    fn the_compiled_in_songs_are_whole() {
        let book: SongBook = serde_json::from_str(SONGS).expect("songs.json parses");
        assert!(book.coin_price > 0);
        assert!(book.songs.len() > MUSIC_QUEUE, "more songs than can wait");
        let mut ids = BTreeSet::new();
        let mut videos = BTreeSet::new();
        for song in &book.songs {
            assert!(ids.insert(&song.id), "{} is listed twice", song.id);
            assert!(videos.insert(&song.video), "{} is another's", song.id);
            // As the request's check takes an id, or the song could never be asked for.
            let body = json!({ "protocol": 1, "user": "a", "install": "i1", "song": song.id });
            assert!(protocol::parse_music_play(body.to_string().as_bytes()).is_ok());
            assert!(!song.title.trim().is_empty() && !song.artist.trim().is_empty());
            // As the app checks it before it opens a player.
            assert!(
                song.video.len() == 11
                    && song
                        .video
                        .chars()
                        .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_'),
                "{}: {} is no video id",
                song.id,
                song.video
            );
            assert!((30..=900).contains(&song.seconds), "{}", song.id);
        }
    }

    #[test]
    fn a_coin_costs_tokens_and_a_song_costs_a_coin() {
        let mut state = office();
        let price = state.catalog().music().coin_price;
        let song = songs(&state)[0].clone();
        assert_eq!(state.play_song(&put("a", &song), T0), Err(Refusal::NoCoin));

        state.buy_coin(&coin("a")).unwrap();
        let view = state.music_for("a", T0).unwrap();
        assert_eq!((view.coins, view.coin_price), (1, price));
        assert_eq!(state.shop_for("a").wallet.balance, price * 4);
        assert_eq!(state.music_for("b", T0).unwrap().coins, 0, "one's own");

        let play = state.play_song(&put("a", &song), T0).unwrap();
        assert_eq!(play.start, T0 + MUSIC_GAP_MS);
        assert_eq!(state.music_for("a", T0).unwrap().coins, 0);
        assert_eq!(state.music_for("b", T0).unwrap().plays, [play.clone()]);
        assert_eq!(state.shop_for("a").wallet.balance, price * 4, "once only");
        // Over, it is gone for everyone and can be put on again.
        assert!(state.music_for("b", play.end()).unwrap().plays.is_empty());

        for _ in 0..4 {
            state.buy_coin(&coin("a")).unwrap();
        }
        assert_eq!(state.buy_coin(&coin("a")), Err(Refusal::NotEnough));
        assert_eq!(state.music_for("a", T0).unwrap().coins, 4);
        let again = state.play_song(&put("a", &song), play.end()).unwrap();
        assert!(again.id > play.id);
    }

    #[test]
    fn songs_play_one_after_another_and_the_box_has_limits() {
        let mut state = office();
        for user in ["a", "b", "c", "d"] {
            for _ in 0..4 {
                state.buy_coin(&coin(user)).unwrap();
            }
        }
        let list = songs(&state);
        let first = state.play_song(&put("a", &list[0]), T0).unwrap();
        let second = state.play_song(&put("a", &list[1]), T0 + 5).unwrap();
        assert_eq!(second.start, first.end() + MUSIC_GAP_MS);
        let refused = |state: &mut State, user: &str, song: &str| {
            let before = state.wallet(user).unwrap().coins;
            let refusal = state.play_song(&put(user, song), T0 + 9).unwrap_err();
            assert_eq!(state.wallet(user).unwrap().coins, before, "no coin taken");
            refusal
        };
        assert_eq!(refused(&mut state, "a", &list[2]), Refusal::TooManySongs);
        assert_eq!(refused(&mut state, "b", &list[1]), Refusal::SongWaiting);
        assert_eq!(refused(&mut state, "b", "no.song"), Refusal::UnknownSong);
        for (user, at) in [("b", 2), ("b", 3), ("c", 4), ("c", 5)] {
            state.play_song(&put(user, &list[at]), T0 + 9).unwrap();
        }
        assert_eq!(refused(&mut state, "d", &list[6]), Refusal::MusicFull);
        let plays = state.music_for("d", T0 + 9).unwrap().plays;
        assert_eq!(plays.len(), MUSIC_QUEUE);
        assert!(plays.windows(2).all(|two| two[0].end() < two[1].start));
        // The first one over, there is room for one more, at the end.
        let next = state.play_song(&put("d", &list[6]), first.end()).unwrap();
        assert_eq!(next.start, plays[5].end() + MUSIC_GAP_MS);
    }

    #[test]
    fn only_someone_in_the_room_with_a_voice_uses_the_box() {
        let mut state = office();
        let song = songs(&state)[0].clone();
        state.buy_coin(&coin("a")).unwrap();
        assert_eq!(state.buy_coin(&coin("z")), Err(Refusal::UnknownInstall));
        state.standings.entry("a".into()).or_default().muted = true;
        assert_eq!(state.play_song(&put("a", &song), T0), Err(Refusal::Muted));
        state.standings.entry("a".into()).or_default().banned = true;
        assert_eq!(state.buy_coin(&coin("a")), Err(Refusal::Banned));
        assert_eq!(state.wallet("a").unwrap().coins, 1);
    }

    #[test]
    fn turned_off_the_box_goes_quiet_and_songs_not_heard_give_their_coin_back() {
        let mut state = office();
        let list = songs(&state);
        for user in ["a", "b"] {
            state.buy_coin(&coin(user)).unwrap();
        }
        let first = state.play_song(&put("a", &list[0]), T0).unwrap();
        state.play_song(&put("b", &list[1]), T0).unwrap();
        let off = Scene {
            music: false,
            ..state.scene().clone()
        };
        state.set_scene(off, first.start + 1_000);
        assert_eq!(state.music_for("a", first.start), None);
        assert_eq!(state.wallet("a").unwrap().coins, 0, "it was playing");
        assert_eq!(state.wallet("b").unwrap().coins, 1);
        // A coin is sold for the foosball table alone, and not at all once that is closed too.
        state.buy_coin(&coin("a")).unwrap();
        let closed = Rules {
            on: false,
            ..Rules::default()
        };
        state.set_foosball(closed, first.start + 1_000);
        assert_eq!(state.buy_coin(&coin("a")), Err(Refusal::MusicOff));
        let on = Scene {
            music: true,
            ..state.scene().clone()
        };
        state.set_scene(on, first.start + 2_000);
        let view = state.music_for("a", first.start + 2_000).unwrap();
        assert!(view.plays.is_empty(), "nothing starts again on its own");
    }

    #[test]
    fn coins_and_songs_outlive_a_restart() {
        let mut state = office();
        let song = songs(&state)[0].clone();
        state.buy_coin(&coin("a")).unwrap();
        state.buy_coin(&coin("a")).unwrap();
        let play = state.play_song(&put("a", &song), T0).unwrap();
        let mut read = State::from_file(&state.to_file()).unwrap();
        assert_eq!(read.music_for("a", T0), state.music_for("a", T0));
        assert_eq!(read.wallet("a").unwrap().coins, 1);
        let next = read.play_song(&put("a", &song), play.end()).unwrap();
        assert!(next.id > play.id, "an id is never given twice");
        // A file from before the box has it on, empty, and nobody with a coin.
        let old = State::from_file(br#"{"schemaVersion":1,"wallets":{"a":{"earned":5}}}"#).unwrap();
        let view = old.music_for("a", T0).unwrap();
        assert_eq!((view.coins, view.plays.len()), (0, 0));
    }
}
