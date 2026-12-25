//! The card: an answer the user reads on the screen instead of hearing it.

use super::*;

/// The most characters a card holds.
const MAX_CARD: usize = 12_000;
const MAX_TITLE: usize = 90;
/// An answer longer than this is read, not heard, also when the model did not think of a card.
const MAX_SPOKEN: usize = 320;
const CLOSED: &str = "The user closed the card. Do not write it again unless they ask.";

pub(super) struct Card {
    id: u64,
    title: String,
    text: String,
    /// The model is still writing it.
    writing: bool,
    /// Nothing was answered since: `yanıtı kopyala` means this one.
    latest: bool,
}

impl Card {
    pub(super) fn view(&self) -> Value {
        json!({ "id": self.id, "title": self.title, "text": self.text, "writing": self.writing })
    }
}

/// Markdown without its marks, for a program that would show them.
fn unmarked(text: &str) -> String {
    let line = |line: &str| {
        let body = line.trim_start();
        let indent = &line[..line.len() - body.len()];
        let heading = body.trim_start_matches('#');
        let body = match heading.len() < body.len() && heading.starts_with(' ') {
            true => heading.trim_start(),
            false => body,
        };
        let body = match body.strip_prefix("* ") {
            Some(item) => format!("- {item}"),
            None => body.to_owned(),
        };
        format!("{indent}{}", body.replace("**", "").replace('`', ""))
    };
    text.lines().map(line).collect::<Vec<_>>().join("\n")
}

/// The first sentence of a long answer, to be said aloud.
fn first_sentence(text: &str) -> String {
    let text = unmarked(text);
    let line = text.lines().map(str::trim).find(|line| !line.is_empty());
    let line = line.unwrap_or_default().trim_start_matches("- ");
    let end = line
        .match_indices(['.', '!', '?'])
        .map(|(at, mark)| at + mark.len())
        .find(|end| line[*end..].starts_with(' '));
    line[..end.unwrap_or(line.len())]
        .chars()
        .take(200)
        .collect()
}

impl Session {
    /// Puts what the model wrote on the card; `writing` while more of it comes. A finished card gives
    /// way to the next one.
    pub(in crate::voice_control) fn write_card(
        &self,
        step: &Value,
        writing: bool,
    ) -> Result<String, String> {
        let part = |key: &str, most: usize| {
            let text = step[key].as_str().unwrap_or_default().trim();
            text.chars().take(most).collect::<String>()
        };
        let (title, text) = (part("title", MAX_TITLE), part("text", MAX_CARD));
        if text.is_empty() {
            return Err("a card needs `text`: what it says.".into());
        }
        let opens = {
            let mut state = self.state();
            if state.card_shut {
                state.card_shut = writing;
                return Ok(CLOSED.into());
            }
            let goes_on = state.card.as_ref().is_some_and(|card| card.writing);
            if !goes_on {
                state.cards += 1;
            }
            if writing {
                state.phase = "acting";
                state.step = json!({ "do": "card" });
            }
            let opens = state.card.is_none();
            state.card = Some(Card {
                id: state.cards,
                title,
                text,
                writing,
                latest: true,
            });
            opens
        };
        if opens {
            self.outside.card_changed();
        }
        self.push();
        Ok("it is on the screen. Say no more about it than one short sentence.".into())
    }

    /// Nobody writes the card any more, however that ended.
    pub(super) fn settle_card(&self) {
        let mut state = self.state();
        state.card_shut = false;
        let open = state.card.as_mut().filter(|card| card.writing);
        if let Some(card) = open {
            card.writing = false;
            drop(state);
            self.push();
        }
    }

    /// An answer too long to be heard goes on a card, and only its start is said.
    pub(super) fn shortened(&self, answer: &str, command: &str) -> String {
        let lines = answer.lines().filter(|line| !line.trim().is_empty());
        if answer.chars().count() <= MAX_SPOKEN && lines.count() <= 3 {
            return answer.to_owned();
        }
        let card = json!({ "title": command, "text": answer });
        match self.write_card(&card, false) {
            Ok(_) => first_sentence(answer),
            Err(_) => answer.to_owned(),
        }
    }

    pub fn has_card(&self) -> bool {
        self.state().card.is_some()
    }

    /// Takes the card away; false when there was none.
    pub fn close_card(&self) -> bool {
        let Some(card) = ({ self.state().card.take() }) else {
            return false;
        };
        self.state().card_shut = card.writing;
        self.outside.card_changed();
        self.push();
        true
    }

    /// The card as plain words. `latest` leaves out one that was not the latest answer.
    pub(super) fn card_text(&self, latest: bool) -> Option<String> {
        let state = self.state();
        let card = state.card.as_ref().filter(|c| c.latest || !latest)?;
        let text = unmarked(&card.text);
        Some(match card.title.is_empty() {
            true => text,
            false => format!("{}\n\n{text}", card.title),
        })
    }

    /// Something else was answered since the card number `cards` was the newest.
    pub(super) fn answered_since(state: &mut State, cards: u64) {
        if state.cards == cards {
            if let Some(card) = &mut state.card {
                card.latest = false;
            }
        }
    }

    /// What the model is told of the card: the user may want it shorter, or in another language.
    pub(super) fn card_note(&self) -> String {
        let state = self.state();
        let card = state.card.as_ref();
        card.map_or_else(String::new, |card| mind::card_note(&card.title, &card.text))
    }

    /// Puts the card on the clipboard.
    pub async fn copy_card(&self) -> Result<(), String> {
        let text = self.card_text(false).ok_or(NO_CARD)?;
        self.copy(&text).await
    }
}

pub(super) const NO_CARD: &str = "There is no card on the screen.";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_card_is_copied_without_its_marks() {
        let text = "## Özet\n**Teklif** `12` gün geçerli.\n* ilk\n  - iç\n#etiket kalır";
        let plain = "Özet\nTeklif 12 gün geçerli.\n- ilk\n  - iç\n#etiket kalır";
        assert_eq!(unmarked(text), plain);
    }

    #[test]
    fn the_first_sentence_is_said() {
        assert_eq!(
            first_sentence("\n**Sürüm 2.5 çıktı.** Üç yenilik var.\n- a"),
            "Sürüm 2.5 çıktı."
        );
        assert_eq!(first_sentence("- tek satır"), "tek satır");
        assert_eq!(first_sentence(""), "");
    }
}
