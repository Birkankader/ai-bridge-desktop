//! Recovery for Windows console output that is not UTF-8.
//!
//! Ports `backend/src/core/console-encoding.ts` and its tests.
//!
//! Windows console programs (`tasklist`, `netstat`, `where`, ...) print their localized messages in
//! the system's legacy OEM codepage (CP949 on Korean Windows, CP936 on Simplified Chinese, CP932 on
//! Japanese, CP857 on Turkish), never UTF-8. Decoded as UTF-8, every non-ASCII byte becomes U+FFFD
//! and the text arrives unreadable.
//!
//! Scope: output the app itself decodes. Output produced inside the Claude CLI's own Bash tool is
//! decoded by the CLI before it reaches us and cannot be repaired here (that path is handled by the
//! BASH_ENV script at spawn time, `win-bash-env.sh`, which R1a2 carries over).
//!
//! One difference from the Node module, on purpose: Node had no way to ask the OS which codepage
//! the console uses, so it guessed from the system language and tried a decoder per language
//! (`windows-1252` for every Western locale, which is wrong for Turkish CP857 output). Here the
//! Windows API is asked: the OEM page and the ANSI page of the machine are tried first, then the
//! locale's candidates ([`legacy_code_pages`], the ported table) as the fallback.

/// The legacy code pages worth trying for `locale`, most likely first.
///
/// Keyed on the system language rather than hardcoding one market's code page: a Korean machine
/// garbles in CP949 exactly as a Chinese one garbles in CP936. The Node table named WHATWG
/// decoders (`euc-kr`, `shift_jis`, `gbk`, `gb18030`, `big5`, `windows-1252`); these are the
/// Windows code pages those names stand for (949, 932, 936, 54936, 950, 1252).
pub fn legacy_code_pages(locale: &str) -> Vec<u32> {
    let tag = locale.to_lowercase();
    let language = tag.split('-').next().unwrap_or("");
    match language {
        "ko" => vec![949],
        "ja" => vec![932],
        "zh" => {
            // Traditional-Chinese regions run CP950 (Big5); everything else CP936 (GBK).
            let traditional = tag
                .split('-')
                .skip(1)
                .any(|part| matches!(part, "hant" | "tw" | "hk" | "mo"));
            if traditional {
                vec![950]
            } else {
                vec![936, 54936]
            }
        }
        _ => vec![1252],
    }
}

/// Decode `bytes` as UTF-8 when they are valid UTF-8; otherwise with the first of `code_pages`
/// that decodes them without a replacement character; otherwise the lossy UTF-8 reading.
///
/// If nothing decodes cleanly the UTF-8 reading is returned as it is: a lossy result still carries
/// the ASCII parts (paths, PIDs, numbers) that callers usually parse, so degrading is always
/// better than throwing away the output. Code pages are only available on Windows; elsewhere the
/// UTF-8 reading is the answer.
pub fn decode_with_code_pages(bytes: &[u8], code_pages: &[u32]) -> String {
    let utf8 = String::from_utf8_lossy(bytes);
    if !utf8.contains('\u{FFFD}') {
        return utf8.into_owned();
    }
    for &code_page in code_pages {
        if let Some(decoded) = decode_code_page(bytes, code_page) {
            if !decoded.contains('\u{FFFD}') {
                return decoded;
            }
        }
    }
    utf8.into_owned()
}

/// Decode console output of this machine: UTF-8, else the OEM page, the ANSI page and the
/// language's candidates in that order. Never fails.
pub fn decode_console_output(bytes: &[u8]) -> String {
    if let Ok(text) = std::str::from_utf8(bytes) {
        if !text.contains('\u{FFFD}') {
            return text.to_owned();
        }
    }
    let mut pages = system_code_pages();
    for page in legacy_code_pages(&system_locale()) {
        if !pages.contains(&page) {
            pages.push(page);
        }
    }
    decode_with_code_pages(bytes, &pages)
}

/// The OEM and ANSI code pages of this machine (Windows), nothing elsewhere.
fn system_code_pages() -> Vec<u32> {
    #[cfg(windows)]
    {
        // SAFETY: two argument-less queries.
        let (oem, ansi) = unsafe {
            (
                windows_sys::Win32::Globalization::GetOEMCP(),
                windows_sys::Win32::Globalization::GetACP(),
            )
        };
        let mut pages = vec![oem];
        if ansi != oem {
            pages.push(ansi);
        }
        // 65001 is UTF-8: bytes that already failed UTF-8 would fail again.
        pages.retain(|page| *page != 65001 && *page != 0);
        pages
    }
    #[cfg(not(windows))]
    {
        Vec::new()
    }
}

/// The user's locale name (`tr-TR`), `en-US` when it cannot be read.
pub(crate) fn system_locale() -> String {
    #[cfg(windows)]
    {
        let mut buffer = [0u16; 85]; // LOCALE_NAME_MAX_LENGTH
                                     // SAFETY: the buffer is writable for the stated length.
        let written = unsafe {
            windows_sys::Win32::Globalization::GetUserDefaultLocaleName(
                buffer.as_mut_ptr(),
                buffer.len() as i32,
            )
        };
        if written > 1 {
            return String::from_utf16_lossy(&buffer[..(written as usize - 1)]);
        }
        "en-US".to_owned()
    }
    #[cfg(not(windows))]
    {
        ["LC_ALL", "LC_MESSAGES", "LANG"]
            .iter()
            .filter_map(|name| std::env::var(name).ok())
            .find(|value| !value.is_empty() && value != "C" && value != "POSIX")
            .map(|value| {
                value
                    .split(['.', '@'])
                    .next()
                    .unwrap_or("")
                    .replace('_', "-")
            })
            .unwrap_or_else(|| "en-US".to_owned())
    }
}

/// Strictly decode `bytes` from a Windows code page: `None` for any byte the page cannot map.
#[cfg(windows)]
fn decode_code_page(bytes: &[u8], code_page: u32) -> Option<String> {
    use windows_sys::Win32::Globalization::{MultiByteToWideChar, MB_ERR_INVALID_CHARS};
    if bytes.is_empty() || bytes.len() > i32::MAX as usize {
        return None;
    }
    // SAFETY: `bytes` is valid for its length; the first call only measures, the second writes at
    // most `needed` units into a buffer of exactly that size.
    unsafe {
        let needed = MultiByteToWideChar(
            code_page,
            MB_ERR_INVALID_CHARS,
            bytes.as_ptr(),
            bytes.len() as i32,
            std::ptr::null_mut(),
            0,
        );
        if needed <= 0 {
            return None;
        }
        let mut wide = vec![0u16; needed as usize];
        let written = MultiByteToWideChar(
            code_page,
            MB_ERR_INVALID_CHARS,
            bytes.as_ptr(),
            bytes.len() as i32,
            wide.as_mut_ptr(),
            needed,
        );
        if written <= 0 {
            return None;
        }
        String::from_utf16(&wide[..written as usize]).ok()
    }
}

#[cfg(not(windows))]
fn decode_code_page(_bytes: &[u8], _code_page: u32) -> Option<String> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    // Windows console programs emit their localized messages in the system's legacy OEM code
    // page, not UTF-8. Decoding those bytes as UTF-8 turns every non-ASCII character into U+FFFD.

    #[test]
    fn maps_korean_to_the_cp949_page() {
        assert_eq!(legacy_code_pages("ko-KR"), vec![949]);
    }

    #[test]
    fn maps_japanese_to_shift_jis() {
        assert_eq!(legacy_code_pages("ja-JP"), vec![932]);
    }

    #[test]
    fn maps_simplified_chinese_to_gbk_before_gb18030() {
        assert_eq!(legacy_code_pages("zh-CN"), vec![936, 54936]);
    }

    #[test]
    fn maps_traditional_chinese_to_big5() {
        assert_eq!(legacy_code_pages("zh-TW"), vec![950]);
        assert_eq!(legacy_code_pages("zh-Hant-HK"), vec![950]);
    }

    #[test]
    fn falls_back_to_windows_1252_for_western_locales() {
        assert_eq!(legacy_code_pages("en-US"), vec![1252]);
    }

    #[test]
    fn is_case_insensitive_and_tolerates_a_bare_language_tag() {
        assert_eq!(legacy_code_pages("KO"), vec![949]);
        assert_eq!(legacy_code_pages("zh"), vec![936, 54936]);
    }

    #[test]
    fn returns_utf8_text_untouched_when_the_bytes_are_valid_utf8() {
        // Mixed Korean, Chinese and Japanese katakana text.
        let mixed = "\u{D55C}\u{AE00}-\u{4E2D}\u{6587}-\u{30C6}\u{30B9}\u{30C8}";
        assert_eq!(
            decode_with_code_pages(mixed.as_bytes(), &legacy_code_pages("ko-KR")),
            mixed
        );
        assert_eq!(decode_console_output(mixed.as_bytes()), mixed);
    }

    #[cfg(windows)]
    #[test]
    fn recovers_korean_cp949_bytes_that_utf8_would_turn_into_replacement_characters() {
        // Korean for "Image Name", as `tasklist` emits it on a Korean Windows console.
        let cp949 = [
            0xc0, 0xcc, 0xb9, 0xcc, 0xc1, 0xf6, 0x20, 0xc0, 0xcc, 0xb8, 0xa7,
        ];
        assert!(String::from_utf8_lossy(&cp949).contains('\u{FFFD}'));
        assert_eq!(
            decode_with_code_pages(&cp949, &legacy_code_pages("ko-KR")),
            "\u{C774}\u{BBF8}\u{C9C0} \u{C774}\u{B984}"
        );
    }

    #[cfg(windows)]
    #[test]
    fn recovers_simplified_chinese_gbk_bytes() {
        let gbk = [0xd6, 0xd0, 0xce, 0xc4]; // U+4E2D U+6587 in GBK
        assert!(String::from_utf8_lossy(&gbk).contains('\u{FFFD}'));
        assert_eq!(
            decode_with_code_pages(&gbk, &legacy_code_pages("zh-CN")),
            "\u{4E2D}\u{6587}"
        );
    }

    #[cfg(windows)]
    #[test]
    fn recovers_turkish_oem_bytes_through_the_explicit_page() {
        // "Kullanıcı" in CP857: dotless i is 0x8D. A windows-1252 guess cannot read it.
        let cp857 = [0x4b, 0x75, 0x6c, 0x6c, 0x61, 0x6e, 0x8d, 0x63, 0x8d];
        assert_eq!(
            decode_with_code_pages(&cp857, &[857]),
            "Kullan\u{131}c\u{131}"
        );
    }

    #[test]
    fn leaves_pure_ascii_alone_regardless_of_locale() {
        let text = b"Image Name    PID";
        assert_eq!(
            decode_with_code_pages(text, &legacy_code_pages("ja-JP")),
            "Image Name    PID"
        );
    }

    #[test]
    fn preserves_the_utf8_reading_when_no_candidate_decodes_cleanly() {
        // A lone 0xFF is invalid in UTF-8 and in CP949: the output must not be lost.
        let bytes = [0x41, 0xff, 0x42];
        let out = decode_with_code_pages(&bytes, &legacy_code_pages("ko-KR"));
        assert!(out.contains('A'));
        assert!(out.contains('B'));
    }

    #[test]
    fn never_fails_on_the_system_decoder() {
        let out = decode_console_output(&[0x41, 0xff, 0xfe, 0x42]);
        assert!(out.starts_with('A') && out.ends_with('B'));
        assert_eq!(decode_console_output(b""), "");
    }
}
