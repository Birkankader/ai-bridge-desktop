//! Reading the inbox of classic Outlook through its COM object, by a fixed Windows PowerShell
//! script, and only from an Outlook that is already running (`GetActiveObject`), as the office
//! reads its calendar: the app never starts Outlook, and the new Outlook for Windows, which has no
//! COM object, gives nothing.
//!
//! The scripts only read. They mark nothing as read, move, answer, send or delete nothing; the
//! second one shows a mail in Outlook's own window because the user clicked it. What to look for
//! goes in as JSON on the standard input and the mail comes back as JSON on the standard output, so
//! no text of a mail and no id is ever part of a command line, and nothing is written to disk.

use super::{Inbox, InboxReader, Incoming, Listed, ReadRequest};
use async_trait::async_trait;
use serde_json::Value;

/// The real reader: classic Outlook on Windows; elsewhere nothing.
#[derive(Debug, Clone, Copy, Default)]
pub struct OutlookInbox;

#[async_trait]
impl InboxReader for OutlookInbox {
    fn supported(&self) -> bool {
        cfg!(windows)
    }

    async fn read(&self, request: ReadRequest) -> Result<Inbox, String> {
        #[cfg(windows)]
        {
            let input = serde_json::json!({
                "since": request.since,
                "known": request.known,
                "fresh": request.fresh,
            });
            let output = windows::run(READ_SCRIPT, &input.to_string()).await?;
            parse_inbox(&output)
        }
        #[cfg(not(windows))]
        {
            let _ = request;
            Ok(Inbox::Closed)
        }
    }

    async fn open(&self, id: &str) -> Result<bool, String> {
        #[cfg(windows)]
        {
            let input = serde_json::json!({ "id": id });
            let output = windows::run(OPEN_SCRIPT, &input.to_string()).await?;
            parse_opened(&output)
        }
        #[cfg(not(windows))]
        {
            let _ = id;
            Ok(false)
        }
    }
}

/// The inbox (`GetDefaultFolder(6)`) of the account Outlook starts with, newest first, from `since`
/// on (`Restrict` takes a date as the user's locale writes it, which is what `ToString('g')` gives).
/// Only mail items count (`Class` 43), so a meeting request or a delivery report is left out.
///
/// Every mail listed says its id and whether it was answered: the last thing done with it
/// (`PR_LAST_VERB_EXECUTED`) was a reply (102) or a reply to all (103). A mail the app does not know
/// yet also says who sent it, to whom, its subject and the start of its text, for at most `fresh` of
/// them; `more` says that others are left for the next read. The text of a mail that is marked
/// private or confidential (`Sensitivity` 2 and 3) or restricted by its sender (`Permission` not 0)
/// is not read at all.
///
/// Each item is let go of at once: an Exchange server allows a program only so many open ones.
#[cfg_attr(not(windows), allow(dead_code))]
const READ_SCRIPT: &str = r#"$ErrorActionPreference = 'Stop'
[Console]::OutputEncoding = New-Object System.Text.UTF8Encoding $false
try {
    $outlook = [System.Runtime.InteropServices.Marshal]::GetActiveObject('Outlook.Application')
} catch {
    if ($_.Exception.ToString() -match '800401E3') { [Console]::Out.WriteLine('{"closed":true}'); exit 0 }
    [Console]::Out.WriteLine((@{ error = $_.Exception.Message } | ConvertTo-Json -Compress)); exit 1
}
try {
    $request = [Console]::In.ReadToEnd() | ConvertFrom-Json
    $known = New-Object 'System.Collections.Generic.HashSet[string]'
    foreach ($id in $request.known) { [void]$known.Add([string]$id) }
    $epoch = New-Object DateTime 1970, 1, 1, 0, 0, 0, ([DateTimeKind]::Utc)
    $since = $epoch.AddMilliseconds([double]$request.since).ToLocalTime()
    $items = $outlook.Session.GetDefaultFolder(6).Items
    $found = $items.Restrict("[ReceivedTime] >= '" + $since.ToString('g') + "'")
    $found.Sort('[ReceivedTime]', $true)
    $listed = New-Object System.Collections.Generic.List[object]
    $fresh = New-Object System.Collections.Generic.List[object]
    $more = $false
    $cut = $false
    $item = $found.GetFirst()
    while ($item -ne $null) {
        if ($listed.Count -ge 500) { $cut = $true; break }
        if ([int]$item.Class -eq 43) {
            $id = [string]$item.EntryID
            $answered = $false
            try {
                $verb = [int]$item.PropertyAccessor.GetProperty('http://schemas.microsoft.com/mapi/proptag/0x10810003')
                $answered = ($verb -eq 102 -or $verb -eq 103)
            } catch { }
            $listed.Add(@{ id = $id; answered = $answered })
            if (-not $known.Contains($id)) {
                if ($fresh.Count -ge [int]$request.fresh) {
                    $more = $true
                } else {
                    $received = [DateTime]::SpecifyKind($item.ReceivedTime, 'Local').ToUniversalTime()
                    $mail = @{ id = $id; received = [long]($received - $epoch).TotalMilliseconds; private = $false }
                    foreach ($field in @('SenderName', 'Subject', 'To', 'CC')) {
                        try { $mail[$field] = [string]$item.$field } catch { $mail[$field] = '' }
                    }
                    try { $mail.private = ([int]$item.Sensitivity -ge 2 -or [int]$item.Permission -ne 0) } catch { $mail.private = $true }
                    $mail.Body = ''
                    if (-not $mail.private) {
                        $body = [string]$item.Body
                        if ($body.Length -gt 12000) { $body = $body.Substring(0, 12000) }
                        $mail.Body = $body
                    }
                    $fresh.Add($mail)
                }
            }
        }
        $next = $found.GetNext()
        [void][System.Runtime.InteropServices.Marshal]::ReleaseComObject($item)
        $item = $next
    }
    $me = ''
    try { $me = [string]$outlook.Session.CurrentUser.Name } catch { }
    $answer = @{ me = $me; listed = @($listed.ToArray()); fresh = @($fresh.ToArray()); more = $more; cut = $cut }
    [Console]::Out.WriteLine(($answer | ConvertTo-Json -Compress -Depth 4))
} catch {
    [Console]::Out.WriteLine((@{ error = $_.Exception.Message } | ConvertTo-Json -Compress))
    exit 1
}
"#;

/// Shows one mail in Outlook's own window, in front.
#[cfg_attr(not(windows), allow(dead_code))]
const OPEN_SCRIPT: &str = r#"$ErrorActionPreference = 'Stop'
[Console]::OutputEncoding = New-Object System.Text.UTF8Encoding $false
try {
    $outlook = [System.Runtime.InteropServices.Marshal]::GetActiveObject('Outlook.Application')
} catch {
    if ($_.Exception.ToString() -match '800401E3') { [Console]::Out.WriteLine('{"closed":true}'); exit 0 }
    [Console]::Out.WriteLine((@{ error = $_.Exception.Message } | ConvertTo-Json -Compress)); exit 1
}
try {
    $request = [Console]::In.ReadToEnd() | ConvertFrom-Json
    $item = $outlook.Session.GetItemFromID([string]$request.id)
    $item.Display($false)
    try { $item.GetInspector.Activate() } catch { }
    [Console]::Out.WriteLine('{"opened":true}')
} catch {
    [Console]::Out.WriteLine((@{ error = $_.Exception.Message } | ConvertTo-Json -Compress))
    exit 1
}
"#;

/// The one JSON object a script writes, or why there is none.
#[cfg_attr(not(windows), allow(dead_code))]
fn answer_of(output: &str) -> Result<Value, String> {
    let output = output.trim().trim_start_matches('\u{feff}');
    if output.is_empty() {
        return Err("Windows PowerShell said nothing".to_owned());
    }
    // Never the output itself: it holds mail.
    let answer: Value = serde_json::from_str(output)
        .map_err(|_| "Outlook's answer could not be read".to_owned())?;
    match answer["error"].as_str() {
        Some(error) => {
            let error: String = error.trim().chars().take(300).collect();
            Err(if error.is_empty() {
                "Outlook could not be read".to_owned()
            } else {
                error
            })
        }
        None => Ok(answer),
    }
}

#[cfg_attr(not(windows), allow(dead_code))]
fn parse_inbox(output: &str) -> Result<Inbox, String> {
    let answer = answer_of(output)?;
    if answer["closed"] == true {
        return Ok(Inbox::Closed);
    }
    let text = |value: &Value| value.as_str().unwrap_or("").trim().to_owned();
    let (Some(listed), Some(fresh)) = (answer["listed"].as_array(), answer["fresh"].as_array())
    else {
        return Err("Outlook's answer could not be read".to_owned());
    };
    Ok(Inbox::Read {
        me: text(&answer["me"]),
        listed: listed
            .iter()
            .filter_map(|mail| {
                Some(Listed {
                    id: mail["id"].as_str().filter(|id| !id.is_empty())?.to_owned(),
                    answered: mail["answered"] == true,
                })
            })
            .collect(),
        fresh: fresh
            .iter()
            .filter_map(|mail| {
                Some(Incoming {
                    id: mail["id"].as_str().filter(|id| !id.is_empty())?.to_owned(),
                    received: mail["received"].as_i64()?,
                    from: text(&mail["SenderName"]),
                    to: text(&mail["To"]),
                    cc: text(&mail["CC"]),
                    subject: text(&mail["Subject"]),
                    body: text(&mail["Body"]),
                    private: mail["private"] != false,
                })
            })
            .collect(),
        more: answer["more"] == true,
        cut: answer["cut"] == true,
    })
}

/// Whether Outlook showed the mail; `false` when it is not running.
#[cfg_attr(not(windows), allow(dead_code))]
fn parse_opened(output: &str) -> Result<bool, String> {
    answer_of(output).map(|answer| answer["opened"] == true)
}

#[cfg(windows)]
mod windows {
    use std::path::PathBuf;
    use std::process::Stdio;
    use std::time::Duration;
    use tokio::io::AsyncWriteExt as _;

    /// How long Outlook may take to answer: a first read of a full inbox opens many mails.
    const TIMEOUT: Duration = Duration::from_secs(120);

    /// Windows PowerShell of the system, or the one on `PATH`.
    fn powershell() -> PathBuf {
        std::env::var_os("SystemRoot")
            .map(|root| PathBuf::from(root).join(r"System32\WindowsPowerShell\v1.0\powershell.exe"))
            .filter(|path| path.is_file())
            .unwrap_or_else(|| PathBuf::from("powershell.exe"))
    }

    fn encoded(script: &str) -> String {
        use base64::Engine as _;
        let utf16: Vec<u8> = script
            .encode_utf16()
            .flat_map(|unit| unit.to_le_bytes())
            .collect();
        base64::engine::general_purpose::STANDARD.encode(utf16)
    }

    /// Run a script with `input` on its standard input and read what it wrote.
    pub(super) async fn run(script: &str, input: &str) -> Result<String, String> {
        let mut command = tokio::process::Command::new(powershell());
        command
            .args([
                "-NoProfile",
                "-NonInteractive",
                "-ExecutionPolicy",
                "Bypass",
                "-EncodedCommand",
            ])
            .arg(encoded(script))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .creation_flags(0x0800_0000); // CREATE_NO_WINDOW
        let mut child = command
            .spawn()
            .map_err(|error| format!("Windows PowerShell could not be started: {error}"))?;
        let stdin = child.stdin.take();
        let answer = async {
            if let Some(mut stdin) = stdin {
                // A script that ends before it reads (no Outlook) closes the pipe: not a failure.
                let _ = stdin.write_all(input.as_bytes()).await;
                let _ = stdin.shutdown().await;
            }
            child.wait_with_output().await
        };
        let output = tokio::time::timeout(TIMEOUT, answer)
            .await
            .map_err(|_| {
                format!(
                    "Outlook did not answer within {} seconds",
                    TIMEOUT.as_secs()
                )
            })?
            .map_err(|error| format!("Windows PowerShell failed: {error}"))?;
        Ok(String::from_utf8_lossy(&output.stdout).into_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_inbox_is_read_from_the_scripts_answer() {
        let read = parse_inbox(
            r#"{"me":"Deniz Ak","listed":[{"id":"A1","answered":false},{"id":"B2","answered":true},{"answered":true}],
                "fresh":[{"id":"A1","received":1767000000000,"private":false,"SenderName":"Ece Su","To":"Deniz Ak","CC":"","Subject":" İzin ","Body":"Merhaba\r\n"},
                         {"id":"C3","received":1,"SenderName":"x"},{"id":"D4"}],"more":true,"cut":false}"#,
        );
        let Ok(Inbox::Read {
            me,
            listed,
            fresh,
            more,
            cut,
        }) = read
        else {
            panic!("not read");
        };
        assert_eq!((me.as_str(), more, cut), ("Deniz Ak", true, false));
        assert_eq!(listed.len(), 2, "an entry with no id is left out");
        assert!(listed[1].answered);
        assert_eq!(fresh.len(), 2, "a mail with no time is left out");
        assert_eq!(
            (fresh[0].subject.as_str(), fresh[0].body.as_str()),
            ("İzin", "Merhaba")
        );
        assert!(!fresh[0].private);
        assert!(
            fresh[1].private,
            "one that does not say so counts as private"
        );
    }

    #[test]
    fn a_closed_outlook_and_a_failure_are_told_apart_and_no_mail_is_repeated() {
        assert!(matches!(
            parse_inbox("{\"closed\":true}\r\n"),
            Ok(Inbox::Closed)
        ));
        assert_eq!(
            parse_inbox(r#"{"error":" The operation failed. "}"#)
                .err()
                .as_deref(),
            Some("The operation failed.")
        );
        assert!(parse_inbox("").is_err());
        let broken = parse_inbox(r#"{"listed":[{"id":"A1","Subject":"secret"#)
            .err()
            .unwrap();
        assert!(!broken.contains("secret"), "{broken}");
        assert_eq!(parse_opened(r#"{"opened":true}"#), Ok(true));
        assert_eq!(parse_opened(r#"{"closed":true}"#), Ok(false));
    }

    #[test]
    fn the_scripts_never_start_outlook_and_change_nothing_in_it() {
        for script in [READ_SCRIPT, OPEN_SCRIPT] {
            assert!(script.contains("GetActiveObject"));
            for word in [
                "New-Object -ComObject",
                ".Send(",
                ".Reply",
                ".Forward",
                ".Delete(",
                ".Move(",
                ".Save(",
                "UnRead",
                "SetProperty",
            ] {
                assert!(!script.contains(word), "a script holds {word}");
            }
        }
        assert!(!READ_SCRIPT.contains(".Display("));
    }

    /// The script as Windows PowerShell runs it. Where no Outlook runs it says so; where one does,
    /// the answer is of the shape read above. Nothing of it is printed.
    #[cfg(windows)]
    #[tokio::test]
    async fn windows_powershell_runs_the_script() {
        let read = OutlookInbox
            .read(ReadRequest {
                since: crate::time::now_millis(),
                known: Vec::new(),
                fresh: 0,
            })
            .await;
        if let Err(error) = read {
            assert!(!error.contains("could not be read"), "{error}");
            assert!(!error.contains("said nothing"), "{error}");
        }
    }
}
