//! What this computer says of its user for the office, while the user lets it (`shareStatus` in
//! `office.json`, absent means on): whether they are at it or away from it, and what their calendar
//! holds now. The room shows the first as a figure typing at its keyboard or an empty chair, and
//! the second as a line over their desk.
//!
//! Windows counts the time since the session's last key press or mouse move (`GetLastInputInfo`).
//! Within [`ACTIVE_WITHIN`] of it, with the screen not locked, the presence says the user is at
//! the computer (`active`); after [`AWAY_AFTER`], or at once while the screen is locked, it says how
//! many seconds ago the computer was last used (`awaySeconds`). In between it says neither.
//!
//! The calendar is classic Outlook's, read through its COM object by a fixed Windows PowerShell
//! script, and only from an Outlook that is already running (`GetActiveObject`): the app never
//! starts Outlook, and the new Outlook for Windows, which has no COM object, gives nothing. The
//! script hands over the start, the end and the kind (busy or out of office) of each item of the next
//! [`CALENDAR_AHEAD`], and nothing else: no subject, place, organizer or attendee leaves Outlook, and
//! the items are kept in memory only. It runs every [`CALENDAR_EVERY`]; what holds now is worked
//! out from them at each presence, so a meeting shows from its start without waiting for a read.

use async_trait::async_trait;
use std::time::Duration;

/// How recently the computer was used for its user to count as at it.
pub const ACTIVE_WITHIN: Duration = Duration::from_secs(2 * 60);
/// How long the computer goes unused before its user counts as away.
pub const AWAY_AFTER: Duration = Duration::from_secs(10 * 60);
/// How often the calendar is read.
pub const CALENDAR_EVERY: Duration = Duration::from_secs(10 * 60);
/// How soon a read that failed is tried again.
pub const CALENDAR_RETRY: Duration = Duration::from_secs(2 * 60);
/// How far ahead the calendar is read.
pub const CALENDAR_AHEAD: Duration = Duration::from_secs(12 * 60 * 60);
/// The most items of one read that are kept.
const MAX_SPANS: usize = 200;

/// What a calendar item holds. Ordered so the out of office wins over a meeting.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Busy {
    Meeting,
    OutOfOffice,
}

impl Busy {
    /// As the office server's protocol names it.
    pub fn name(self) -> &'static str {
        match self {
            Busy::Meeting => "meeting",
            Busy::OutOfOffice => "outOfOffice",
        }
    }

    fn parse(text: &str) -> Option<Self> {
        match text {
            "meeting" => Some(Busy::Meeting),
            "outOfOffice" => Some(Busy::OutOfOffice),
            _ => None,
        }
    }
}

/// One calendar item: its kind, start and end in milliseconds since the epoch.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Span {
    pub busy: Busy,
    pub start: u64,
    pub end: u64,
}

/// How long the computer has gone unused, and whether its screen is locked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Idle {
    pub seconds: u64,
    pub locked: bool,
}

/// What a calendar read found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Read {
    /// The calendar's busy and out-of-office items of the next [`CALENDAR_AHEAD`].
    Items(Vec<Span>),
    /// No Outlook to ask: it is not running, or not the classic one, or this is not Windows.
    NoOutlook,
}

/// Where the office learns these things; the tests put a stand-in in its place.
#[async_trait]
pub trait Sensor: Send + Sync {
    /// `None` where it cannot be told.
    fn idle(&self) -> Option<Idle>;
    /// The calendar, or why it could not be read.
    async fn calendar(&self) -> Result<Read, String>;
}

/// The seconds a presence says the user has been away, or `None` while they are not.
pub fn away_seconds(idle: Option<Idle>) -> Option<u64> {
    let idle = idle?;
    (idle.locked || idle.seconds >= AWAY_AFTER.as_secs()).then_some(idle.seconds)
}

/// Whether nobody has used the computer for [`super::usage::UNATTENDED_AFTER`]: what the agent
/// spends from then on does not count for the office, unless its admin lets it. Read on this
/// computer only, whether or not the user shares their status, and never sent. Where it cannot be
/// told, someone is there.
pub fn unattended(idle: Option<Idle>) -> bool {
    idle.is_some_and(|idle| idle.seconds >= super::usage::UNATTENDED_AFTER.as_secs())
}

/// Whether the user used the computer within [`ACTIVE_WITHIN`], and its screen is not locked.
pub fn active(idle: Option<Idle>) -> bool {
    idle.is_some_and(|idle| !idle.locked && idle.seconds < ACTIVE_WITHIN.as_secs())
}

/// What the calendar holds at `now`, and until when: out of office before a meeting, and the end
/// runs on through items of the same kind that follow without a gap.
pub fn busy_at(spans: &[Span], now: u64) -> Option<(Busy, u64)> {
    let busy = spans
        .iter()
        .filter(|span| span.start <= now && now < span.end)
        .map(|span| span.busy)
        .max()?;
    let mut end = now;
    loop {
        let further = spans
            .iter()
            .filter(|span| span.busy == busy && span.start <= end && span.end > end)
            .map(|span| span.end)
            .max();
        match further {
            Some(further) => end = further,
            None => return Some((busy, end)),
        }
    }
}

/// Reads the script's output: `ok` and one `<kind> <start> <end>` line per item, or `closed`.
/// Lines it does not know, and items that end before they start, are left out.
#[cfg_attr(not(windows), allow(dead_code))]
fn parse_output(text: &str) -> Result<Read, String> {
    let mut lines = text.lines().map(str::trim).filter(|line| !line.is_empty());
    match lines.next() {
        Some("ok") => {}
        Some("closed") => return Ok(Read::NoOutlook),
        Some(line) => {
            let said = line.strip_prefix("error").unwrap_or(line).trim();
            let said: String = said.chars().take(300).collect();
            return Err(if said.is_empty() {
                "Outlook's calendar could not be read".to_owned()
            } else {
                said
            });
        }
        None => return Err("Windows PowerShell said nothing".to_owned()),
    }
    let mut spans = Vec::new();
    for line in lines {
        let mut words = line.split_whitespace();
        let (Some(kind), Some(start), Some(end), None) =
            (words.next(), words.next(), words.next(), words.next())
        else {
            continue;
        };
        let (Some(busy), Ok(start), Ok(end)) =
            (Busy::parse(kind), start.parse::<u64>(), end.parse::<u64>())
        else {
            continue;
        };
        if end > start && spans.len() < MAX_SPANS {
            spans.push(Span { busy, start, end });
        }
    }
    Ok(Read::Items(spans))
}

/// The real sensor: Windows and Outlook; elsewhere nothing.
#[derive(Debug, Clone, Copy, Default)]
pub struct SystemSensor;

#[async_trait]
impl Sensor for SystemSensor {
    fn idle(&self) -> Option<Idle> {
        #[cfg(windows)]
        {
            windows::idle()
        }
        #[cfg(not(windows))]
        {
            None
        }
    }

    async fn calendar(&self) -> Result<Read, String> {
        #[cfg(windows)]
        {
            windows::calendar().await
        }
        #[cfg(not(windows))]
        {
            Ok(Read::NoOutlook)
        }
    }
}

/// A sensor that knows nothing: the one tests get unless they put another in.
#[derive(Debug, Clone, Copy, Default)]
pub struct NoSensor;

#[async_trait]
impl Sensor for NoSensor {
    fn idle(&self) -> Option<Idle> {
        None
    }

    async fn calendar(&self) -> Result<Read, String> {
        Ok(Read::NoOutlook)
    }
}

/// The script. Outlook only if it runs (`MK_E_UNAVAILABLE`, 0x800401E3, means it does not); the
/// default calendar folder (9) with its repeating items expanded, sorted by start and narrowed to
/// the items that touch the next twelve hours (`Restrict` takes dates as the user's locale writes
/// them, which is what `ToString('g')` gives). An item counts when it is busy (2) or out of office
/// (3), was not cancelled (`MeetingStatus` 5 or 7) and not declined (`ResponseStatus` 4). Its start
/// and end go out as milliseconds since the epoch, from `StartUTC` and `EndUTC`; nothing else of it
/// is read.
#[cfg_attr(not(windows), allow(dead_code))]
const SCRIPT: &str = r#"$ErrorActionPreference = 'Stop'
[Console]::OutputEncoding = New-Object System.Text.UTF8Encoding $false
try {
    $outlook = [System.Runtime.InteropServices.Marshal]::GetActiveObject('Outlook.Application')
} catch {
    if ($_.Exception.ToString() -match '800401E3') { [Console]::Out.WriteLine('closed'); exit 0 }
    [Console]::Out.WriteLine('error ' + $_.Exception.Message); exit 1
}
try {
    $from = [DateTime]::Now
    $to = $from.AddHours(12)
    $items = $outlook.Session.GetDefaultFolder(9).Items
    $items.Sort('[Start]')
    $items.IncludeRecurrences = $true
    $found = $items.Restrict("[Start] < '" + $to.ToString('g') + "' AND [End] > '" + $from.ToString('g') + "'")
    $epoch = New-Object DateTime 1970, 1, 1, 0, 0, 0, ([DateTimeKind]::Utc)
    $lines = New-Object System.Collections.Generic.List[string]
    $item = $found.GetFirst()
    while ($item -ne $null -and $lines.Count -lt 200) {
        $busy = [int]$item.BusyStatus
        $status = [int]$item.MeetingStatus
        $answer = [int]$item.ResponseStatus
        if (($busy -eq 2 -or $busy -eq 3) -and $status -ne 5 -and $status -ne 7 -and $answer -ne 4) {
            $start = [long]([DateTime]::SpecifyKind($item.StartUTC, 'Utc') - $epoch).TotalMilliseconds
            $end = [long]([DateTime]::SpecifyKind($item.EndUTC, 'Utc') - $epoch).TotalMilliseconds
            $kind = if ($busy -eq 3) { 'outOfOffice' } else { 'meeting' }
            $lines.Add("$kind $start $end")
        }
        $item = $found.GetNext()
    }
    [Console]::Out.WriteLine('ok')
    foreach ($line in $lines) { [Console]::Out.WriteLine($line) }
} catch {
    [Console]::Out.WriteLine('error ' + $_.Exception.Message)
    exit 1
}
"#;

#[cfg(windows)]
mod windows {
    use super::{parse_output, Idle, Read, SCRIPT};
    use std::path::PathBuf;
    use std::time::Duration;

    /// How long Outlook may take to answer.
    const TIMEOUT: Duration = Duration::from_secs(30);

    pub(super) fn idle() -> Option<Idle> {
        use windows_sys::Win32::System::SystemInformation::GetTickCount;
        use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};
        let mut info = LASTINPUTINFO {
            cbSize: u32::try_from(std::mem::size_of::<LASTINPUTINFO>()).unwrap_or(8),
            dwTime: 0,
        };
        // SAFETY: `info` is a LASTINPUTINFO with its size set, as the call asks.
        if unsafe { GetLastInputInfo(&mut info) } == 0 {
            return None;
        }
        // SAFETY: no arguments. Both counts wrap after 49.7 days, so the difference is taken wrapping.
        let now = unsafe { GetTickCount() };
        Some(Idle {
            seconds: u64::from(now.wrapping_sub(info.dwTime)) / 1000,
            locked: locked(),
        })
    }

    /// Whether this session's screen is locked, as Terminal Services tells it.
    fn locked() -> bool {
        use windows_sys::Win32::System::RemoteDesktop::{
            WTSFreeMemory, WTSQuerySessionInformationW, WTSSessionInfoEx, WTSINFOEXW,
            WTS_CURRENT_SERVER_HANDLE, WTS_CURRENT_SESSION, WTS_SESSIONSTATE_LOCK,
        };
        let mut buffer: *mut u16 = std::ptr::null_mut();
        let mut bytes = 0u32;
        // SAFETY: the out pointers are valid; the buffer the call allocates is freed below.
        let ok = unsafe {
            WTSQuerySessionInformationW(
                WTS_CURRENT_SERVER_HANDLE,
                WTS_CURRENT_SESSION,
                WTSSessionInfoEx,
                &mut buffer,
                &mut bytes,
            )
        };
        if ok == 0 || buffer.is_null() {
            return false;
        }
        let size = usize::try_from(bytes).unwrap_or(0);
        let locked = if size >= std::mem::size_of::<WTSINFOEXW>() {
            // SAFETY: the call wrote a WTSINFOEXW of at least its size at `buffer`; level 1 is the
            // one variant of its union.
            let info = unsafe { std::ptr::read_unaligned(buffer.cast::<WTSINFOEXW>()) };
            info.Level == 1
                && unsafe { info.Data.WTSInfoExLevel1.SessionFlags }
                    == i32::try_from(WTS_SESSIONSTATE_LOCK).unwrap_or(0)
        } else {
            false
        };
        // SAFETY: `buffer` came from WTSQuerySessionInformationW.
        unsafe { WTSFreeMemory(buffer.cast()) };
        locked
    }

    /// Windows PowerShell of the system, or the one on `PATH`.
    fn powershell() -> PathBuf {
        std::env::var_os("SystemRoot")
            .map(|root| PathBuf::from(root).join(r"System32\WindowsPowerShell\v1.0\powershell.exe"))
            .filter(|path| path.is_file())
            .unwrap_or_else(|| PathBuf::from("powershell.exe"))
    }

    fn encoded_script() -> String {
        use base64::Engine as _;
        let utf16: Vec<u8> = SCRIPT
            .encode_utf16()
            .flat_map(|unit| unit.to_le_bytes())
            .collect();
        base64::engine::general_purpose::STANDARD.encode(utf16)
    }

    pub(super) async fn calendar() -> Result<Read, String> {
        let mut command = tokio::process::Command::new(powershell());
        command
            .args([
                "-NoProfile",
                "-NonInteractive",
                "-ExecutionPolicy",
                "Bypass",
                "-EncodedCommand",
            ])
            .arg(encoded_script())
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::null())
            .kill_on_drop(true)
            .creation_flags(0x0800_0000); // CREATE_NO_WINDOW
        let child = command
            .spawn()
            .map_err(|error| format!("Windows PowerShell could not be started: {error}"))?;
        let output = tokio::time::timeout(TIMEOUT, child.wait_with_output())
            .await
            .map_err(|_| {
                format!(
                    "Outlook did not answer within {} seconds",
                    TIMEOUT.as_secs()
                )
            })?
            .map_err(|error| format!("Windows PowerShell failed: {error}"))?;
        parse_output(&String::from_utf8_lossy(&output.stdout))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MIN: u64 = 60_000;

    fn span(busy: Busy, start: u64, end: u64) -> Span {
        Span {
            busy,
            start: start * MIN,
            end: end * MIN,
        }
    }

    #[test]
    fn away_after_ten_minutes_or_at_once_when_locked() {
        assert_eq!(away_seconds(None), None);
        let idle = |seconds, locked| Some(Idle { seconds, locked });
        assert_eq!(away_seconds(idle(599, false)), None);
        assert_eq!(away_seconds(idle(600, false)), Some(600));
        assert_eq!(away_seconds(idle(4, true)), Some(4));
    }

    #[test]
    fn at_the_computer_within_two_minutes_unless_locked() {
        assert!(!active(None));
        let idle = |seconds, locked| Some(Idle { seconds, locked });
        assert!(active(idle(0, false)));
        assert!(active(idle(119, false)));
        assert!(!active(idle(120, false)));
        assert!(!active(idle(4, true)));
        // Between the two, neither.
        assert_eq!(
            (active(idle(300, false)), away_seconds(idle(300, false))),
            (false, None)
        );
    }

    #[test]
    fn the_calendar_holds_what_covers_now_and_runs_on_through_what_follows() {
        let spans = [
            span(Busy::Meeting, 60, 90),
            // Back to back: the meeting runs on to 120.
            span(Busy::Meeting, 90, 120),
            // After a gap: not part of it.
            span(Busy::Meeting, 130, 150),
        ];
        assert_eq!(busy_at(&spans, 59 * MIN), None);
        assert_eq!(busy_at(&spans, 60 * MIN), Some((Busy::Meeting, 120 * MIN)));
        assert_eq!(busy_at(&spans, 100 * MIN), Some((Busy::Meeting, 120 * MIN)));
        assert_eq!(busy_at(&spans, 120 * MIN), None, "an end is not inside");
        assert_eq!(busy_at(&spans, 140 * MIN), Some((Busy::Meeting, 150 * MIN)));
        // Overlapping: the later end.
        let overlapping = [span(Busy::Meeting, 0, 60), span(Busy::Meeting, 30, 45)];
        assert_eq!(
            busy_at(&overlapping, 40 * MIN),
            Some((Busy::Meeting, 60 * MIN))
        );
        // Out of office wins, and a meeting that follows it does not stretch it.
        let leave = [
            span(Busy::Meeting, 0, 600),
            span(Busy::OutOfOffice, 10, 20),
            span(Busy::Meeting, 20, 30),
        ];
        assert_eq!(
            busy_at(&leave, 15 * MIN),
            Some((Busy::OutOfOffice, 20 * MIN))
        );
        assert_eq!(busy_at(&leave, 25 * MIN), Some((Busy::Meeting, 600 * MIN)));
    }

    #[test]
    fn the_scripts_output_is_read_and_nothing_else_is_taken() {
        let read = parse_output(
            "ok\r\nmeeting 1000 2000\r\noutOfOffice 3000 9000\r\nmeeting 5 5\r\nlunch 1 2\r\nmeeting x 9\r\nmeeting 1 2 3\r\n",
        );
        assert_eq!(
            read,
            Ok(Read::Items(vec![
                Span {
                    busy: Busy::Meeting,
                    start: 1000,
                    end: 2000
                },
                Span {
                    busy: Busy::OutOfOffice,
                    start: 3000,
                    end: 9000
                },
            ]))
        );
        assert_eq!(parse_output("ok\n"), Ok(Read::Items(Vec::new())));
        assert_eq!(parse_output("closed\r\n"), Ok(Read::NoOutlook));
        assert_eq!(
            parse_output("error The operation failed.\r\n"),
            Err("The operation failed.".to_owned())
        );
        assert!(parse_output("").is_err());
        let many = format!("ok\n{}", "meeting 1 2\n".repeat(MAX_SPANS + 5));
        let Ok(Read::Items(kept)) = parse_output(&many) else {
            panic!("not read");
        };
        assert_eq!(kept.len(), MAX_SPANS);
    }

    #[cfg(windows)]
    #[test]
    fn windows_tells_how_long_ago_the_computer_was_used() {
        // A session without input (a service) may say nothing; one that answers counts in seconds
        // within the 49.7 days a tick count wraps at.
        if let Some(idle) = windows::idle() {
            assert!(idle.seconds < 50 * 24 * 3600, "{idle:?}");
        }
    }

    #[test]
    fn the_script_reads_nothing_but_the_times_and_kind_of_an_item() {
        // What leaves Outlook: no subject, place, body, organizer or attendee is ever named.
        for word in [
            "Subject",
            "Location",
            "Body",
            "Organizer",
            "Recipients",
            "RequiredAttendees",
        ] {
            assert!(!SCRIPT.contains(word), "the script reads {word}");
        }
        // And Outlook is never started: only a running one is asked.
        assert!(SCRIPT.contains("GetActiveObject"));
        assert!(!SCRIPT.contains("New-Object -ComObject"));
    }
}
