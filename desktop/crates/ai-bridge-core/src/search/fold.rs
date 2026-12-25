//! How a search compares two texts: without regard to case, and with `İ`, `I`, `ı` and `i` as one
//! letter. Lower-casing alone makes `HATASI` into `hatasi`, which the typed `hatası` does not find,
//! and `İzin` into an `i` with a dot of its own above it, which `izin` does not find. The find bar of
//! a chat (`foldForFind` in the webview) and `native::chat_search` compare the same way.

/// `text` as it is compared.
pub(crate) fn fold(text: &str) -> String {
    text.replace(['İ', 'ı'], "i").to_lowercase()
}

/// Where in `text` the letter stands that `fold(text)` has at byte `at`: a letter can take another
/// number of bytes once folded.
pub(crate) fn unfolded(text: &str, at: usize) -> usize {
    let mut folded = 0;
    for (index, letter) in text.char_indices() {
        if folded >= at {
            return index;
        }
        folded += match letter {
            'İ' | 'ı' => 1,
            _ => letter.to_lowercase().map(char::len_utf8).sum(),
        };
    }
    text.len()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_four_letters_i_are_one_and_case_does_not_count() {
        for typed in ["izin hatası", "İZİN HATASI", "IZIN hatasi"] {
            assert_eq!(fold(typed), "izin hatasi", "{typed}");
        }
        assert_eq!(fold("ÇĞÖŞÜ"), "çğöşü");
    }

    #[test]
    fn a_place_in_the_folded_text_is_the_same_letter_in_the_original() {
        // The last ones fold to a letter of another length, as the Turkish i's do.
        for before in ["", "plain ", "İİİ ııı ", "ẞ Ⱥ \u{212a} 😀 Ω"] {
            let text = format!("{before}|Needle");
            let at = fold(&text).find("|needle").unwrap();
            assert_eq!(&text[unfolded(&text, at)..], "|Needle", "{before}");
        }
        assert_eq!(unfolded("İı", 2), "İı".len());
        assert_eq!(unfolded("", 0), 0);
    }
}
