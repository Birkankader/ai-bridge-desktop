//! window_layout against real windows this test opens (`window-layout.native.test.ts`): WinForms and WPF
//! through UI Automation, and Swing through the Java Access Bridge when a JDK is on PATH. Each has a Cancel
//! button set 4 px lower than OK.
//!
//! These opt-in tests open disposable windows. Layout tests find them by title without taking focus.
//! The control-sequence test activates its own form and checks its PID before listing controls. Run with
//! `bash ./scripts/build.sh desktop-test native_ -- --ignored`.
#![cfg(windows)]

use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::time::{Duration, Instant};

use ai_bridge_agent_tools::computer_use::driver::{Driver, WindowQuery};
use ai_bridge_agent_tools::computer_use::win_driver::WindowsDriver;
use ai_bridge_agent_tools::computer_use::window_layout::parse_window_tree;
use ai_bridge_agent_tools::computer_use::ComputerUse;
use ai_bridge_core::{
    cli::{Env, LiveChildren},
    mcp::client::{McpClient, StdioTransport},
};
use regex::Regex;
use serde_json::{json, Map, Value};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

fn tag() -> String {
    uuid::Uuid::new_v4().simple().to_string()[..6].to_string()
}

/// A child process that is ended when the test ends.
struct Opened(Child);

impl Drop for Opened {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn powershell(script: &str) -> Opened {
    let units: Vec<u8> = script
        .encode_utf16()
        .flat_map(|u| u.to_le_bytes())
        .collect();
    let encoded = base64::Engine::encode(&base64::engine::general_purpose::STANDARD, units);
    Opened(
        Command::new("powershell.exe")
            .args(["-NoProfile", "-NonInteractive", "-EncodedCommand", &encoded])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()
            .expect("start powershell"),
    )
}

/// A form that never takes the focus when it is shown.
fn winforms(title: &str) -> String {
    format!(
        r#"
Add-Type -AssemblyName System.Windows.Forms, System.Drawing
Add-Type -ReferencedAssemblies System.Windows.Forms -TypeDefinition 'public class QuietForm : System.Windows.Forms.Form {{ protected override bool ShowWithoutActivation {{ get {{ return true; }} }} }}'
$f = New-Object QuietForm
$f.Text = '{title}'; $f.StartPosition = 'Manual'; $f.Location = New-Object Drawing.Point(120, 120); $f.ClientSize = New-Object Drawing.Size(360, 200); $f.ShowInTaskbar = $false
$ok = New-Object Windows.Forms.Button; $ok.Text = 'OK'; $ok.Name = 'okButton'; $ok.SetBounds(20, 140, 80, 28)
$cancel = New-Object Windows.Forms.Button; $cancel.Text = 'Cancel'; $cancel.Name = 'cancelButton'; $cancel.SetBounds(110, 144, 80, 28)
$label = New-Object Windows.Forms.Label; $label.Text = 'Name'; $label.Name = 'nameLabel'; $label.SetBounds(20, 20, 60, 20)
$box = New-Object Windows.Forms.TextBox; $box.Name = 'nameBox'; $box.SetBounds(90, 20, 200, 24)
$panel = New-Object Windows.Forms.Panel; $panel.Name = 'tools'; $panel.SetBounds(20, 60, 120, 44); $panel.BorderStyle = 'FixedSingle'
$wide = New-Object Windows.Forms.Button; $wide.Text = 'Too wide'; $wide.Name = 'wideButton'; $wide.SetBounds(60, 8, 100, 28)
$panel.Controls.Add($wide)
$f.Controls.AddRange(@($ok, $cancel, $label, $box, $panel))
[Windows.Forms.Application]::Run($f)
"#
    )
}

fn wpf(title: &str) -> String {
    format!(
        r#"
Add-Type -AssemblyName PresentationFramework
$xaml = @"
<Window xmlns="http://schemas.microsoft.com/winfx/2006/xaml/presentation" Title="{title}" Width="380" Height="220" Left="520" Top="120" ShowActivated="False" ShowInTaskbar="False">
  <Canvas>
    <TextBox Canvas.Left="20" Canvas.Top="20" Width="200" Height="24" Name="nameBox" />
    <Button Canvas.Left="20" Canvas.Top="100" Width="80" Height="28" Name="okButton">OK</Button>
    <Button Canvas.Left="110" Canvas.Top="104" Width="80" Height="28" Name="cancelButton">Cancel</Button>
    <CheckBox Canvas.Left="210" Canvas.Top="60" IsChecked="True" Name="remember">Remember</CheckBox>
  </Canvas>
</Window>
"@
[void]([Windows.Markup.XamlReader]::Parse($xaml)).ShowDialog()
"#
    )
}

const SWING: &str = r#"
import javax.swing.*;
public class LayoutTest {
  public static void main(String[] args) throws Exception {
    SwingUtilities.invokeAndWait(() -> {
      JFrame f = new JFrame(args[0]);
      f.setLayout(null);
      JButton ok = new JButton("OK"); ok.setBounds(20, 20, 80, 30);
      JButton cancel = new JButton("Cancel"); cancel.setBounds(110, 24, 80, 30);
      JCheckBox remember = new JCheckBox("Remember", true); remember.setBounds(20, 70, 120, 24);
      f.add(ok); f.add(cancel); f.add(remember);
      f.setSize(320, 170); f.setLocation(920, 120); f.setFocusableWindowState(false); f.setVisible(true);
    });
    Thread.sleep(120000);
    System.exit(0);
  }
}
"#;

fn query(title: &str) -> WindowQuery {
    WindowQuery {
        title: Some(title.to_string()),
        pid: None,
        max_elements: 200,
        budget_ms: 8000,
    }
}

/// Waits until a window with this title shows up with some controls in it.
async fn wait_for(driver: &WindowsDriver, title: &str, timeout: Duration) {
    let end = Instant::now() + timeout;
    loop {
        if let Ok(raw) = driver.window_tree(&query(title)).await {
            if let Ok(tree) = parse_window_tree(&raw) {
                if tree.window.is_some() && tree.elements.len() > 1 {
                    return;
                }
            }
        }
        assert!(Instant::now() < end, "no window {title}");
        tokio::time::sleep(Duration::from_millis(300)).await;
    }
}

async fn layout(tools: &ComputerUse, window: &str) -> String {
    let args: Map<String, Value> = json!({ "window": window }).as_object().cloned().unwrap();
    let content = tools.run("window_layout", &args).await.unwrap();
    content[0]["text"].as_str().unwrap().to_string()
}

fn matches(pattern: &str, text: &str) -> bool {
    Regex::new(pattern).unwrap().is_match(text)
}

#[tokio::test]
#[ignore = "opens a window on the real desktop"]
async fn native_reads_a_winforms_window_and_finds_the_slip_and_the_cut_off_button() {
    let title = format!("AI Bridge D\u{fc}zen WinForms {}", tag());
    let _window = powershell(&winforms(&title));
    let driver = Arc::new(WindowsDriver::new().unwrap());
    wait_for(&driver, &title, Duration::from_secs(30)).await;
    let tools = ComputerUse::new(driver, false);
    let text = layout(&tools, &title["AI Bridge ".len()..]).await;
    println!("{text}");
    assert!(
        text.contains(&format!(
            "Window \"{title}\": WinForms, read through UI Automation"
        )),
        "{text}"
    );
    assert!(
        matches(
            r#"w\d+ Button "Cancel" #cancelButton sits 4 px (\(\d+(\.\d)? screen px\) )?lower than w\d+ Button "OK" #okButton"#,
            &text
        ),
        "{text}"
    );
    assert!(
        matches(
            r#"Button "Too wide" #wideButton is cut off by w\d+ Pane( "[^"]*")? #tools: \d+(\.\d)? px"#,
            &text
        ),
        "{text}"
    );
    assert!(!matches(r"nameLabel.*(lower|higher)", &text), "{text}");
}

#[tokio::test]
#[ignore = "opens a window on the real desktop"]
async fn native_reads_a_wpf_window_its_check_box_state_and_the_same_slip() {
    let title = format!("AI Bridge WPF {}", tag());
    let _window = powershell(&wpf(&title));
    let driver = Arc::new(WindowsDriver::new().unwrap());
    wait_for(&driver, &title, Duration::from_secs(30)).await;
    let tools = ComputerUse::new(driver, false);
    let text = layout(&tools, &title).await;
    println!("{text}");
    assert!(text.contains("WPF, read through UI Automation"), "{text}");
    assert!(
        matches(r#"CheckBox "Remember" #remember .*checked"#, &text),
        "{text}"
    );
    assert!(
        matches(
            r#"Button "Cancel" #cancelButton sits 4 px (\(\d+(\.\d)? screen px\) )?lower than w\d+ Button "OK" #okButton"#,
            &text
        ),
        "{text}"
    );
}

/// Targets only the form owned by this test. No keyboard or mouse input.
#[tokio::test]
#[ignore = "briefly activates a disposable WinForms window"]
async fn native_control_sequence_sets_checks_and_invokes_on_its_own_form() {
    use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};
    let title = format!("AI Bridge controls {}", tag());
    let script = winforms(&title)
        .replace(
            "$f = New-Object QuietForm",
            "$f = New-Object Windows.Forms.Form",
        )
        .replace(
            "[Windows.Forms.Application]::Run($f)",
            r#"
$ok.Add_Click({ $box.Text = 'invoked' })
$f.ShowInTaskbar = $true
$f.Add_Shown({ (New-Object -ComObject WScript.Shell).AppActivate($f.Text) | Out-Null; $f.Activate() })
[Windows.Forms.Application]::Run($f)"#,
        );
    let mut child = powershell(&script);
    let tools = ComputerUse::new(Arc::new(WindowsDriver::new().unwrap()), false);
    let until = Instant::now() + Duration::from_secs(30);
    let list = loop {
        let mut pid = 0;
        unsafe {
            GetWindowThreadProcessId(GetForegroundWindow(), Some(&mut pid));
        }
        if pid == child.0.id() {
            let result = tools.run("list_controls", &Map::new()).await.unwrap();
            let list: Value = serde_json::from_str(result[0]["text"].as_str().unwrap()).unwrap();
            if list["window"] == title
                && list["controls"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|t| t["automationId"] == "nameBox")
            {
                break list;
            }
        }
        assert!(
            child.0.try_wait().unwrap().is_none(),
            "Fixture exited early"
        );
        assert!(
            Instant::now() < until,
            "Fixture PID {} did not expose its foreground controls (foreground PID {pid})",
            child.0.id()
        );
        tokio::time::sleep(Duration::from_millis(100)).await;
    };
    let target = |id: &str| {
        list["controls"]
            .as_array()
            .unwrap()
            .iter()
            .find(|t| t["automationId"] == id)
            .unwrap()["target"]
            .clone()
    };
    let field = target("nameBox");
    let steps = json!({"snapshot":list["snapshot"],"steps":[
        {"action":"set_value","target":field,"value":"fixture"},
        {"action":"verify_value","target":field,"value":"fixture"},
        {"action":"invoke","target":target("okButton")}
    ]});
    tools
        .run("run_control_sequence", steps.as_object().unwrap())
        .await
        .unwrap();
    let verify = json!({"snapshot":list["snapshot"],"steps":[{"action":"verify_value","target":field,"value":"invoked"}]});
    // Invoke may return before WinForms handles the click.
    let until = Instant::now() + Duration::from_secs(3);
    loop {
        let result = tools
            .run("run_control_sequence", verify.as_object().unwrap())
            .await;
        if result.is_ok() {
            break;
        }
        assert!(Instant::now() < until, "{result:?}");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

async fn call(tools: &mut McpClient, name: &str, args: &Value) -> Result<String, String> {
    let reply = tools.call_tool(name, args).await.unwrap();
    let result = &reply["result"];
    let text = result["content"][0]["text"].as_str().unwrap().to_owned();
    if result["isError"] == true {
        Err(text)
    } else {
        Ok(text)
    }
}

async fn computer_use_client() -> McpClient {
    let transport = StdioTransport::new(
        env!("CARGO_BIN_EXE_ai-bridge-agent-tools").into(),
        vec!["computer-use-mcp".into()],
        Env::from_process(),
        None,
        &LiveChildren::default(),
    )
    .native();
    let mut tools = McpClient::new(Box::new(transport));
    tools.connect().await.unwrap();
    tools
}

#[tokio::test]
#[ignore = "requires an interactive Windows session; opens its form on a separate desktop"]
async fn native_app_test_fills_and_saves_on_its_own_desktop() {
    use ai_bridge_core::cli::appcontainer::Sandbox;
    use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};
    let mut tools = computer_use_client().await;
    let launch: Value = serde_json::from_str(
        &call(&mut tools, "prepare_app_test", &json!({}))
            .await
            .unwrap(),
    )
    .unwrap();
    let prefix = launch["arguments"].as_array().unwrap();
    let dir = tempfile::tempdir().unwrap();
    let receipt = dir.path().join("saved.txt");
    let title = format!("Private app test {}", tag());
    let script = wpf(&title)
        .replace("[void]([Windows.Markup.XamlReader]::Parse($xaml)).ShowDialog()", &format!(
            "$f = [Windows.Markup.XamlReader]::Parse($xaml)\n\
             $f.FindName('okButton').Add_Click({{ [void]$f.Activate(); [IO.File]::WriteAllText('{}', \"$PID|\" + $f.FindName('nameBox').Text) }})\n\
             [void]$f.ShowDialog()", ai_bridge_core::powershell::single_quoted(&receipt.to_string_lossy())));
    let diagnostic = dir.path().join("fixture-error.txt");
    let script = format!("$ErrorActionPreference = 'Stop'\ntry {{\n{script}\n}} catch {{ [IO.File]::WriteAllText('{}', ($_ | Out-String)); exit 1 }}", ai_bridge_core::powershell::single_quoted(&diagnostic.to_string_lossy()));
    let encoded = base64::Engine::encode(
        &base64::engine::general_purpose::STANDARD,
        script
            .encode_utf16()
            .flat_map(u16::to_le_bytes)
            .collect::<Vec<_>>(),
    );
    let exe = std::env::var_os("SystemRoot").unwrap();
    let shell = Path::new(&exe).join("System32/WindowsPowerShell/v1.0/powershell.exe");
    // Exercise a launcher that exits as soon as its GUI child starts.
    let spawn_form = format!("$p = New-Object Diagnostics.ProcessStartInfo; $p.FileName = Join-Path $PSHOME 'powershell.exe'; $p.Arguments = '-NoProfile -NonInteractive -STA -EncodedCommand {encoded}'; $p.UseShellExecute = $false; $p.CreateNoWindow = $true; [void][Diagnostics.Process]::Start($p)");
    let mut arguments: Vec<_> = prefix
        .iter()
        .map(|v| v.as_str().unwrap().to_owned())
        .collect();
    arguments.extend([
        "--stateless-fixture".into(),
        shell.to_string_lossy().into_owned(),
        "-NoProfile".into(),
        "-NonInteractive".into(),
        "-Command".into(),
        spawn_form,
    ]);
    // Use the supervised Windows launch used by the native command tools.
    let launcher = Sandbox::unconfined()
        .launch(
            launch["program"].as_str().unwrap().as_ref(),
            &arguments,
            false,
            &Env::from_process(),
            None,
        )
        .unwrap();
    let until = Instant::now() + Duration::from_secs(20);
    let list = loop {
        let result = call(&mut tools, "list_controls", &json!({})).await;
        if let Ok(result) = &result {
            let list: Value = serde_json::from_str(result).unwrap();
            if list["window"] == title
                && list["controls"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|c| c["automationId"] == "okButton")
            {
                break list;
            }
        }
        if let Some(status) = launcher.try_exit_code().unwrap() {
            panic!(
                "launcher exited {status:?}: {result:?}; fixture: {:?}",
                std::fs::read_to_string(&diagnostic)
            );
        }
        assert!(
            Instant::now() < until,
            "test form was not accessible: {result:?}"
        );
        tokio::time::sleep(Duration::from_millis(150)).await;
    };
    assert!(
        unsafe {
            windows::Win32::UI::WindowsAndMessaging::FindWindowW(
                windows::core::PCWSTR::null(),
                &windows::core::HSTRING::from(&title),
            )
        }
        .is_err(),
        "The form appeared on the interactive desktop"
    );
    // Invalid even on the regular desktop path, so a regression cannot type into a user's window.
    assert!(call(&mut tools, "type", &json!({}))
        .await
        .unwrap_err()
        .contains("during an app test"));
    let target = |id: &str| {
        list["controls"]
            .as_array()
            .unwrap()
            .iter()
            .find(|c| c["automationId"] == id)
            .unwrap()["target"]
            .clone()
    };
    let steps = json!({"snapshot":list["snapshot"],"steps":[
        {"action":"set_value","target":target("nameBox"),"value":"Saved in background"},
        {"action":"verify_value","target":target("nameBox"),"value":"Saved in background"},
        {"action":"invoke","target":target("okButton")}
    ]});
    call(&mut tools, "run_control_sequence", &steps)
        .await
        .unwrap();
    let until = Instant::now() + Duration::from_secs(3);
    let form_pid = loop {
        if let Ok(record) = std::fs::read_to_string(&receipt) {
            if let Some(pid) = record.strip_suffix("|Saved in background") {
                break pid.parse::<u32>().unwrap();
            }
        }
        assert!(
            Instant::now() < until,
            "Save handler did not write the field"
        );
        tokio::time::sleep(Duration::from_millis(40)).await;
    };
    let mut pid = 0;
    unsafe {
        GetWindowThreadProcessId(GetForegroundWindow(), Some(&mut pid));
    }
    assert_ne!(
        pid, form_pid,
        "The real foreground belongs to the test form"
    );
    use windows::{
        core::Owned,
        Win32::{
            Foundation::WAIT_OBJECT_0,
            System::Threading::{OpenProcess, WaitForSingleObject, PROCESS_SYNCHRONIZE},
        },
    };
    let form = unsafe { Owned::new(OpenProcess(PROCESS_SYNCHRONIZE, false, form_pid).unwrap()) };
    call(&mut tools, "finish_app_test", &json!({}))
        .await
        .unwrap();
    assert!(call(&mut tools, "run_control_sequence", &steps)
        .await
        .unwrap_err()
        .contains("Stale"));
    tools.close().await;
    assert!(
        launcher.wait_exit_code(5000).unwrap().is_some(),
        "test launcher survived close"
    );
    assert_eq!(
        unsafe { WaitForSingleObject(*form, 5000) },
        WAIT_OBJECT_0,
        "test form survived close"
    );
}

#[tokio::test]
#[ignore = "requires installed desktop apps and an interactive Windows session; both profiles are disposable"]
async fn native_app_test_keeps_installed_apps_instances_and_profiles_separate() {
    async fn start(test: &mut McpClient, exe: &Path, marker: &str) -> (Opened, std::path::PathBuf) {
        let launch: Value =
            serde_json::from_str(&call(test, "prepare_app_test", &json!({})).await.unwrap())
                .unwrap();
        let prefix = launch["arguments"].as_array().unwrap();
        let root = Path::new(prefix.last().unwrap().as_str().unwrap());
        let mut child = Opened(
            Command::new(env!("CARGO_BIN_EXE_ai-bridge-agent-tools"))
                .args(prefix.iter().map(|a| a.as_str().unwrap()))
                .arg(exe)
                .creation_flags(CREATE_NO_WINDOW)
                .stdout(Stdio::null())
                .spawn()
                .unwrap(),
        );
        let until = Instant::now() + Duration::from_secs(30);
        loop {
            let profile = std::fs::read_dir(root)
                .unwrap()
                .filter_map(Result::ok)
                .map(|e| e.path())
                .find(|p| p.join(marker).is_file());
            if let Some(profile) = profile {
                if call(test, "list_controls", &json!({})).await.is_ok() {
                    return (child, profile);
                }
            }
            assert_eq!(
                child.0.try_wait().unwrap(),
                None,
                "{} exited before opening its profile",
                exe.display()
            );
            assert!(
                Instant::now() < until,
                "{} did not create {marker} in its profile",
                exe.display()
            );
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    }

    for (base, relative, marker) in [
        (
            "ProgramFiles",
            "Google/Chrome/Application/chrome.exe",
            "Default/History",
        ),
        (
            "ProgramFiles(x86)",
            "Microsoft/Edge/Application/msedge.exe",
            "Default/History",
        ),
        (
            "LOCALAPPDATA",
            "Programs/Microsoft VS Code/Code.exe",
            "data/User/globalStorage/state.vscdb",
        ),
    ] {
        let Some(exe) = std::env::var_os(base)
            .map(|p| Path::new(&p).join(relative))
            .filter(|p| p.is_file())
        else {
            eprintln!("skipped missing {relative}");
            continue;
        };
        let mut first = computer_use_client().await;
        let (mut existing, personal) = start(&mut first, &exe, marker).await;
        let sentinel = personal.join("keep.txt");
        std::fs::write(&sentinel, b"existing session").unwrap();
        let mut test = computer_use_client().await;
        let (mut second, temporary) = start(&mut test, &exe, marker).await;
        assert_ne!(personal, temporary);
        assert!(!temporary.join("keep.txt").exists());
        call(&mut test, "finish_app_test", &json!({}))
            .await
            .unwrap();
        assert!(!temporary.exists());
        assert!(second.0.wait().is_ok());
        assert!(existing.0.try_wait().unwrap().is_none());
        // Edge can replace its first-run window between enumeration and the UIA snapshot.
        let until = Instant::now() + Duration::from_secs(5);
        while let Err(e) = call(&mut first, "list_controls", &json!({})).await {
            assert!(
                Instant::now() < until,
                "Existing instance lost its test window: {e}"
            );
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        assert_eq!(std::fs::read(sentinel).unwrap(), b"existing session");
        call(&mut first, "finish_app_test", &json!({}))
            .await
            .unwrap();
        assert!(!personal.exists());
        test.close().await;
        first.close().await;
        eprintln!("Verified two isolated instances of {relative}");
    }
}

fn java_available() -> bool {
    Command::new("java")
        .arg("-version")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

fn java(source: &Path, title: &str, with_bridge: bool) -> Opened {
    let mut command = Command::new("java");
    if with_bridge {
        command.arg(
            "-Djavax.accessibility.assistive_technologies=com.sun.java.accessibility.AccessBridge",
        );
    }
    Opened(
        command
            .arg(source)
            .arg(title)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()
            .expect("start java"),
    )
}

#[tokio::test]
#[ignore = "opens a window on the real desktop"]
async fn native_reads_a_swing_window_through_the_java_access_bridge_and_says_how_to_turn_it_on() {
    if !java_available() {
        eprintln!("skipped: no java on PATH");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("LayoutTest.java");
    std::fs::write(&source, SWING).unwrap();
    let (on, off) = (
        format!("AI Bridge Swing {}", tag()),
        format!("AI Bridge Swing off {}", tag()),
    );
    let (_a, _b) = (java(&source, &on, true), java(&source, &off, false));
    let driver = Arc::new(WindowsDriver::new().unwrap());
    wait_for(&driver, &on, Duration::from_secs(60)).await;
    let tools = ComputerUse::new(driver.clone(), false);
    let text = layout(&tools, &on).await;
    println!("{text}");
    assert!(
        text.contains("Java Swing/AWT, read through the Java Access Bridge"),
        "{text}"
    );
    assert!(
        matches(
            r#"push button "Cancel" sits 4 px (\(\d+(\.\d)? screen px\) )?lower than w\d+ push button "OK""#,
            &text
        ),
        "{text}"
    );
    assert!(
        matches(r#"check box "Remember" .*checked"#, &text),
        "{text}"
    );
    // Without the bridge switched on in that Java only the frame is there, and the answer says what to do.
    let end = Instant::now() + Duration::from_secs(30);
    let off_text = loop {
        let candidate = layout(&tools, &off).await;
        if candidate.contains("jabswitch -enable") || Instant::now() > end {
            break candidate;
        }
        tokio::time::sleep(Duration::from_millis(500)).await;
    };
    println!("{off_text}");
    assert!(off_text.contains("jabswitch -enable"), "{off_text}");
}

#[tokio::test]
#[ignore = "reads the open windows' titles of the real desktop"]
async fn native_a_title_nobody_has_lists_the_open_windows() {
    let driver = Arc::new(WindowsDriver::new().unwrap());
    let tools = ComputerUse::new(driver, false);
    let missing = format!("no such window {}", tag());
    // The answer lists the user's window titles; it is checked, never printed.
    let text = layout(&tools, &missing).await;
    assert!(
        text.starts_with(&format!("No window's title contains \"{missing}\".")),
        "unexpected answer"
    );
}
