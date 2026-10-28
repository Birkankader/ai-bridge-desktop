//! The Windows launcher quoting against a real `cmd.exe` and a real batch launcher.
//!
//! The only evidence that the quoting is right: the line is parsed twice, by `cmd /c` and again
//! when the launcher expands `%*`, so a unit test of the string proves nothing about what the
//! program receives. Port of the "real cmd.exe" suite of `win-exec.test.ts`; the launcher runs the
//! fake CLI in its argv-echo mode where the Node test ran `node argv.cjs`.
#![cfg(windows)]

mod cli_support;

use ai_bridge_core::cli::{CliChild, Env, SpawnError, SpawnSpec};
use cli_support::*;
use serde_json::Value;
use std::path::PathBuf;

/// A directory containing a space (the launcher path itself needs quoting) with `fake.cmd` in it.
struct Launcher {
    scratch: Scratch,
    batch: PathBuf,
}

fn launcher() -> Launcher {
    let scratch = Scratch::new();
    let dir = scratch.join("with space");
    std::fs::create_dir_all(&dir).unwrap();
    let batch = dir.join("fake.cmd");
    std::fs::write(
        &batch,
        format!("@\"{FAKE_CLAUDE}\" --fake-echo-argv %*\r\n"),
    )
    .unwrap();
    Launcher { scratch, batch }
}

fn never(launcher: &Launcher, n: u32) -> PathBuf {
    launcher.scratch.join(&format!("never-{n}.txt"))
}

fn cases(launcher: &Launcher) -> Vec<String> {
    let mut cases = strings(&[
        r#"{"command":"npx","args":["-y","pkg"],"env":{"K":"a & echo INJECTED & b"}}"#,
        r#"{"env":{"K":"x & echo INJECTED2"}}"#,
        "claude.ai Gmail",
        "aib spaced",
        "",
        "C:\\path with space\\",
        "trail\\",
        "a\"b",
        "a\\\"b",
        "a b\\\\",
        "paren (x) | y > z < w ^ caret",
        "Ünïcødé ışık",
        "plain",
        "a&b",
        "a|b",
        "a>b",
        "a<b",
        "!VAR!",
        "semi;colon,comma",
        "star*q?[x]",
        "`tick`",
        "it's",
        "tab\there",
        "--flag=value with space",
        "-s",
    ]);
    // Not data, an attack: if any layer leaves `&` live this creates the sentinel file.
    cases.push(format!(
        "x\" & type nul > \"{}\" & \"",
        never(launcher, 1).display()
    ));
    cases.push(format!(
        "x & type nul > \"{}\"",
        never(launcher, 2).display()
    ));
    cases
}

async fn run(command: &str, args: Vec<String>) -> Result<(Value, Option<i32>), SpawnError> {
    let mut child = CliChild::spawn(SpawnSpec::new(command, args).env(process_env()))?;
    let mut stdout = child.take_stdout().unwrap();
    let mut events = Vec::new();
    while let Some(event) = stdout.next().await {
        events.push(event);
    }
    let exit = child.wait().await;
    Ok((events.into_iter().next().unwrap_or(Value::Null), exit.code))
}

fn as_strings(value: &Value) -> Vec<String> {
    value
        .as_array()
        .expect("the argv echo is a JSON array")
        .iter()
        .map(|v| v.as_str().expect("a string").to_owned())
        .collect()
}

#[tokio::test]
async fn round_trips_every_argument_exactly_through_a_cmd_launcher_in_a_directory_with_a_space() {
    let launcher = launcher();
    let input = cases(&launcher);
    let (echoed, code) = run(launcher.batch.to_str().unwrap(), input.clone())
        .await
        .unwrap();
    assert_eq!(code, Some(0));
    assert_eq!(as_strings(&echoed), input);
    // Had any layer left an `&` live, cmd.exe would have created these files.
    assert!(!never(&launcher, 1).exists());
    assert!(!never(&launcher, 2).exists());
}

#[tokio::test]
async fn round_trips_the_same_arguments_through_the_exe_route() {
    let launcher = launcher();
    let mut args = strings(&["--fake-echo-argv"]);
    args.extend(cases(&launcher));
    let (echoed, code) = run(FAKE_CLAUDE, args.clone()).await.unwrap();
    assert_eq!(code, Some(0));
    assert_eq!(as_strings(&echoed), args[1..]);
}

#[tokio::test]
async fn keeps_percent_literal_on_the_exe_route_though_the_cmd_route_refuses_it() {
    let launcher = launcher();
    let (echoed, _) = run(
        FAKE_CLAUDE,
        strings(&["--fake-echo-argv", "%PATH%", "100%"]),
    )
    .await
    .unwrap();
    assert_eq!(as_strings(&echoed), strings(&["%PATH%", "100%"]));

    let refused = run(launcher.batch.to_str().unwrap(), strings(&["%PATH%"])).await;
    let error = refused.expect_err("the cmd route refuses a percent sign");
    assert!(matches!(error, SpawnError::Refused(_)));
    assert!(error.to_string().contains('%'));
}

#[tokio::test]
async fn keeps_the_arguments_that_follow_an_argument_with_a_trailing_backslash() {
    let launcher = launcher();
    let input = strings(&["mcp", "remove", "C:\\dir with space\\", "-s", "project"]);
    let (echoed, _) = run(launcher.batch.to_str().unwrap(), input.clone())
        .await
        .unwrap();
    assert_eq!(as_strings(&echoed), input);
}

// `--settings <file>` with a path full of characters cmd.exe cares about, through both launcher
// shapes. The Node module passed `"%AI_BRIDGE_CLI_SETTINGS_FILE%"` instead; here the path itself
// is quoted by the launch plan.
#[tokio::test]
async fn a_settings_path_with_spaces_unicode_and_ampersands_reaches_both_launcher_kinds_intact() {
    use ai_bridge_core::cli::LaunchSettingsFile;
    let launcher = launcher();
    let parent = launcher.scratch.join("ai-bridge settings ç & (x)");
    std::fs::create_dir_all(&parent).unwrap();
    let settings = LaunchSettingsFile::create_in(
        &parent,
        serde_json::json!({ "env": { "A": "1" } })
            .as_object()
            .unwrap(),
    )
    .unwrap();
    let mut args = settings.args();
    args.push("-p".into());

    let (via_cmd, _) = run(launcher.batch.to_str().unwrap(), args.clone())
        .await
        .unwrap();
    assert_eq!(as_strings(&via_cmd), args);

    let mut native_args = strings(&["--fake-echo-argv"]);
    native_args.extend(args.clone());
    let (via_exe, _) = run(FAKE_CLAUDE, native_args).await.unwrap();
    assert_eq!(as_strings(&via_exe), args);
    assert!(settings.path().exists());
}

#[tokio::test]
async fn an_unresolved_bare_name_takes_the_legacy_shape_and_refuses_operators() {
    // No such program: cmd.exe starts and reports it; the point here is that a hostile argument
    // never gets that far.
    let error = run("definitely-not-installed-claude", strings(&["a&b"]))
        .await
        .expect_err("refused before anything runs");
    assert!(matches!(error, SpawnError::Refused(_)));
    assert!(error.to_string().contains("#2"));
    let _ = Env::new();
}

// A TEMP path holding a `%` cannot be passed to a `.cmd` launcher at all (`cmd.exe` expands
// `%VAR%` even inside quotes, so the launch plan refuses it). The Node module avoided that with
// `"%AI_BRIDGE_CLI_SETTINGS_FILE%"`; here the settings file leaves such a TEMP for the data
// directory, and the path that results goes through a real `cmd.exe` and batch launcher intact.
#[tokio::test]
async fn a_temp_path_with_a_percent_sign_does_not_block_a_cmd_launcher() {
    use ai_bridge_core::cli::LaunchSettingsFile;
    let launcher = launcher();
    let temp = launcher.scratch.join("100% of the temp");
    std::fs::create_dir_all(&temp).unwrap();
    let data = launcher.scratch.join("data dir & (x)");
    let launch = serde_json::json!({ "env": { "A": "1" } });
    let launch = launch.as_object().unwrap();

    // The problem: a file left in that TEMP is a path the `.cmd` route refuses.
    let in_temp = LaunchSettingsFile::create_in(&temp, launch).unwrap();
    let error = run(launcher.batch.to_str().unwrap(), in_temp.args())
        .await
        .expect_err("a '%' in the settings path is refused on the cmd route");
    assert!(matches!(error, SpawnError::Refused(_)));
    assert!(error.to_string().contains('%'));

    // The fix: the same call the chat makes, with that TEMP, writes under the data directory.
    let settings = LaunchSettingsFile::create_for(&temp, Some(&data), launch).unwrap();
    assert!(settings.path().starts_with(data.join("cli-settings")));
    assert!(!settings.path().to_string_lossy().contains('%'));
    assert!(settings.path().exists());
    let mut args = settings.args();
    args.push("-p".into());

    let (via_cmd, code) = run(launcher.batch.to_str().unwrap(), args.clone())
        .await
        .unwrap();
    assert_eq!(code, Some(0));
    assert_eq!(as_strings(&via_cmd), args);

    let mut native_args = strings(&["--fake-echo-argv"]);
    native_args.extend(args.clone());
    let (via_exe, _) = run(FAKE_CLAUDE, native_args).await.unwrap();
    assert_eq!(as_strings(&via_exe), args);
}
