//! All the text of a window, the part that is scrolled out of sight included.

use super::controls::with_automation;
use crate::computer_use::driver::DriverResult;
use std::time::{Duration, Instant};
use windows::core::{Interface, BOOL};
use windows::Win32::Foundation::{HWND, LPARAM};
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::WindowsAndMessaging::{
    EnumChildWindows, GetClassNameW, IsHungAppWindow, IsWindow,
};

/// A long page takes longer to be searched than one of its controls.
const SEARCH_MS: u32 = 6_000;
/// The documents of one window that are read, the largest on the screen first.
const MAX_DOCUMENTS: i32 = 40;
/// Shorter than this, what the documents hold is not what the user sees: the labels are read too.
const TOO_SHORT: usize = 40;
/// How long a browser is given to fill in its page: it begins only when it is first asked for it.
const PAGE_FILLS: Duration = Duration::from_millis(2_500);
const PAGE_ASKED_AGAIN: Duration = Duration::from_millis(150);

/// Text without what only a screen needs: placeholders of pictures and runs of empty lines.
fn tidy(text: &str) -> String {
    let mut lines: Vec<&str> = Vec::new();
    let text = text.replace('\u{fffc}', "").replace("\r\n", "\n");
    for line in text.split(['\n', '\r', '\u{b}']).map(str::trim_end) {
        let empty = line.trim().is_empty();
        if !(empty && lines.last().is_none_or(|last| last.is_empty())) {
            lines.push(if empty { "" } else { line });
        }
    }
    lines.join("\n").trim().to_owned()
}

/// Labels one a line, without those the line before already says.
fn joined(labels: impl Iterator<Item = String>, most: usize) -> String {
    let (mut text, mut last) = (String::new(), String::new());
    for label in labels {
        let label = label.trim();
        if label.is_empty() || last.contains(label) {
            continue;
        }
        text.push_str(label);
        text.push('\n');
        last = label.to_owned();
        if text.len() > most * 2 {
            break;
        }
    }
    text
}

/// At most `most` characters, and whether there were more.
fn cut(text: String, most: usize) -> (String, bool) {
    match text.char_indices().nth(most) {
        Some((end, _)) => (text[..end].to_owned(), true),
        None => (text, false),
    }
}

/// Whether a page of Chromium is drawn in the window: a browser, or a program with a web view in it.
fn holds_a_page(window: HWND) -> bool {
    unsafe extern "system" fn look(window: HWND, found: LPARAM) -> BOOL {
        let mut class = [0u16; 32];
        // SAFETY: a plain query into a buffer of this function.
        let length = unsafe { GetClassNameW(window, &mut class) }.max(0) as usize;
        let page = String::from_utf16_lossy(&class[..length]).starts_with("Chrome_");
        if page {
            // SAFETY: the address of the `bool` below, which outlives the enumeration.
            unsafe { *(found.0 as *mut bool) = true };
        }
        (!page).into()
    }
    let mut found = false;
    let to = LPARAM(&raw mut found as isize);
    // SAFETY: `look` is called only while this function runs, with the address of its own `found`.
    unsafe {
        if look(window, to).as_bool() {
            let _ = EnumChildWindows(Some(window), Some(look), to);
        }
    }
    found
}

struct Reader<'a> {
    uia: &'a IUIAutomation,
    root: IUIAutomationElement,
    most: usize,
    /// The window draws a page, which is empty until it was asked for.
    page: bool,
}

impl Reader<'_> {
    fn is(
        &self,
        property: UIA_PROPERTY_ID,
        value: VARIANT,
    ) -> windows::core::Result<IUIAutomationCondition> {
        // SAFETY: a COM call on an interface this reader borrows.
        unsafe { self.uia.CreatePropertyCondition(property, &value) }
    }

    /// What the controls of one kind hold as text, never a password field.
    fn documents(&self, kind: Option<UIA_CONTROLTYPE_ID>) -> windows::core::Result<Vec<String>> {
        let open = self.is(UIA_IsPasswordPropertyId, VARIANT::from(false))?;
        let holds = self.is(UIA_IsTextPatternAvailablePropertyId, VARIANT::from(true))?;
        // SAFETY: COM calls on interfaces this reader owns or borrows.
        unsafe {
            let mut wanted = self.uia.CreateAndCondition(&open, &holds)?;
            if let Some(kind) = kind {
                let kind = self.is(UIA_ControlTypePropertyId, VARIANT::from(kind.0))?;
                wanted = self.uia.CreateAndCondition(&kind, &wanted)?;
            }
            let found: Vec<IUIAutomationElement> = match kind {
                Some(_) => {
                    let all = self.root.FindAll(TreeScope_Subtree, &wanted)?;
                    (0..all.Length()?.min(MAX_DOCUMENTS))
                        .filter_map(|i| all.GetElement(i).ok())
                        .collect()
                }
                None => vec![self.root.FindFirst(TreeScope_Subtree, &wanted)?],
            };
            let area = |e: &IUIAutomationElement| {
                let hidden = e.CurrentIsOffscreen().is_ok_and(|off| off.as_bool());
                let r = e.CurrentBoundingRectangle().unwrap_or_default();
                match hidden {
                    true => 0,
                    false => i64::from(r.right - r.left) * i64::from(r.bottom - r.top),
                }
            };
            let mut found: Vec<(i64, IUIAutomationElement)> =
                found.into_iter().map(|e| (area(&e), e)).collect();
            found.sort_by_key(|(area, _)| std::cmp::Reverse(*area));
            if found.iter().any(|(area, _)| *area > 0) {
                found.retain(|(area, _)| *area > 0);
            }
            let mut texts: Vec<String> = Vec::new();
            for (_, element) in found {
                let read = element
                    .GetCurrentPatternAs::<IUIAutomationTextPattern>(UIA_TextPatternId)
                    .and_then(|pattern| pattern.DocumentRange())
                    // Placeholders and empty lines go, so more than `most` is asked for.
                    .and_then(|range| range.GetText(self.most as i32 * 2));
                let text = tidy(&read.unwrap_or_default().to_string());
                // A frame inside a page is a document whose text the page has too.
                if !text.is_empty() && !texts.iter().any(|t| t.contains(&text)) {
                    texts.push(text);
                }
                if texts.iter().map(String::len).sum::<usize>() > self.most * 2 {
                    break;
                }
            }
            Ok(texts)
        }
    }

    /// The labels of a window that has no document, such as a list or a table.
    fn labels(&self) -> windows::core::Result<String> {
        let kinds = [
            UIA_TextControlTypeId,
            UIA_ListItemControlTypeId,
            UIA_DataItemControlTypeId,
            UIA_TreeItemControlTypeId,
        ];
        // SAFETY: COM calls on interfaces this reader owns or borrows.
        unsafe {
            let mut wanted = self.is(UIA_ControlTypePropertyId, VARIANT::from(kinds[0].0))?;
            for kind in &kinds[1..] {
                let kind = self.is(UIA_ControlTypePropertyId, VARIANT::from(kind.0))?;
                wanted = self.uia.CreateOrCondition(&wanted, &kind)?;
            }
            let cache = self.uia.CreateCacheRequest()?;
            cache.AddProperty(UIA_NamePropertyId)?;
            let all = self
                .root
                .FindAllBuildCache(TreeScope_Subtree, &wanted, &cache)?;
            let names = (0..all.Length()?).filter_map(|i| {
                let name = all.GetElement(i).and_then(|e| e.CachedName());
                name.ok().map(|name| name.to_string())
            });
            Ok(joined(names, self.most))
        }
    }

    /// The documents of the window, once a page that is still empty was filled in.
    fn pages(&self) -> Vec<String> {
        let until = Instant::now() + PAGE_FILLS;
        loop {
            let texts = self
                .documents(Some(UIA_DocumentControlTypeId))
                .unwrap_or_default();
            let short = texts.iter().map(String::len).sum::<usize>() < TOO_SHORT;
            if !(self.page && short && Instant::now() < until) {
                return texts;
            }
            std::thread::sleep(PAGE_ASKED_AGAIN);
        }
    }

    fn read(&self) -> String {
        let mut texts = self.pages();
        for kind in [Some(UIA_EditControlTypeId), None] {
            // Beside a page the only fields are the browser's own, such as its address bar.
            if texts.is_empty() && !self.page {
                texts = self.documents(kind).unwrap_or_default();
            }
        }
        let text = texts.join("\n\n");
        if text.chars().count() >= TOO_SHORT {
            return text;
        }
        let labels = tidy(&self.labels().unwrap_or_default());
        match labels.contains(&text) {
            true => labels,
            false => format!("{text}\n\n{labels}"),
        }
    }
}

/// The text of a window, at most `most` characters of it, and whether it goes on.
pub(in crate::computer_use) fn read_words(
    handle: usize,
    most: usize,
) -> DriverResult<(String, bool)> {
    with_automation(false, |uia| {
        let hwnd = HWND(handle as _);
        // SAFETY: plain window queries, then COM calls on interfaces this function owns.
        let root = unsafe {
            if !IsWindow(Some(hwnd)).as_bool() {
                return Err("The window has closed.".into());
            }
            if IsHungAppWindow(hwnd).as_bool() {
                return Err("The window is not responding.".into());
            }
            if let Ok(uia) = uia.cast::<IUIAutomation2>() {
                let _ = uia.SetTransactionTimeout(SEARCH_MS);
            }
            uia.ElementFromHandle(hwnd).map_err(|e| e.message())?
        };
        let page = holds_a_page(hwnd);
        let reader = Reader {
            uia,
            root,
            most,
            page,
        };
        Ok(cut(reader.read(), most))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `WORDS_OF` is the title of an open window.
    #[test]
    #[ignore = "reads a real window"]
    fn the_text_of_a_real_window_is_read() {
        use windows::core::{HSTRING, PCWSTR};
        let title = HSTRING::from(std::env::var("WORDS_OF").unwrap());
        // SAFETY: a plain query with a string that outlives it.
        let window =
            unsafe { windows::Win32::UI::WindowsAndMessaging::FindWindowW(PCWSTR::null(), &title) };
        let window = window.unwrap().0 as usize;
        for most in [40_000, 2_000] {
            let began = Instant::now();
            let (text, more) = read_words(window, most).unwrap();
            let (count, ms) = (text.chars().count(), began.elapsed().as_millis());
            let start: String = text.chars().take(80).collect();
            let end: String = text.chars().skip(count.saturating_sub(80)).collect();
            println!("{count} characters, more: {more}, {ms} ms\n  {start:?}\n  {end:?}");
            assert!(count > TOO_SHORT);
        }
    }

    #[test]
    fn a_text_keeps_its_paragraphs_and_loses_the_rest() {
        assert_eq!(
            tidy("\r\n\r\nBaşlık \r\u{fffc}\n\n\nBir\r\nİki\n"),
            "Başlık\n\nBir\nİki"
        );
        assert_eq!(cut("ağaç".into(), 3), ("ağa".into(), true));
        assert_eq!(cut("ağaç".into(), 4), ("ağaç".into(), false));
    }

    #[test]
    fn a_label_inside_the_one_before_is_not_repeated() {
        let labels = ["Ayşe, Toplantı, 10:00", "Ayşe", "Toplantı", " ", "Ali"];
        let text = joined(labels.into_iter().map(str::to_owned), 100);
        assert_eq!(text, "Ayşe, Toplantı, 10:00\nAli\n");
    }
}
