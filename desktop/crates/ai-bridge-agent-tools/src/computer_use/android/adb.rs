//! The `adb` program of the Android SDK's platform tools: where it is, how it is run, and what
//! `adb devices -l` and `wm size` print.

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use ai_bridge_core::cli::{locator::which, Env, Platform};
use async_trait::async_trait;

use crate::computer_use::driver::ScreenSize;

/// One adb call may take this long. `uiautomator dump` alone waits up to 10 s for the screen to
/// settle, and a tool call has 60 s in all.
const CALL_LIMIT: Duration = Duration::from_secs(25);
/// What an error message keeps of adb's own output.
const MAX_MESSAGE: usize = 2000;

/// Runs adb with the given arguments; `Ok` is what it printed on stdout. A test seam.
#[async_trait]
pub trait Adb: Send + Sync {
    async fn run(&self, args: &[String]) -> Result<Vec<u8>, String>;
}

/// Where adb is, as Flutter and Android Studio look for it: the SDK the environment names, the
/// PATH, then the SDK's default folder.
pub fn find(env: &Env) -> Option<PathBuf> {
    let program = if cfg!(windows) { "adb.exe" } else { "adb" };
    let in_sdk = |sdk: &Path| {
        let candidate = sdk.join("platform-tools").join(program);
        candidate.is_file().then_some(candidate)
    };
    for variable in ["ANDROID_HOME", "ANDROID_SDK_ROOT"] {
        if let Some(found) = env
            .get_non_empty(variable)
            .and_then(|sdk| in_sdk(Path::new(sdk)))
        {
            return Some(found);
        }
    }
    if let Some(found) = which("adb", env, Platform::current()) {
        return Some(found);
    }
    let default_sdk = if cfg!(windows) {
        env.get_non_empty("LOCALAPPDATA")
            .map(|local| Path::new(local).join("Android").join("Sdk"))
    } else if cfg!(target_os = "macos") {
        env.get_non_empty("HOME")
            .map(|home| Path::new(home).join("Library").join("Android").join("sdk"))
    } else {
        env.get_non_empty("HOME")
            .map(|home| Path::new(home).join("Android").join("Sdk"))
    };
    default_sdk.as_deref().and_then(in_sdk)
}

/// The adb found on this computer.
pub struct SystemAdb {
    program: PathBuf,
    server: tokio::sync::OnceCell<()>,
}

impl SystemAdb {
    pub fn new(program: PathBuf) -> Self {
        Self {
            program,
            server: tokio::sync::OnceCell::new(),
        }
    }

    fn command(&self) -> tokio::process::Command {
        let mut command = tokio::process::Command::new(&self.program);
        command.stdin(Stdio::null()).kill_on_drop(true);
        #[cfg(windows)]
        command.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
        command
    }

    /// `adb start-server`, with nothing to read: a server that a call starts inherits that call's
    /// output, and a pipe the server holds would not end until the server does.
    async fn start_server(&self) {
        let mut command = self.command();
        command
            .arg("start-server")
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        let _ = tokio::time::timeout(CALL_LIMIT, command.status()).await;
    }
}

#[async_trait]
impl Adb for SystemAdb {
    async fn run(&self, args: &[String]) -> Result<Vec<u8>, String> {
        self.server.get_or_init(|| self.start_server()).await;
        let mut command = self.command();
        command
            .args(args)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let child = command
            .spawn()
            .map_err(|error| format!("Could not start {}: {error}", self.program.display()))?;
        let output = tokio::time::timeout(CALL_LIMIT, child.wait_with_output())
            .await
            .map_err(|_| {
                format!(
                    "adb {} did not finish in {} s.",
                    args.join(" "),
                    CALL_LIMIT.as_secs()
                )
            })?
            .map_err(|error| error.to_string())?;
        if output.status.success() {
            return Ok(output.stdout);
        }
        let mut message = String::from_utf8_lossy(&output.stderr).trim().to_string();
        let stdout = String::from_utf8_lossy(&output.stdout);
        if !stdout.trim().is_empty() {
            if !message.is_empty() {
                message.push('\n');
            }
            message.push_str(stdout.trim());
        }
        if message.is_empty() {
            message = format!("adb {} failed ({})", args.join(" "), output.status);
        }
        Err(clip(&message))
    }
}

pub fn clip(message: &str) -> String {
    if message.chars().count() <= MAX_MESSAGE {
        return message.to_string();
    }
    let kept: String = message.chars().take(MAX_MESSAGE).collect();
    format!("{kept}…")
}

/// One line of `adb devices -l`.
#[derive(Debug, Clone, PartialEq)]
pub struct Device {
    pub serial: String,
    /// `device` when it can be used; else `unauthorized`, `offline`, `no permissions` and the like.
    pub state: String,
    /// The `key:value` words after the state (`model`, `product`, `device`, `transport_id`).
    pub details: Vec<(String, String)>,
}

impl Device {
    pub fn ready(&self) -> bool {
        self.state == "device"
    }

    pub fn detail(&self, key: &str) -> Option<&str> {
        self.details
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.as_str())
    }

    /// The serial with the model, and what to do when it cannot be used.
    pub fn describe(&self) -> String {
        let mut out = self.serial.clone();
        let mut about = Vec::new();
        if let Some(model) = self.detail("model") {
            about.push(model.replace('_', " "));
        }
        if self.serial.starts_with("emulator-") {
            about.push("emulator".to_string());
        }
        if !about.is_empty() {
            out.push_str(&format!(" ({})", about.join(", ")));
        }
        out.push_str(": ");
        out.push_str(&match self.state.as_str() {
            "device" => "ready".to_string(),
            "unauthorized" => {
                "unauthorized: allow USB debugging in the dialog on the device's screen".to_string()
            }
            "offline" => "offline: wait until it has started, or reconnect it".to_string(),
            other => other.to_string(),
        });
        out
    }
}

fn is_detail(word: &str) -> bool {
    match word.split_once(':') {
        Some((key, value)) => {
            !key.is_empty()
                && !value.is_empty()
                && key.bytes().all(|b| b.is_ascii_lowercase() || b == b'_')
        }
        None => false,
    }
}

/// The devices `adb devices -l` lists. Its header and the daemon's own lines (`* daemon …`) are
/// left out.
pub fn parse_devices(output: &str) -> Vec<Device> {
    output
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('*') && !line.starts_with("List of"))
        .filter_map(|line| {
            let mut words = line.split_whitespace();
            let serial = words.next()?.to_string();
            let rest: Vec<&str> = words.collect();
            let first_detail = rest
                .iter()
                .position(|word| is_detail(word))
                .unwrap_or(rest.len());
            let state = rest[..first_detail].join(" ");
            if state.is_empty() {
                return None;
            }
            let details = rest[first_detail..]
                .iter()
                .filter_map(|word| word.split_once(':'))
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .collect();
            Some(Device {
                serial,
                state,
                details,
            })
        })
        .collect()
}

pub const NO_DEVICE: &str = "No Android device or emulator is connected. Start an emulator (Android Studio's Device Manager, `flutter emulators --launch <id>` or `emulator -avd <name>`) or plug in a phone with USB debugging on, then try again.";

/// The device a call is for: the one named, or the only one ready.
pub fn choose(devices: &[Device], wanted: Option<&str>) -> Result<String, String> {
    if let Some(wanted) = wanted {
        return match devices.iter().find(|d| d.serial == wanted) {
            Some(device) if device.ready() => Ok(device.serial.clone()),
            Some(device) => Err(format!("{} cannot be used now.", device.describe())),
            None if devices.is_empty() => Err(NO_DEVICE.to_string()),
            None => Err(format!(
                "No device {wanted} is connected. Connected: {}.",
                list(devices)
            )),
        };
    }
    let ready: Vec<&Device> = devices.iter().filter(|d| d.ready()).collect();
    match ready.as_slice() {
        [one] => Ok(one.serial.clone()),
        [] if devices.is_empty() => Err(NO_DEVICE.to_string()),
        [] => Err(format!(
            "No connected device can be used now: {}.",
            list(devices)
        )),
        _ => Err(format!(
            "Several devices are connected: {}. Pass the serial of one as device.",
            list(devices)
        )),
    }
}

fn list(devices: &[Device]) -> String {
    devices
        .iter()
        .map(Device::describe)
        .collect::<Vec<_>>()
        .join("; ")
}

/// The display size `wm size` prints, in its natural orientation: the override when one is set,
/// since input and the screen's elements are in that size.
pub fn parse_wm_size(output: &str) -> Option<ScreenSize> {
    let size_after = |label: &str| {
        output.lines().find_map(|line| {
            let (_, size) = line.trim().split_once(label)?;
            let (width, height) = size.trim().split_once('x')?;
            Some(ScreenSize {
                width: width.trim().parse().ok().filter(|w: &i64| *w > 0)?,
                height: height.trim().parse().ok().filter(|h: &i64| *h > 0)?,
            })
        })
    };
    size_after("Override size:").or_else(|| size_after("Physical size:"))
}

#[cfg(test)]
mod tests {
    use super::*;

    const DEVICES: &str = "* daemon not running; starting now at tcp:5037\n* daemon started successfully\nList of devices attached\nemulator-5554          device product:sdk_gphone64_x86_64 model:sdk_gphone64_x86_64 device:emu64xa transport_id:1\nR58M123ABC             unauthorized usb:1-1 transport_id:2\n0123456789AB           no permissions (missing udev rules? user is in the plugdev group); see [http://developer.android.com/tools/device.html] usb:1-2 transport_id:3\n\n";

    #[test]
    fn reads_every_device_with_its_state_and_details() {
        let devices = parse_devices(DEVICES);
        assert_eq!(devices.len(), 3);
        assert_eq!(devices[0].serial, "emulator-5554");
        assert_eq!(devices[0].state, "device");
        assert_eq!(devices[0].detail("model"), Some("sdk_gphone64_x86_64"));
        assert_eq!(devices[0].detail("transport_id"), Some("1"));
        assert_eq!(devices[1].state, "unauthorized");
        assert_eq!(devices[1].detail("usb"), Some("1-1"));
        assert!(devices[2]
            .state
            .starts_with("no permissions (missing udev rules?"));
        assert_eq!(devices[2].detail("usb"), Some("1-2"));
        assert_eq!(
            devices[0].describe(),
            "emulator-5554 (sdk gphone64 x86 64, emulator): ready"
        );
        assert_eq!(
            devices[1].describe(),
            "R58M123ABC: unauthorized: allow USB debugging in the dialog on the device's screen"
        );
    }

    #[test]
    fn an_empty_list_has_no_devices() {
        assert!(parse_devices("List of devices attached\n\n").is_empty());
    }

    #[test]
    fn picks_the_only_ready_device_or_says_why_it_cannot() {
        let devices = parse_devices(DEVICES);
        assert_eq!(choose(&devices, None).unwrap(), "emulator-5554");
        assert_eq!(
            choose(&devices, Some("emulator-5554")).unwrap(),
            "emulator-5554"
        );
        let refused = choose(&devices, Some("R58M123ABC")).unwrap_err();
        assert!(refused.contains("allow USB debugging"), "{refused}");
        let missing = choose(&devices, Some("emulator-5556")).unwrap_err();
        assert!(
            missing.starts_with("No device emulator-5556 is connected. Connected: emulator-5554"),
            "{missing}"
        );
        assert_eq!(choose(&[], None).unwrap_err(), NO_DEVICE);
        assert_eq!(choose(&[], Some("emulator-5554")).unwrap_err(), NO_DEVICE);
        let none_ready = choose(&devices[1..2], None).unwrap_err();
        assert!(
            none_ready.starts_with("No connected device can be used now: R58M123ABC"),
            "{none_ready}"
        );
        let mut two = devices.clone();
        two[1].state = "device".into();
        let several = choose(&two, None).unwrap_err();
        assert!(
            several.starts_with("Several devices are connected"),
            "{several}"
        );
        assert!(
            several.ends_with("Pass the serial of one as device."),
            "{several}"
        );
    }

    #[test]
    fn the_override_size_wins_over_the_physical_one() {
        assert_eq!(
            parse_wm_size("Physical size: 1080x2400\n"),
            Some(ScreenSize {
                width: 1080,
                height: 2400
            })
        );
        assert_eq!(
            parse_wm_size("Physical size: 1080x2400\r\nOverride size: 720x1600\r\n"),
            Some(ScreenSize {
                width: 720,
                height: 1600
            })
        );
        assert_eq!(parse_wm_size("error: closed"), None);
    }

    #[test]
    fn finds_adb_in_the_sdk_the_environment_names() {
        let sdk = tempfile::tempdir().unwrap();
        let tools = sdk.path().join("platform-tools");
        std::fs::create_dir_all(&tools).unwrap();
        let program = tools.join(if cfg!(windows) { "adb.exe" } else { "adb" });
        std::fs::write(&program, b"").unwrap();
        let mut env = Env::default();
        env.set("ANDROID_HOME", sdk.path().to_string_lossy());
        env.set("PATH", "");
        assert_eq!(find(&env), Some(program));
        let mut nothing = Env::default();
        nothing.set("PATH", "");
        nothing.set("HOME", sdk.path().join("none").to_string_lossy());
        nothing.set("LOCALAPPDATA", sdk.path().join("none").to_string_lossy());
        assert_eq!(find(&nothing), None);
    }
}
