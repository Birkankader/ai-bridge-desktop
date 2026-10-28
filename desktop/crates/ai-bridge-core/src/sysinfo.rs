//! What About shows: the OS, the browser engine and the `claude` version.
//!
//! Ports `backend/src/core/os-info.ts` + `os-release.ts` + `client-info.ts` and the CLI version probe of
//! `handlers/getVersion.ts`. Each platform is resolved from the source that actually identifies it
//! (`sw_vers`, `/etc/os-release`, the Windows version), and every path degrades to a plain
//! `<os>` string rather than failing.
//!
//! The OS probes are injectable ([`OsProbes`]): the real ones start `sw_vers`, `cmd /C ver` and
//! `reg query` or read `/etc/os-release`; a test hands in canned output, so nothing here depends on
//! the machine it runs on (ADR section 5.5). The `claude` version is the CLI module's job
//! ([`crate::cli::version`]): it resolves the binary through the augmented PATH and the same launch
//! plan as any other start. [`parse_cli_version`] stays here with the other output parsers.

use async_trait::async_trait;
use std::time::Duration;
use tokio::io::AsyncReadExt;
use tokio::process::Command;

const EXEC_TIMEOUT: Duration = Duration::from_secs(3);

/// How the OS line of About is read from the machine. The production implementation is
/// [`SystemProbes`].
#[async_trait]
pub trait OsProbes: Send + Sync {
    /// Run `program` with `args` and return what it printed on stdout; `None` on any failure
    /// (cannot start, non-zero exit, timeout).
    async fn capture(&self, program: &str, args: &[&str]) -> Option<String>;

    /// The text of a file; `None` when it cannot be read.
    async fn read_text(&self, path: &str) -> Option<String>;
}

/// The real probes.
#[derive(Debug, Clone, Copy, Default)]
pub struct SystemProbes;

#[async_trait]
impl OsProbes for SystemProbes {
    async fn capture(&self, program: &str, args: &[&str]) -> Option<String> {
        run_capture(program, args, EXEC_TIMEOUT).await
    }

    async fn read_text(&self, path: &str) -> Option<String> {
        tokio::fs::read_to_string(path).await.ok()
    }
}

/// Run a program and capture stdout; `None` on any failure or timeout. No console window flashes
/// on Windows.
async fn run_capture(program: &str, args: &[&str], timeout: Duration) -> Option<String> {
    let mut command = Command::new(program);
    command
        .args(args)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .kill_on_drop(true);
    #[cfg(windows)]
    command.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    let mut child = command.spawn().ok()?;
    let mut stdout = child.stdout.take()?;
    let read = async {
        let mut text = String::new();
        stdout.read_to_string(&mut text).await.ok()?;
        let status = child.wait().await.ok()?;
        status.success().then_some(text)
    };
    tokio::time::timeout(timeout, read).await.ok().flatten()
}

// ─── OS ────────────────────────────────────────────────────────────────────────────────────

/// Parse `sw_vers` output into `macOS 26.5.2 (25F84)`.
pub fn format_sw_vers(stdout: &str) -> Option<String> {
    let mut product_name = None;
    let mut product_version = None;
    let mut build = None;
    for line in stdout.lines() {
        let Some((key, value)) = line.split_once(':') else {
            continue;
        };
        let value = value.trim().to_owned();
        match key.trim() {
            "ProductName" => product_name = Some(value),
            "ProductVersion" => product_version = Some(value),
            "BuildVersion" => build = Some(value),
            _ => {}
        }
    }
    let version = product_version?;
    // "macOS" on modern releases, "Mac OS X" on older ones: trust what the machine reports.
    let name = product_name.unwrap_or_else(|| "macOS".to_owned());
    Some(match build {
        Some(build) => format!("{name} {version} ({build})"),
        None => format!("{name} {version}"),
    })
}

fn unquote_os_release(raw: &str) -> String {
    let value = raw.trim();
    let mut chars = value.chars();
    if let (Some(first), Some(last)) = (chars.next(), value.chars().last()) {
        if value.len() >= 2 && (first == '"' || first == '\'') && last == first {
            // Backslash escapes are resolved inside quotes only.
            let inner = &value[1..value.len() - 1];
            let mut out = String::new();
            let mut escaped = false;
            for c in inner.chars() {
                if escaped {
                    out.push(c);
                    escaped = false;
                } else if c == '\\' {
                    escaped = true;
                } else {
                    out.push(c);
                }
            }
            return out;
        }
    }
    value.to_owned()
}

/// `PRETTY_NAME`, else `NAME` + `VERSION`/`VERSION_ID`, else the literal `Linux`. `None` when the
/// file holds none of our keys (so the next location is tried).
pub fn format_os_release(contents: &str) -> Option<String> {
    let (mut pretty, mut name, mut version, mut version_id) = (None, None, None, None);
    for line in contents.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let value = unquote_os_release(value);
        if key.trim().is_empty() || value.is_empty() {
            continue;
        }
        match key.trim() {
            "PRETTY_NAME" => pretty = Some(value),
            "NAME" => name = Some(value),
            "VERSION" => version = Some(value),
            "VERSION_ID" => version_id = Some(value),
            _ => {}
        }
    }
    if let Some(pretty) = pretty {
        return Some(pretty);
    }
    if name.is_none() && version.is_none() && version_id.is_none() {
        return None;
    }
    let name = name.unwrap_or_else(|| "Linux".to_owned());
    Some(match version.or(version_id) {
        Some(version) => format!("{name} {version}"),
        None => name,
    })
}

/// `Windows 11 Pro (10.0.26100)`: the descriptive name only when it carries letters and is not
/// simply the build again; the build is always present.
pub fn format_windows(descriptive: &str, build: &str) -> String {
    let descriptive = descriptive.trim();
    let use_descriptive =
        descriptive.chars().any(|c| c.is_ascii_alphabetic()) && !descriptive.contains(build);
    if use_descriptive {
        format!("{descriptive} ({build})")
    } else {
        format!("Windows {build}")
    }
}

/// `Microsoft Windows [Version 10.0.26300.1234]` -> `10.0.26300`
pub fn windows_release_from_ver(output: &str) -> Option<String> {
    let start = output.find("Version")? + "Version".len();
    let version: String = output[start..]
        .trim_start()
        .chars()
        .take_while(|c| c.is_ascii_digit() || *c == '.')
        .collect();
    let parts: Vec<&str> = version.split('.').collect();
    (parts.len() >= 3).then(|| parts[..3].join("."))
}

fn kernel_fallback() -> String {
    std::env::consts::OS.to_owned()
}

/// The operating system family the OS line is written for. Passed explicitly so every branch is
/// testable with canned output on one machine.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OsKind {
    Windows,
    MacOs,
    Linux,
}

impl OsKind {
    pub const fn current() -> Self {
        if cfg!(windows) {
            OsKind::Windows
        } else if cfg!(target_os = "macos") {
            OsKind::MacOs
        } else {
            OsKind::Linux
        }
    }
}

async fn windows_info(probes: &dyn OsProbes) -> String {
    let cmd = std::env::var("ComSpec").unwrap_or_else(|_| "cmd.exe".to_owned());
    let release = probes
        .capture(&cmd, &["/C", "ver"])
        .await
        .and_then(|out| windows_release_from_ver(&out));
    let Some(release) = release else {
        return kernel_fallback();
    };
    let build: u32 = release
        .rsplit('.')
        .next()
        .and_then(|b| b.parse().ok())
        .unwrap_or(0);
    let product = probes
        .capture(
            "reg.exe",
            &[
                "query",
                r"HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion",
                "/v",
                "ProductName",
            ],
        )
        .await
        .and_then(|out| {
            out.lines()
                .find(|l| l.contains("ProductName"))
                .and_then(|l| l.split("REG_SZ").nth(1))
                .map(|name| name.trim().to_owned())
        })
        .unwrap_or_default();
    // The registry still says "Windows 10 ..." on Windows 11; the build number is the truth.
    let descriptive = if build >= 22000 {
        product.replacen("Windows 10", "Windows 11", 1)
    } else {
        product
    };
    format_windows(&descriptive, &release)
}

/// A human-readable OS identifier for About and bug reports, for `kind` and the given probes.
/// Never fails: every path degrades to the plain OS name.
pub async fn os_info_for(kind: OsKind, probes: &dyn OsProbes) -> String {
    match kind {
        OsKind::Windows => windows_info(probes).await,
        OsKind::MacOs => match probes.capture("/usr/bin/sw_vers", &[]).await {
            Some(out) => format_sw_vers(&out).unwrap_or_else(kernel_fallback),
            None => kernel_fallback(),
        },
        OsKind::Linux => {
            for path in ["/etc/os-release", "/usr/lib/os-release"] {
                if let Some(contents) = probes.read_text(path).await {
                    if let Some(name) = format_os_release(&contents) {
                        return name;
                    }
                }
            }
            kernel_fallback()
        }
    }
}

/// [`os_info_for`] for the OS this runs on.
pub async fn os_info(probes: &dyn OsProbes) -> String {
    os_info_for(OsKind::current(), probes).await
}

// ─── The engine the window runs on ─────────────────────────────────────────────────────────

/// Reduce a user agent to `Name Version`, or `None` when it cannot be identified.
///
/// Edge's user agent contains `Chrome` and Chrome's contains `Safari`, so the more specific
/// product is tested first. The OS in a user agent is ignored on purpose: Apple freezes macOS at
/// `10_15_7`, so the OS line comes from [`os_info`].
pub fn format_browser_from_user_agent(user_agent: &str) -> Option<String> {
    let token = |marker: &str, name: &str| -> Option<String> {
        let rest = user_agent.split(marker).nth(1)?;
        let version: String = rest
            .chars()
            .take_while(|c| c.is_ascii_digit() || *c == '.')
            .collect();
        (!version.is_empty()).then(|| format!("{name} {version}"))
    };
    token("Edg/", "Edge")
        .or_else(|| token("EdgA/", "Edge"))
        .or_else(|| token("OPR/", "Opera"))
        .or_else(|| token("Firefox/", "Firefox"))
        .or_else(|| token("Chrome/", "Chrome"))
        .or_else(|| {
            user_agent
                .contains("Safari/")
                .then(|| token("Version/", "Safari"))
                .flatten()
        })
}

/// The "IDE / Browser" row of About: the engine's name and version, the raw user agent when it
/// cannot be read, `None` when the window has not reported one.
pub fn format_client_info(user_agent: &str) -> Option<String> {
    let raw = user_agent.trim();
    if raw.is_empty() {
        return None;
    }
    Some(format_browser_from_user_agent(raw).unwrap_or_else(|| raw.to_owned()))
}

// ─── The claude CLI ────────────────────────────────────────────────────────────────────────

/// First `[\d.]+` of `claude --version` output (`2.1.300 (Claude Code)` -> `2.1.300`), else the
/// trimmed output. A CLI that ran and printed nothing answers `Some("")`, as `raw` did in Node
/// (`match ? match[0] : raw`); `None` is for a probe that did not run, which is the caller's.
pub fn parse_cli_version(raw: &str) -> Option<String> {
    let raw = crate::sessions::js::js_trim(raw);
    let numeric: String = raw
        .chars()
        .take_while(|c| c.is_ascii_digit() || *c == '.')
        .collect();
    Some(if numeric.is_empty() {
        raw.to_owned()
    } else {
        numeric
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sw_vers_becomes_product_version_and_build() {
        let out = "ProductName:\t\tmacOS\nProductVersion:\t\t26.5.2\nBuildVersion:\t\t25F84\n";
        assert_eq!(format_sw_vers(out).as_deref(), Some("macOS 26.5.2 (25F84)"));
        assert_eq!(
            format_sw_vers("ProductName: Mac OS X\nProductVersion: 10.15.7").as_deref(),
            Some("Mac OS X 10.15.7")
        );
        assert_eq!(
            format_sw_vers("ProductVersion: 14.1\n").as_deref(),
            Some("macOS 14.1")
        );
        assert_eq!(format_sw_vers("garbage"), None);
    }

    #[test]
    fn os_release_prefers_pretty_name_and_rebuilds_from_name_and_version() {
        assert_eq!(
            format_os_release(
                "NAME=\"Ubuntu\"\nPRETTY_NAME=\"Ubuntu 24.04.1 LTS\"\nVERSION_ID=\"24.04\"\n"
            )
            .as_deref(),
            Some("Ubuntu 24.04.1 LTS")
        );
        assert_eq!(
            format_os_release("# comment\nNAME=Fedora\nVERSION=\"41 (Workstation Edition)\"\n")
                .as_deref(),
            Some("Fedora 41 (Workstation Edition)")
        );
        assert_eq!(format_os_release("NAME=Arch\n").as_deref(), Some("Arch"));
        assert_eq!(
            format_os_release("VERSION_ID=1\n").as_deref(),
            Some("Linux 1")
        );
        assert_eq!(format_os_release("FOO=bar\n"), None);
        assert_eq!(
            format_os_release("PRETTY_NAME='It\\'s \\\"odd\\\"'\n").as_deref(),
            Some("It's \"odd\"")
        );
    }

    #[test]
    fn windows_shows_the_name_only_when_it_adds_something() {
        assert_eq!(
            format_windows("Windows 11 Pro", "10.0.26100"),
            "Windows 11 Pro (10.0.26100)"
        );
        assert_eq!(
            format_windows("10.0.26100", "10.0.26100"),
            "Windows 10.0.26100"
        );
        assert_eq!(format_windows("", "10.0.26100"), "Windows 10.0.26100");
    }

    #[test]
    fn the_windows_build_comes_out_of_ver() {
        assert_eq!(
            windows_release_from_ver("\r\nMicrosoft Windows [Version 10.0.26300.1234]\r\n")
                .as_deref(),
            Some("10.0.26300")
        );
        assert_eq!(windows_release_from_ver("nothing"), None);
        assert_eq!(windows_release_from_ver("Version 10.0"), None);
    }

    #[test]
    fn user_agents_reduce_to_name_and_version() {
        let edge = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/141.0.0.0 Safari/537.36 Edg/141.0.3537.71";
        assert_eq!(
            format_browser_from_user_agent(edge).as_deref(),
            Some("Edge 141.0.3537.71")
        );
        let chrome = "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/149.0.7827.55 Safari/537.36";
        assert_eq!(
            format_browser_from_user_agent(chrome).as_deref(),
            Some("Chrome 149.0.7827.55")
        );
        let safari = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/17.4 Safari/605.1.15";
        assert_eq!(
            format_browser_from_user_agent(safari).as_deref(),
            Some("Safari 17.4")
        );
        let firefox = "Mozilla/5.0 (X11; Linux x86_64; rv:130.0) Gecko/20100101 Firefox/130.0";
        assert_eq!(
            format_browser_from_user_agent(firefox).as_deref(),
            Some("Firefox 130.0")
        );
        assert_eq!(format_browser_from_user_agent("curl/8"), None);
    }

    #[test]
    fn client_info_falls_back_to_the_raw_value_and_is_none_when_empty() {
        assert_eq!(format_client_info("  "), None);
        assert_eq!(
            format_client_info("AI Bridge/1").as_deref(),
            Some("AI Bridge/1")
        );
        assert_eq!(
            format_client_info("Foo Chrome/1.2 Bar").as_deref(),
            Some("Chrome 1.2")
        );
    }

    #[test]
    fn cli_version_takes_the_leading_number() {
        assert_eq!(
            parse_cli_version("2.1.300 (Claude Code)\n").as_deref(),
            Some("2.1.300")
        );
        assert_eq!(
            parse_cli_version("claude 2.1").as_deref(),
            Some("claude 2.1")
        );
        // It ran and printed nothing: an empty version, not a missing one.
        assert_eq!(parse_cli_version("  \n").as_deref(), Some(""));
        assert_eq!(parse_cli_version("").as_deref(), Some(""));
        assert_eq!(
            parse_cli_version("\u{FEFF}2.0.1\n").as_deref(),
            Some("2.0.1")
        );
    }

    /// Canned machine: answers by the program and arguments it is asked, records the questions.
    #[derive(Default)]
    struct Canned {
        outputs: Vec<(&'static str, &'static str)>,
        files: Vec<(&'static str, &'static str)>,
        asked: std::sync::Mutex<Vec<String>>,
    }

    #[async_trait]
    impl OsProbes for Canned {
        async fn capture(&self, program: &str, args: &[&str]) -> Option<String> {
            let line = std::iter::once(program)
                .chain(args.iter().copied())
                .collect::<Vec<_>>()
                .join(" ");
            self.asked.lock().unwrap().push(line.clone());
            self.outputs
                .iter()
                .find(|(needle, _)| line.contains(needle))
                .map(|(_, out)| (*out).to_owned())
        }

        async fn read_text(&self, path: &str) -> Option<String> {
            self.asked.lock().unwrap().push(format!("read {path}"));
            self.files
                .iter()
                .find(|(file, _)| *file == path)
                .map(|(_, text)| (*text).to_owned())
        }
    }

    const VER_26300: &str = "\r\nMicrosoft Windows [Version 10.0.26300.1234]\r\n";
    const REG_WINDOWS_10_PRO: &str = "\r\nHKEY_LOCAL_MACHINE\\SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion\r\n    ProductName    REG_SZ    Windows 10 Pro\r\n\r\n";

    #[tokio::test]
    async fn windows_combines_ver_and_the_registry_product_name() {
        let machine = Canned {
            outputs: vec![("ver", VER_26300), ("ProductName", REG_WINDOWS_10_PRO)],
            ..Canned::default()
        };
        // Build 26300 is Windows 11 although the registry still says 10.
        assert_eq!(
            os_info_for(OsKind::Windows, &machine).await,
            "Windows 11 Pro (10.0.26300)"
        );
        let asked = machine.asked.lock().unwrap().clone();
        assert!(asked[0].ends_with("/C ver"), "{asked:?}");
        assert!(asked[1].starts_with("reg.exe query"), "{asked:?}");
    }

    #[tokio::test]
    async fn windows_10_keeps_its_registry_name() {
        let machine = Canned {
            outputs: vec![
                ("ver", "Microsoft Windows [Version 10.0.19045.5000]"),
                ("ProductName", REG_WINDOWS_10_PRO),
            ],
            ..Canned::default()
        };
        assert_eq!(
            os_info_for(OsKind::Windows, &machine).await,
            "Windows 10 Pro (10.0.19045)"
        );
    }

    #[tokio::test]
    async fn windows_without_a_product_name_shows_the_build() {
        let machine = Canned {
            outputs: vec![("ver", VER_26300)],
            ..Canned::default()
        };
        assert_eq!(
            os_info_for(OsKind::Windows, &machine).await,
            "Windows 10.0.26300"
        );
    }

    #[tokio::test]
    async fn windows_without_ver_output_is_the_plain_os_name() {
        assert_eq!(
            os_info_for(OsKind::Windows, &Canned::default()).await,
            std::env::consts::OS
        );
    }

    #[tokio::test]
    async fn macos_reads_sw_vers() {
        let machine = Canned {
            outputs: vec![(
                "sw_vers",
                "ProductName:\t\tmacOS\nProductVersion:\t\t26.5.2\nBuildVersion:\t\t25F84\n",
            )],
            ..Canned::default()
        };
        assert_eq!(
            os_info_for(OsKind::MacOs, &machine).await,
            "macOS 26.5.2 (25F84)"
        );
        assert_eq!(
            os_info_for(OsKind::MacOs, &Canned::default()).await,
            std::env::consts::OS
        );
    }

    #[tokio::test]
    async fn linux_reads_os_release_then_falls_back_to_the_usr_lib_copy() {
        let primary = Canned {
            files: vec![("/etc/os-release", "PRETTY_NAME=\"Ubuntu 24.04.1 LTS\"\n")],
            ..Canned::default()
        };
        assert_eq!(
            os_info_for(OsKind::Linux, &primary).await,
            "Ubuntu 24.04.1 LTS"
        );

        let fallback = Canned {
            files: vec![("/usr/lib/os-release", "NAME=Fedora\nVERSION=\"41\"\n")],
            ..Canned::default()
        };
        assert_eq!(os_info_for(OsKind::Linux, &fallback).await, "Fedora 41");
        assert_eq!(
            os_info_for(OsKind::Linux, &Canned::default()).await,
            std::env::consts::OS
        );
    }

    #[tokio::test]
    async fn the_real_probes_report_a_failure_as_none_rather_than_an_error() {
        // Nothing of this machine is assumed: only that a missing program and a missing file
        // answer `None` instead of failing.
        let real = SystemProbes;
        assert_eq!(
            real.capture("definitely-not-a-real-program-xyz-4711", &[])
                .await,
            None
        );
        assert_eq!(
            real.read_text("/definitely/not/a/file/xyz-4711").await,
            None
        );
    }
}
