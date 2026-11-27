//! Sending a report through Outlook, as the team's `pr-watch` script `send-mail.ps1` does: Windows
//! PowerShell creates `Outlook.Application`, makes a mail item (`CreateItem(0)`), fills `To`,
//! `Subject` and `Body`, adds the attachments and calls `Send()`. The mail leaves from the account
//! the user is signed in to in Outlook, which starts in the background when it is not running.
//! It needs the classic desktop Outlook: the new Outlook for Windows has no COM object.
//!
//! The mail reaches PowerShell as files in a folder of its own under the system's temp directory
//! (`Attachments.Add` takes a path), named by a fresh id and removed when the send ends, whatever
//! its outcome. The script is fixed and goes in with `-EncodedCommand`, and the folder's path in an
//! environment variable, so no text of the report is ever part of a command line.

use super::{Failure, Mail, Mailer, Reason, Sent};
use async_trait::async_trait;

/// The real mailer.
#[derive(Debug, Clone, Copy, Default)]
pub struct OutlookMailer;

#[async_trait]
impl Mailer for OutlookMailer {
    async fn send(&self, mail: Mail) -> Result<Sent, Failure> {
        #[cfg(windows)]
        {
            windows::send(mail).await
        }
        #[cfg(not(windows))]
        {
            let _ = mail;
            Err(Failure::new(
                Reason::Unsupported,
                "a bug report is sent with Outlook, which needs Windows",
            ))
        }
    }
}

/// The environment variable that names the mail's folder to the script.
#[cfg_attr(not(windows), allow(dead_code))]
const FOLDER_VARIABLE: &str = "AI_BRIDGE_BUG_REPORT";

/// The script: `mail.json` in; `error.txt` out when Outlook did not send, `queued.txt` when the
/// mail is still in the Outbox of an Outlook that was not running before. UTF-8 without a byte
/// order mark both ways, whatever the console's code page.
#[cfg_attr(not(windows), allow(dead_code))]
const SCRIPT: &str = r#"$ErrorActionPreference = 'Stop'
$folder = $env:AI_BRIDGE_BUG_REPORT
$utf8 = New-Object System.Text.UTF8Encoding $false
try {
    $request = [System.IO.File]::ReadAllText((Join-Path $folder 'mail.json'), $utf8) | ConvertFrom-Json
    $wasRunning = [bool](Get-Process -Name OUTLOOK -ErrorAction SilentlyContinue)
    $outlook = New-Object -ComObject Outlook.Application
    # An Outlook that is only starting turns calls away until it is ready (RPC_E_CALL_REJECTED,
    # RPC_E_SERVERCALL_RETRYLATER): the mail is made again, once a second for up to a minute.
    for ($try = 1; ; $try++) {
        try {
            $item = $outlook.CreateItem(0)
            $item.To = [string]$request.to
            $item.Subject = [string]$request.subject
            $item.Body = [string]$request.body
            foreach ($path in $request.attachments) {
                if ($path) { [void]$item.Attachments.Add([string]$path) }
            }
            $item.Send()
            break
        } catch {
            if ($try -ge 60 -or $_.Exception.ToString() -notmatch '80010001|8001010A') { throw }
            Start-Sleep -Seconds 1
        }
    }
    if (-not $wasRunning) {
        # An Outlook started only for this mail may close before its Outbox goes out: send now and
        # wait for the Outbox to empty, up to half a minute.
        try {
            $outlook.Session.SendAndReceive($false)
            $outbox = $outlook.Session.GetDefaultFolder(4)
            for ($wait = 0; $wait -lt 30 -and $outbox.Items.Count -gt 0; $wait++) { Start-Sleep -Seconds 1 }
            $queued = $outbox.Items.Count -gt 0
        } catch {
            $queued = $true
        }
        if ($queued) { [System.IO.File]::WriteAllText((Join-Path $folder 'queued.txt'), 'queued', $utf8) }
    }
} catch {
    [System.IO.File]::WriteAllText((Join-Path $folder 'error.txt'), $_.Exception.Message, $utf8)
    exit 1
}
"#;

/// A name Windows takes for a file: no path separator, reserved character or control character,
/// no trailing dot or space, not a device name, at most 120 characters with its extension kept.
#[cfg_attr(not(windows), allow(dead_code))]
fn file_name(name: &str) -> String {
    let mut clean: String = name
        .chars()
        .map(|c| {
            if c.is_control() || matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*') {
                '_'
            } else {
                c
            }
        })
        .collect();
    clean = clean.trim_end_matches(['.', ' ']).trim().to_owned();
    if clean.chars().count() > 120 {
        let (stem, extension) = match clean.rsplit_once('.') {
            Some((stem, extension)) if !stem.is_empty() && extension.chars().count() <= 10 => {
                (stem.to_owned(), format!(".{extension}"))
            }
            _ => (clean.clone(), String::new()),
        };
        let keep = 120 - extension.chars().count();
        clean = stem.chars().take(keep).collect::<String>() + extension.as_str();
    }
    let stem = clean
        .split('.')
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_uppercase();
    let device = matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || (stem.len() == 4
            && (stem.starts_with("COM") || stem.starts_with("LPT"))
            && stem.as_bytes()[3].is_ascii_digit());
    if clean.is_empty() {
        "attachment".to_owned()
    } else if device {
        format!("_{clean}")
    } else {
        clean
    }
}

/// The failure for what Outlook or PowerShell said.
#[cfg_attr(not(windows), allow(dead_code))]
fn failure(said: &str) -> Failure {
    let detail: String = said.trim().chars().take(600).collect();
    if detail.contains("80040154") {
        // REGDB_E_CLASSNOTREG: no `Outlook.Application` on this computer.
        Failure::new(Reason::NoOutlook, detail)
    } else if detail.is_empty() {
        Failure::new(Reason::Outlook, "Outlook did not send the mail")
    } else {
        Failure::new(Reason::Outlook, detail)
    }
}

#[cfg(windows)]
mod windows {
    use super::{failure, file_name, Failure, Mail, Reason, Sent, FOLDER_VARIABLE, SCRIPT};
    use std::path::PathBuf;
    use std::time::Duration;

    /// How long Outlook may take, starting itself included.
    const SEND_TIMEOUT: Duration = Duration::from_secs(150);

    /// The mail's folder, removed when dropped.
    struct Folder(PathBuf);

    impl Folder {
        fn create() -> std::io::Result<Self> {
            let path = std::env::temp_dir().join(format!(
                "ai-bridge-bug-report-{}",
                uuid::Uuid::new_v4().simple()
            ));
            std::fs::create_dir(&path)?;
            Ok(Self(path))
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn not_prepared(error: std::io::Error) -> Failure {
        Failure::new(
            Reason::Outlook,
            format!("the mail could not be prepared: {error}"),
        )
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

    pub(super) async fn send(mail: Mail) -> Result<Sent, Failure> {
        let folder = Folder::create().map_err(not_prepared)?;
        let mut paths = Vec::with_capacity(mail.attachments.len());
        for (index, attachment) in mail.attachments.iter().enumerate() {
            // A folder each, so two files of one name stay two files.
            let dir = folder.0.join(index.to_string());
            tokio::fs::create_dir(&dir).await.map_err(not_prepared)?;
            let path = dir.join(file_name(&attachment.name));
            tokio::fs::write(&path, &attachment.bytes)
                .await
                .map_err(not_prepared)?;
            paths.push(path.to_string_lossy().into_owned());
        }
        let request = serde_json::json!({
            "to": mail.to,
            "subject": mail.subject,
            "body": mail.body,
            "attachments": paths,
        });
        tokio::fs::write(folder.0.join("mail.json"), request.to_string())
            .await
            .map_err(not_prepared)?;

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
            .env(FOLDER_VARIABLE, &folder.0)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::piped())
            .kill_on_drop(true)
            .creation_flags(0x0800_0000); // CREATE_NO_WINDOW
        let child = command.spawn().map_err(|error| {
            Failure::new(
                Reason::Outlook,
                format!("Windows PowerShell could not be started: {error}"),
            )
        })?;
        let output = match tokio::time::timeout(SEND_TIMEOUT, child.wait_with_output()).await {
            Ok(Ok(output)) => output,
            Ok(Err(error)) => {
                return Err(Failure::new(
                    Reason::Outlook,
                    format!("Windows PowerShell failed: {error}"),
                ))
            }
            Err(_) => {
                return Err(Failure::new(
                    Reason::Outlook,
                    format!(
                        "Outlook did not answer within {} seconds",
                        SEND_TIMEOUT.as_secs()
                    ),
                ))
            }
        };
        if output.status.success() {
            return Ok(Sent {
                queued: folder.0.join("queued.txt").exists(),
            });
        }
        let said = std::fs::read_to_string(folder.0.join("error.txt"))
            .unwrap_or_else(|_| String::from_utf8_lossy(&output.stderr).into_owned());
        Err(failure(&said))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_names_are_ones_windows_takes() {
        assert_eq!(file_name("ekran görüntüsü.png"), "ekran görüntüsü.png");
        assert_eq!(file_name(r"..\..\a/b:c*?.txt"), ".._.._a_b_c__.txt");
        assert_eq!(file_name("rapor. "), "rapor");
        assert_eq!(file_name("   "), "attachment");
        assert_eq!(file_name("con.txt"), "_con.txt");
        assert_eq!(file_name("COM1"), "_COM1");
        assert_eq!(file_name("COMPUTER.txt"), "COMPUTER.txt");
        let long = format!("{}.log", "x".repeat(300));
        let short = file_name(&long);
        assert_eq!(short.chars().count(), 120);
        assert!(short.ends_with(".log"));
    }

    #[test]
    fn what_outlook_said_is_the_detail() {
        let missing = failure(
            "Retrieving the COM class factory for component with CLSID \
             {0006F03A-0000-0000-C000-000000000046} failed due to the following error: \
             80040154 Class not registered",
        );
        assert_eq!(missing.reason, Reason::NoOutlook);
        let refused = failure("  The operation failed.\r\n");
        assert_eq!(refused.reason, Reason::Outlook);
        assert_eq!(refused.detail, "The operation failed.");
        assert_eq!(failure("").detail, "Outlook did not send the mail");
    }

    #[test]
    fn the_script_reads_the_folder_from_its_variable_only() {
        assert!(SCRIPT.contains(&format!("$env:{FOLDER_VARIABLE}")));
        assert!(SCRIPT.contains("New-Object -ComObject Outlook.Application"));
        assert!(SCRIPT.contains("$item.Send()"));
    }

    #[cfg(not(windows))]
    #[tokio::test]
    async fn without_windows_nothing_is_sent() {
        let error = OutlookMailer
            .send(Mail {
                to: super::super::RECIPIENT.to_owned(),
                subject: "s".into(),
                body: "b".into(),
                attachments: Vec::new(),
            })
            .await
            .unwrap_err();
        assert_eq!(error.reason, Reason::Unsupported);
    }
}
