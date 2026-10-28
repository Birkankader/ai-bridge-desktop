//! window_layout against real windows this test opens (`window-layout.native.test.ts`): WinForms and WPF
//! through UI Automation, and Swing through the Java Access Bridge when a JDK is on PATH. Each has a Cancel
//! button set 4 px lower than OK.
//!
//! ALL OF THESE ARE `#[ignore]`: they open windows on the real desktop (without taking the focus) and read
//! their controls. They send no input and capture no screen, and they read only the windows opened here,
//! found by title; the window in front (the user's) is never read. Run on purpose with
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
