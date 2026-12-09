//! Who this user is to the office: the operating system's login, and a name to show.
//!
//! The user settled identity themselves: everyone signs in to their own computer with their own
//! account. The id is the login name in lower case; the name is the account's display name on
//! Windows ("Ada Lovelace" rather than "alovelace"), else the login.

/// The office's id of a login name: trimmed, lower case, at most 64 characters of what the server
/// accepts (letters, digits, `.`, `-`, `_`, `@` and `\`). Empty when nothing is left.
pub fn person_id(login: &str) -> String {
    login
        .trim()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_' | '@' | '\\'))
        .take(64)
        .collect::<String>()
        .to_lowercase()
}

/// A name the server accepts: trimmed, no control characters, at most 80 characters.
pub fn clean_name(name: &str) -> String {
    name.chars()
        .filter(|c| !c.is_control())
        .collect::<String>()
        .trim()
        .chars()
        .take(80)
        .collect()
}

/// The account's display name, when the system knows one. It may ask the domain controller, so it
/// is called off the async threads and once per run.
#[cfg(windows)]
pub fn display_name() -> Option<String> {
    use windows_sys::Win32::Security::Authentication::Identity::{GetUserNameExW, NameDisplay};
    let mut size: u32 = 256;
    let mut buffer = vec![0u16; size as usize];
    // SAFETY: the buffer holds `size` UTF-16 units and outlives the call; on success `size` is the
    // number written without the terminating zero.
    let ok = unsafe { GetUserNameExW(NameDisplay, buffer.as_mut_ptr(), &mut size) };
    if !ok {
        return None;
    }
    buffer.truncate(size as usize);
    let name = clean_name(&String::from_utf16_lossy(&buffer));
    (!name.is_empty()).then_some(name)
}

#[cfg(not(windows))]
pub fn display_name() -> Option<String> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_id_is_the_login_in_lower_case_with_only_what_the_server_takes() {
        assert_eq!(person_id("  BKader "), "bkader");
        assert_eq!(person_id("EXAMPLE\\Ada.L"), "example\\ada.l");
        assert_eq!(person_id("a b/c"), "abc");
        assert_eq!(person_id(&"x".repeat(100)).len(), 64);
        assert_eq!(person_id("ğü"), "");
    }

    #[test]
    fn a_name_keeps_its_letters_and_loses_control_characters() {
        assert_eq!(clean_name("  Ayşe\u{7} Yılmaz \n"), "Ayşe Yılmaz");
        assert_eq!(clean_name(&"é".repeat(100)).chars().count(), 80);
    }
}
