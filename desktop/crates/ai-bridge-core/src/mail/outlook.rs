//! Reading the inbox of classic Outlook through its COM object, by a fixed Windows PowerShell
//! script, and only from an Outlook that is already running (`GetActiveObject`), as the office
//! reads its calendar: the app never starts Outlook, and the new Outlook for Windows, which has no
//! COM object, gives nothing.
//!
//! The scripts mark nothing as read, move nothing and delete nothing. All but one only read, or show
//! a mail in Outlook's own window because the user clicked it; [`REPLY_SCRIPT`] sends one reply, the
//! text the user pressed Send on, to the sender of one mail. What to look for goes in as JSON on the standard input and the mail comes back as JSON on the standard output, so
//! no text of a mail and no id is ever part of a command line, and nothing is written to disk.

use super::{Inbox, InboxReader, Incoming, Listed, ReadRequest, Reread};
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
            let script = format!("{MAIL_FUNCTION}{READ_SCRIPT}");
            let output = windows::run(&script, &input.to_string()).await?;
            parse_inbox(&output)
        }
        #[cfg(not(windows))]
        {
            let _ = request;
            Ok(Inbox::Closed)
        }
    }

    async fn reread(&self, ids: Vec<String>) -> Result<Option<Reread>, String> {
        #[cfg(windows)]
        {
            let input = serde_json::json!({ "ids": ids });
            let script = format!("{MAIL_FUNCTION}{REREAD_SCRIPT}");
            let output = windows::run(&script, &input.to_string()).await?;
            parse_reread(&output)
        }
        #[cfg(not(windows))]
        {
            let _ = ids;
            Ok(None)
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

    async fn reply(&self, id: &str, text: &str) -> Result<bool, String> {
        #[cfg(windows)]
        {
            let input = serde_json::json!({ "id": id, "text": text });
            let output = windows::run(REPLY_SCRIPT, &input.to_string())
                .await
                .map_err(|error| {
                    format!("{error}. Look in Sent Items before you send the reply again.")
                })?;
            answer_of(&output).map(|answer| answer["sent"] == true)
        }
        #[cfg(not(windows))]
        {
            let _ = (id, text);
            Ok(false)
        }
    }
}

/// What a mail says, for the scripts that read one: when it came, who sent it (with the SMTP address
/// of the sender, `PR_SENDER_SMTP_ADDRESS`, which Exchange keeps beside its own name for them), to whom, its subject
/// and the start of its text. The text of a mail that is marked private or confidential
/// (`Sensitivity` 2 and 3) or restricted by its sender (`Permission` not 0) is not read at all.
#[cfg_attr(not(windows), allow(dead_code))]
const MAIL_FUNCTION: &str = r#"function Get-MailFields($item, $id) {
    $epoch = New-Object DateTime 1970, 1, 1, 0, 0, 0, ([DateTimeKind]::Utc)
    $received = [DateTime]::SpecifyKind($item.ReceivedTime, 'Local').ToUniversalTime()
    $mail = @{ id = $id; received = [long]($received - $epoch).TotalMilliseconds; private = $false }
    foreach ($field in @('SenderName', 'Subject', 'To', 'CC', 'ReplyRecipientNames')) {
        try { $mail[$field] = [string]$item.$field } catch { $mail[$field] = '' }
    }
    $mail.SenderAddress = ''
    try { $mail.SenderAddress = [string]$item.PropertyAccessor.GetProperty('http://schemas.microsoft.com/mapi/proptag/0x5D01001F') } catch { }
    if (-not $mail.SenderAddress) { try { $mail.SenderAddress = [string]$item.SenderEmailAddress } catch { } }
    try { $mail.private = ([int]$item.Sensitivity -ge 2 -or [int]$item.Permission -ne 0) } catch { $mail.private = $true }
    $mail.Body = ''
    if (-not $mail.private) {
        $body = [string]$item.Body
        if ($body.Length -gt 12000) { $body = $body.Substring(0, 12000) }
        $mail.Body = $body
    }
    return $mail
}
"#;

/// The inbox (`GetDefaultFolder(6)`) of the account Outlook starts with, newest first, from `since`
/// on (`Restrict` takes a date as the user's locale writes it, which is what `ToString('g')` gives).
/// Only mail items count (`Class` 43), so a meeting request or a delivery report is left out.
///
/// Every mail listed says its id and whether it was answered: the last thing done with it
/// (`PR_LAST_VERB_EXECUTED`) was a reply (102) or a reply to all (103). A mail the app does not know
/// yet also says what [`MAIL_FUNCTION`] reads, for at most `fresh` of them; `more` says that others
/// are left for the next read.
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
                    $fresh.Add((Get-MailFields $item $id))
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

/// Reads the mails of `ids` once more, for a reply to them. One that is gone is left out.
#[cfg_attr(not(windows), allow(dead_code))]
const REREAD_SCRIPT: &str = r#"$ErrorActionPreference = 'Stop'
[Console]::OutputEncoding = New-Object System.Text.UTF8Encoding $false
try {
    $outlook = [System.Runtime.InteropServices.Marshal]::GetActiveObject('Outlook.Application')
} catch {
    if ($_.Exception.ToString() -match '800401E3') { [Console]::Out.WriteLine('{"closed":true}'); exit 0 }
    [Console]::Out.WriteLine((@{ error = $_.Exception.Message } | ConvertTo-Json -Compress)); exit 1
}
try {
    $request = [Console]::In.ReadToEnd() | ConvertFrom-Json
    $mails = New-Object System.Collections.Generic.List[object]
    foreach ($id in $request.ids) {
        try { $item = $outlook.Session.GetItemFromID([string]$id) } catch { continue }
        if ([int]$item.Class -eq 43) { $mails.Add((Get-MailFields $item ([string]$id))) }
        [void][System.Runtime.InteropServices.Marshal]::ReleaseComObject($item)
    }
    $me = ''
    try { $me = [string]$outlook.Session.CurrentUser.Name } catch { }
    [Console]::Out.WriteLine((@{ me = $me; mails = @($mails.ToArray()) } | ConvertTo-Json -Compress -Depth 4))
} catch {
    [Console]::Out.WriteLine((@{ error = $_.Exception.Message } | ConvertTo-Json -Compress))
    exit 1
}
"#;

/// Sends `text` as a reply to the sender of the mail `id`, over the quoted mail as Outlook's own
/// Reply puts it. In an HTML mail the text goes in encoded, so nothing in it is markup. An Outlook
/// that is busy (`80010001`, `8001010A`) refused the call before it did anything, so the reply is
/// made anew a second later.
#[cfg_attr(not(windows), allow(dead_code))]
const REPLY_SCRIPT: &str = r#"$ErrorActionPreference = 'Stop'
[Console]::OutputEncoding = New-Object System.Text.UTF8Encoding $false
[Console]::InputEncoding = New-Object System.Text.UTF8Encoding $false
try {
    $outlook = [System.Runtime.InteropServices.Marshal]::GetActiveObject('Outlook.Application')
} catch {
    if ($_.Exception.ToString() -match '800401E3') { [Console]::Out.WriteLine('{"closed":true}'); exit 0 }
    [Console]::Out.WriteLine((@{ error = $_.Exception.Message } | ConvertTo-Json -Compress)); exit 1
}
try {
    $request = [Console]::In.ReadToEnd() | ConvertFrom-Json
    $text = ([string]$request.text) -replace "`r?`n", "`r`n"
    for ($try = 0; ; $try++) {
        try {
            $reply = $outlook.Session.GetItemFromID([string]$request.id).Reply()
            if ([int]$reply.BodyFormat -eq 2) {
                $part = '<div style="font-family:Calibri,sans-serif;font-size:11pt">' + ([System.Net.WebUtility]::HtmlEncode($text) -replace "`r`n", '<br>') + '</div><br>'
                $html = [string]$reply.HTMLBody
                $at = 0
                $body = $html.IndexOf('<body', [StringComparison]::OrdinalIgnoreCase)
                if ($body -ge 0) { $at = $html.IndexOf('>', $body) + 1 }
                $reply.HTMLBody = $html.Insert($at, $part)
            } else {
                $reply.Body = $text + "`r`n`r`n" + [string]$reply.Body
            }
            $reply.Send()
            break
        } catch {
            if ($try -ge 30 -or $_.Exception.ToString() -notmatch '80010001|8001010A') { throw }
            Start-Sleep -Seconds 1
        }
    }
    [Console]::Out.WriteLine('{"sent":true}')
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

fn text_of(value: &Value) -> String {
    value.as_str().unwrap_or("").trim().to_owned()
}

/// A mail as [`MAIL_FUNCTION`] gives it.
fn parse_mail(mail: &Value) -> Option<Incoming> {
    Some(Incoming {
        id: mail["id"].as_str().filter(|id| !id.is_empty())?.to_owned(),
        received: mail["received"].as_i64()?,
        from: text_of(&mail["SenderName"]),
        // Exchange's own name for a colleague ("/o=…") is no address anybody would write.
        address: Some(text_of(&mail["SenderAddress"]))
            .filter(|address| address.contains('@'))
            .unwrap_or_default(),
        to: text_of(&mail["To"]),
        cc: text_of(&mail["CC"]),
        subject: text_of(&mail["Subject"]),
        body: text_of(&mail["Body"]),
        reply_to: text_of(&mail["ReplyRecipientNames"]),
        private: mail["private"] != false,
    })
}

/// The mails that were read once more; `None` when Outlook is not running.
#[cfg_attr(not(windows), allow(dead_code))]
fn parse_reread(output: &str) -> Result<Option<Reread>, String> {
    let answer = answer_of(output)?;
    if answer["closed"] == true {
        return Ok(None);
    }
    let Some(mails) = answer["mails"].as_array() else {
        return Err("Outlook's answer could not be read".to_owned());
    };
    Ok(Some(Reread {
        me: text_of(&answer["me"]),
        mails: mails.iter().filter_map(parse_mail).collect(),
    }))
}

#[cfg_attr(not(windows), allow(dead_code))]
fn parse_inbox(output: &str) -> Result<Inbox, String> {
    let answer = answer_of(output)?;
    if answer["closed"] == true {
        return Ok(Inbox::Closed);
    }
    let (Some(listed), Some(fresh)) = (answer["listed"].as_array(), answer["fresh"].as_array())
    else {
        return Err("Outlook's answer could not be read".to_owned());
    };
    Ok(Inbox::Read {
        me: text_of(&answer["me"]),
        listed: listed
            .iter()
            .filter_map(|mail| {
                Some(Listed {
                    id: mail["id"].as_str().filter(|id| !id.is_empty())?.to_owned(),
                    answered: mail["answered"] == true,
                })
            })
            .collect(),
        fresh: fresh.iter().filter_map(parse_mail).collect(),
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
                "fresh":[{"id":"A1","received":1767000000000,"private":false,"SenderName":"Ece Su","SenderAddress":"ece.su@example.com","To":"Deniz Ak","CC":"","Subject":" İzin ","Body":"Merhaba\r\n"},
                         {"id":"C3","received":1,"SenderName":"x","SenderAddress":"/o=Acme/cn=x"},{"id":"D4"}],"more":true,"cut":false}"#,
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
        assert_eq!(
            (fresh[0].address.as_str(), fresh[1].address.as_str()),
            ("ece.su@example.com", ""),
            "Exchange's own name for a sender is no address"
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
        for script in [READ_SCRIPT, REREAD_SCRIPT, OPEN_SCRIPT, REPLY_SCRIPT] {
            assert!(script.contains("GetActiveObject"));
        }
        for script in [MAIL_FUNCTION, READ_SCRIPT, REREAD_SCRIPT, OPEN_SCRIPT] {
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

    #[test]
    fn the_reply_goes_to_the_sender_only_and_its_text_is_never_markup() {
        assert_eq!(REPLY_SCRIPT.matches(".Send()").count(), 1);
        assert!(REPLY_SCRIPT.contains(".Reply()") && REPLY_SCRIPT.contains("HtmlEncode($text)"));
        for word in [
            "New-Object -ComObject",
            "ReplyAll",
            ".Forward",
            "Recipients",
            "Attachments",
            ".Delete(",
            ".Move(",
            "SetProperty",
        ] {
            assert!(!REPLY_SCRIPT.contains(word), "the script holds {word}");
        }
    }

    #[test]
    fn a_mail_read_again_says_who_a_reply_goes_to() {
        let read = parse_reread(
            r#"{"me":"Deniz Ak","mails":[{"id":"A1","received":1767000000000,"private":false,"SenderName":"Ece Su",
                "ReplyRecipientNames":"Destek","Body":"Merhaba"},{"id":"B2"}]}"#,
        )
        .unwrap()
        .unwrap();
        assert_eq!((read.me.as_str(), read.mails.len()), ("Deniz Ak", 1));
        assert_eq!(read.mails[0].reply_to, "Destek");
        assert_eq!(parse_reread(r#"{"closed":true}"#), Ok(None));
        assert!(parse_reread("{}").is_err());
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
        let again = OutlookInbox.reread(Vec::new()).await;
        if let Err(error) = again {
            assert!(!error.contains("could not be read"), "{error}");
            assert!(!error.contains("said nothing"), "{error}");
        }
    }

    /// The reply's script without its last step, on a stand-in for Outlook: what it makes of a text
    /// with markup and Turkish letters, in an HTML mail and in a plain one. Nothing is sent.
    #[cfg(windows)]
    #[tokio::test]
    async fn the_reply_stands_over_the_quoted_mail() {
        let connect =
            "[System.Runtime.InteropServices.Marshal]::GetActiveObject('Outlook.Application')";
        assert!(REPLY_SCRIPT.contains(connect));
        for (format, expected) in [
            (2, "<html><BODY lang=\"TR\"><div style=\"font-family:Calibri,sans-serif;font-size:11pt\">Merhaba &lt;b&gt;Ece&lt;/b&gt;,<br>Olur, ke\u{15f}ke.</div><br>quoted</BODY></html>"),
            (1, "Merhaba <b>Ece</b>,\r\nOlur, ke\u{15f}ke.\r\n\r\nquoted"),
        ] {
            let fake = format!(
                "$global:made = [pscustomobject]@{{ BodyFormat = {format}; HTMLBody = '<html><BODY lang=\"TR\">quoted</BODY></html>'; Body = 'quoted' }}\n\
                 $global:made | Add-Member ScriptMethod Send {{ }}\n\
                 $mail = New-Object psobject; $mail | Add-Member ScriptMethod Reply {{ $global:made }}\n\
                 $session = New-Object psobject; $session | Add-Member ScriptMethod GetItemFromID {{ $mail }}\n"
            );
            let tried = REPLY_SCRIPT
                .replace(connect, "[pscustomobject]@{ Session = $session }")
                .replace(
                    "'{\"sent\":true}'",
                    "(@{ sent = $true; html = $reply.HTMLBody; plain = $reply.Body } | ConvertTo-Json -Compress)",
                );
            let script = format!("{fake}{tried}");
            let input = serde_json::json!({ "id": "A1", "text": "Merhaba <b>Ece</b>,\nOlur, ke\u{15f}ke." });
            let output = windows::run(&script, &input.to_string()).await.unwrap();
            let answer = answer_of(&output).unwrap();
            assert_eq!(answer["sent"], true);
            let key = if format == 2 { "html" } else { "plain" };
            assert_eq!(answer[key], expected);
        }
    }
}
