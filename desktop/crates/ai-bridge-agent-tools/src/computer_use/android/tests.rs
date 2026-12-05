//! The Android tools against a fake adb: what each tool asks adb to run, and what it answers.
//! Nothing here starts adb or touches a device.

use std::sync::atomic::{AtomicUsize, Ordering};

use async_trait::async_trait;
use base64::Engine as _;

use super::*;
use crate::computer_use::server::DescribeImages;

type Answer = Box<dyn Fn(&str) -> Option<Result<Vec<u8>, String>> + Send + Sync>;

/// Records each call as its words joined by spaces; `answer` decides first, then the usual device.
struct FakeAdb {
    calls: Mutex<Vec<String>>,
    answer: Answer,
}

#[async_trait]
impl Adb for FakeAdb {
    async fn run(&self, args: &[String]) -> Result<Vec<u8>, String> {
        let joined = args.join(" ");
        self.calls.lock().unwrap().push(joined.clone());
        if let Some(answer) = (self.answer)(&joined) {
            return answer;
        }
        usual(&joined)
    }
}

/// One emulator showing the Flutter login screen of the layout tests.
fn usual(joined: &str) -> Result<Vec<u8>, String> {
    if joined == "devices -l" {
        return Ok(b"List of devices attached\nemulator-5554          device product:sdk_gphone64 model:Pixel_7 transport_id:1\n\n".to_vec());
    }
    if joined.ends_with("shell wm size") {
        return Ok(b"Physical size: 1080x2400\n".to_vec());
    }
    if joined.ends_with("exec-out uiautomator dump /dev/tty") {
        return Ok(super::layout::tests::LOGIN.as_bytes().to_vec());
    }
    if joined.contains(" shell input ") || joined.contains(" shell am force-stop ") {
        return Ok(Vec::new());
    }
    Err(format!("unexpected adb call: {joined}"))
}

fn android(answer: Answer) -> (Android, Arc<FakeAdb>) {
    let adb = Arc::new(FakeAdb {
        calls: Mutex::new(Vec::new()),
        answer,
    });
    (Android::new(adb.clone()), adb)
}

fn plain() -> (Android, Arc<FakeAdb>) {
    android(Box::new(|_| None))
}

struct Described {
    scale: Mutex<Option<f64>>,
}

#[async_trait]
impl DescribeImages for Described {
    async fn describe(
        &self,
        images: &[ImageAttachment],
        options: &SummaryOptions,
    ) -> Result<Vec<String>, String> {
        assert_eq!(images.len(), 1);
        *self.scale.lock().unwrap() = options.scale;
        Ok(vec!["Text \"Go\" at 10,20.".into()])
    }
}

fn nothing_described() -> Described {
    Described {
        scale: Mutex::new(None),
    }
}

fn args(value: Value) -> Args {
    value.as_object().unwrap().clone()
}

async fn call(android: &Android, name: &str, arguments: Value) -> Result<String, String> {
    let described = nothing_described();
    let look = Look {
        text_screenshots: false,
        describe: &described,
    };
    let result = android.call(name, &args(arguments), look).await?;
    Ok(result[0]["text"].as_str().unwrap().to_string())
}

/// The calls that act on the device, without the device list, the size and the reads.
fn actions(adb: &FakeAdb) -> Vec<String> {
    adb.calls
        .lock()
        .unwrap()
        .iter()
        .filter(|c| c.contains(" shell input ") || c.contains(" monkey ") || c.contains(" am "))
        .cloned()
        .collect()
}

#[tokio::test(start_paused = true)]
async fn the_layout_lists_the_screen_in_the_pixels_the_tools_take() {
    let (android, adb) = plain();
    let layout = call(&android, "android_layout", json!({})).await.unwrap();
    let lines: Vec<&str> = layout.lines().collect();
    assert_eq!(
        lines[0],
        "Android screen of emulator-5554, 1080x2400 shown at 576x1280. App in front: com.example.shop."
    );
    assert_eq!(
        lines[1],
        "Positions are x,y in these 576x1280 pixels, which every android_ tool takes. A target stands for its element until the screen is read again."
    );
    assert_eq!(
        lines[5],
        r##"4. Button "Sign in & go" #login_button, clickable, disabled, at 288,971 (box 32,939 512x64)"##
    );
    assert_eq!(lines.len(), 10);
    assert_eq!(
        *adb.calls.lock().unwrap(),
        vec![
            "devices -l",
            "-s emulator-5554 shell wm size",
            "-s emulator-5554 exec-out uiautomator dump /dev/tty",
        ]
    );
}

#[tokio::test(start_paused = true)]
async fn a_tap_on_a_target_taps_its_middle_and_reads_the_screen_again() {
    let (android, adb) = plain();
    call(&android, "android_layout", json!({})).await.unwrap();
    let answer = call(&android, "android_tap", json!({"target": 6}))
        .await
        .unwrap();
    assert!(
        answer.starts_with(
            "Tapped target 6, CheckBox \"Remember me\".\n\nAndroid screen of emulator-5554"
        ),
        "{answer}"
    );
    assert!(answer.contains("\n9. View \"Welcome back\""), "{answer}");
    assert_eq!(
        actions(&adb),
        vec!["-s emulator-5554 shell input tap 540 1050"]
    );
    // The screen was read again, so the numbers of the first layout are gone.
    let stale = call(&android, "android_tap", json!({"target": 6}))
        .await
        .unwrap_err();
    assert_eq!(
        stale,
        "Target 6 is from an earlier layout, and the screen has been read again since: its targets are 9-16."
    );
    let missing = call(&android, "android_tap", json!({"target": 40}))
        .await
        .unwrap_err();
    assert_eq!(
        missing,
        "The latest layout has no target 40: its targets are 9-16."
    );
}

#[tokio::test(start_paused = true)]
async fn layout_false_keeps_the_targets_for_the_next_step_of_a_batch() {
    let (android, adb) = plain();
    call(&android, "android_layout", json!({})).await.unwrap();
    let first = call(
        &android,
        "android_tap",
        json!({"target": 2, "layout": false}),
    )
    .await
    .unwrap();
    assert_eq!(first, "Tapped target 2, EditText \"E-mail\".");
    let second = call(
        &android,
        "android_tap",
        json!({"target": 4, "long": true, "layout": false}),
    )
    .await
    .unwrap();
    assert_eq!(second, "Long-pressed target 4, Button \"Sign in & go\".");
    assert_eq!(
        actions(&adb),
        vec![
            "-s emulator-5554 shell input tap 540 680",
            "-s emulator-5554 shell input swipe 540 1820 540 1820 800",
        ]
    );
}

#[tokio::test(start_paused = true)]
async fn a_point_is_in_the_pixels_of_the_latest_read() {
    let (android, adb) = plain();
    let before = call(&android, "android_tap", json!({"x": 10, "y": 10}))
        .await
        .unwrap_err();
    assert!(
        before.starts_with("Read the screen with android_layout or android_screenshot first"),
        "{before}"
    );
    call(&android, "android_layout", json!({})).await.unwrap();
    let outside = call(&android, "android_tap", json!({"x": 576, "y": 10}))
        .await
        .unwrap_err();
    assert_eq!(outside, "(576, 10) is outside the 576x1280 screen");
    call(
        &android,
        "android_tap",
        json!({"x": 288, "y": 640, "layout": false}),
    )
    .await
    .unwrap();
    assert_eq!(
        actions(&adb),
        vec!["-s emulator-5554 shell input tap 540 1200"]
    );
    let both = call(
        &android,
        "android_tap",
        json!({"x": 1, "y": 1, "target": 1}),
    )
    .await
    .unwrap_err();
    assert_eq!(both, "Pass a target or x and y, not both.");
}

#[tokio::test(start_paused = true)]
async fn typing_taps_the_field_clears_it_and_quotes_the_text_for_the_device_shell() {
    let (android, adb) = plain();
    call(&android, "android_layout", json!({})).await.unwrap();
    let answer = call(
        &android,
        "android_type",
        json!({"target": 3, "text": "it's me\nok", "clear": true, "submit": true, "layout": false}),
    )
    .await
    .unwrap();
    assert_eq!(
        answer,
        "Tapped target 3, EditText \"•••\". Deleted its 3 characters. Typed 10 characters. Pressed enter."
    );
    assert_eq!(
        actions(&adb),
        vec![
            "-s emulator-5554 shell input tap 540 880",
            "-s emulator-5554 shell input keyevent 123",
            "-s emulator-5554 shell input keyevent 67 67 67",
            "-s emulator-5554 shell input text 'it'\\''s%sme'",
            "-s emulator-5554 shell input keyevent 66",
            "-s emulator-5554 shell input text 'ok'",
            "-s emulator-5554 shell input keyevent 66",
        ]
    );
}

#[tokio::test(start_paused = true)]
async fn text_the_device_cannot_type_is_refused_before_anything_runs() {
    let (android, adb) = plain();
    let refused = call(&android, "android_type", json!({"text": "Şifre: güçlü"}))
        .await
        .unwrap_err();
    assert_eq!(
        refused,
        "Android's input command types only plain ASCII characters, and the text has Ş ü ç. Type text without them, or give the field its value another way (a test, or the app's own data)."
    );
    let clear = call(
        &android,
        "android_type",
        json!({"text": "a", "clear": true}),
    )
    .await
    .unwrap_err();
    assert_eq!(clear, "clear needs the target whose text to delete.");
    assert!(adb.calls.lock().unwrap().is_empty());
}

#[tokio::test(start_paused = true)]
async fn keys_have_names_and_android_keycodes() {
    let (android, adb) = plain();
    for key in ["back", "Enter", "KEYCODE_DPAD_CENTER", "187"] {
        call(
            &android,
            "android_key",
            json!({"key": key, "layout": false}),
        )
        .await
        .unwrap();
    }
    assert_eq!(
        actions(&adb),
        vec![
            "-s emulator-5554 shell input keyevent 4",
            "-s emulator-5554 shell input keyevent 66",
            "-s emulator-5554 shell input keyevent KEYCODE_DPAD_CENTER",
            "-s emulator-5554 shell input keyevent 187",
        ]
    );
    let unknown = call(&android, "android_key", json!({"key": "rm -rf"}))
        .await
        .unwrap_err();
    assert!(
        unknown.starts_with("Not an Android key: rm -rf."),
        "{unknown}"
    );
}

#[tokio::test(start_paused = true)]
async fn a_swipe_scrolls_against_the_finger_on_the_screen_or_in_an_element() {
    let (android, adb) = plain();
    call(&android, "android_layout", json!({})).await.unwrap();
    let down = call(
        &android,
        "android_swipe",
        json!({"direction": "down", "layout": false}),
    )
    .await
    .unwrap();
    assert_eq!(down, "Scrolled down.");
    let right = call(
        &android,
        "android_swipe",
        json!({"direction": "right", "target": 1, "layout": false}),
    )
    .await
    .unwrap();
    assert_eq!(right, "Scrolled right in target 1, View \"Welcome back\".");
    call(
        &android,
        "android_swipe",
        json!({"start_x": 288, "start_y": 1000, "x": 288, "y": 200, "duration_ms": 50, "layout": false}),
    )
    .await
    .unwrap();
    assert_eq!(
        actions(&adb),
        vec![
            "-s emulator-5554 shell input swipe 540 1680 540 720 300",
            "-s emulator-5554 shell input swipe 732 360 348 360 300",
            "-s emulator-5554 shell input swipe 540 1875 540 375 100",
        ]
    );
    let both = call(
        &android,
        "android_swipe",
        json!({"direction": "up", "x": 1, "y": 1}),
    )
    .await
    .unwrap_err();
    assert_eq!(
        both,
        "Pass a direction, or start_x, start_y, x and y, not both."
    );
}

#[tokio::test(start_paused = true)]
async fn an_app_starts_by_its_package_and_a_missing_one_says_so() {
    let (android, adb) = android(Box::new(|joined| {
        joined.contains(" monkey -p ").then(|| {
            if joined.contains("com.example.shop") {
                Ok(b"Events injected: 1\n".to_vec())
            } else {
                Err("** No activities found to run, monkey aborted.".into())
            }
        })
    }));
    let started = call(
        &android,
        "android_open_app",
        json!({"package": "com.example.shop", "restart": true}),
    )
    .await
    .unwrap();
    assert!(
        started.starts_with("Restarted com.example.shop.\n\nAndroid screen of"),
        "{started}"
    );
    assert_eq!(
        actions(&adb),
        vec![
            "-s emulator-5554 shell am force-stop com.example.shop",
            "-s emulator-5554 shell monkey -p com.example.shop -c android.intent.category.LAUNCHER 1",
        ]
    );
    let missing = call(
        &android,
        "android_open_app",
        json!({"package": "com.example.none"}),
    )
    .await
    .unwrap_err();
    assert_eq!(
        missing,
        "com.example.none has no app to start on emulator-5554: is it installed? flutter run, flutter install or adb install puts it there."
    );
    let injected = call(
        &android,
        "android_open_app",
        json!({"package": "x; reboot"}),
    )
    .await
    .unwrap_err();
    assert!(injected.starts_with("package must be"), "{injected}");
}

#[tokio::test(start_paused = true)]
async fn several_devices_need_a_serial() {
    let (android, _) = android(Box::new(|joined| {
        (joined == "devices -l").then(|| {
            Ok(b"List of devices attached\nemulator-5554 device model:Pixel_7\nemulator-5556 device model:Pixel_Tablet\n".to_vec())
        })
    }));
    let listed = call(&android, "android_devices", json!({})).await.unwrap();
    assert_eq!(
        listed,
        "emulator-5554 (Pixel 7, emulator): ready\nemulator-5556 (Pixel Tablet, emulator): ready"
    );
    let unsure = call(&android, "android_layout", json!({}))
        .await
        .unwrap_err();
    assert!(
        unsure.starts_with("Several devices are connected"),
        "{unsure}"
    );
    assert!(call(
        &android,
        "android_layout",
        json!({"device": "emulator-5556"})
    )
    .await
    .unwrap()
    .starts_with("Android screen of emulator-5556"));
}

#[tokio::test(start_paused = true)]
async fn without_a_device_the_tools_say_how_to_start_one() {
    let (android, _) = android(Box::new(|joined| {
        (joined == "devices -l").then(|| Ok(b"List of devices attached\n\n".to_vec()))
    }));
    assert_eq!(
        call(&android, "android_devices", json!({})).await.unwrap(),
        adb::NO_DEVICE
    );
    assert_eq!(
        call(&android, "android_layout", json!({}))
            .await
            .unwrap_err(),
        adb::NO_DEVICE
    );
}

#[tokio::test(start_paused = true)]
async fn a_dump_that_cannot_go_to_the_terminal_goes_through_a_file() {
    let (android, adb) = android(Box::new(|joined| {
        if joined.ends_with("exec-out uiautomator dump /dev/tty") {
            return Some(Ok(
                b"java.io.FileNotFoundException: /dev/tty: open failed: EACCES\n".to_vec(),
            ));
        }
        if joined.ends_with("shell uiautomator dump /data/local/tmp/ai-bridge-window.xml") {
            return Some(Ok(
                b"UI hierchary dumped to: /data/local/tmp/ai-bridge-window.xml\n".to_vec(),
            ));
        }
        if joined.ends_with("exec-out cat /data/local/tmp/ai-bridge-window.xml") {
            return Some(Ok(super::layout::tests::LOGIN.as_bytes().to_vec()));
        }
        joined
            .ends_with("shell rm -f /data/local/tmp/ai-bridge-window.xml")
            .then(|| Ok(Vec::new()))
    }));
    let layout = call(&android, "android_layout", json!({})).await.unwrap();
    assert!(layout.contains("1. View \"Welcome back\""), "{layout}");
    assert_eq!(
        adb.calls.lock().unwrap()[3..],
        [
            "-s emulator-5554 shell uiautomator dump /data/local/tmp/ai-bridge-window.xml",
            "-s emulator-5554 exec-out cat /data/local/tmp/ai-bridge-window.xml",
            "-s emulator-5554 shell rm -f /data/local/tmp/ai-bridge-window.xml",
        ]
    );
}

#[tokio::test(start_paused = true)]
async fn a_screen_that_never_settles_is_not_read_twice_and_an_action_still_reports_itself() {
    let (android, adb) = android(Box::new(|joined| {
        joined
            .ends_with("exec-out uiautomator dump /dev/tty")
            .then(|| Ok(b"ERROR: could not get idle state.\n".to_vec()))
    }));
    assert_eq!(
        call(&android, "android_layout", json!({}))
            .await
            .unwrap_err(),
        NOT_SETTLED
    );
    let pressed = call(&android, "android_key", json!({"key": "back"}))
        .await
        .unwrap();
    assert_eq!(
        pressed,
        format!("Pressed back. The screen could not be read afterwards: {NOT_SETTLED}")
    );
    let dumps = adb
        .calls
        .lock()
        .unwrap()
        .iter()
        .filter(|c| c.contains("uiautomator"))
        .count();
    assert_eq!(dumps, 2);
}

#[tokio::test(start_paused = true)]
async fn an_empty_screen_is_read_once_more() {
    let reads = Arc::new(AtomicUsize::new(0));
    let counted = reads.clone();
    let (android, _) = android(Box::new(move |joined| {
        if !joined.ends_with("exec-out uiautomator dump /dev/tty") {
            return None;
        }
        if counted.fetch_add(1, Ordering::SeqCst) == 0 {
            return Some(Ok(br#"<?xml version='1.0' ?><hierarchy rotation="0"><node class="android.view.View" package="com.example.shop" bounds="[0,0][1080,2400]"/></hierarchy>"#.to_vec()));
        }
        None
    }));
    let layout = call(&android, "android_layout", json!({})).await.unwrap();
    assert!(layout.contains("1. View \"Welcome back\""), "{layout}");
    assert_eq!(reads.load(Ordering::SeqCst), 2);
}

/// A PNG of one colour, `width` x `height`.
fn png(width: u32, height: u32) -> Vec<u8> {
    let picture = image::RgbImage::from_pixel(width, height, image::Rgb([20, 120, 200]));
    let mut out = std::io::Cursor::new(Vec::new());
    picture.write_to(&mut out, image::ImageFormat::Png).unwrap();
    out.into_inner()
}

#[tokio::test(start_paused = true)]
async fn the_screenshot_is_the_devices_own_scaled_to_the_tools_pixels() {
    let (android, adb) = android(Box::new(|joined| {
        joined
            .ends_with("exec-out screencap -p")
            .then(|| Ok(png(1600, 1000)))
    }));
    let described = nothing_described();
    let shot = android
        .call(
            "android_screenshot",
            &Args::new(),
            Look {
                text_screenshots: false,
                describe: &described,
            },
        )
        .await
        .unwrap();
    assert_eq!(shot[0]["type"], "image");
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(shot[0]["data"].as_str().unwrap())
        .unwrap();
    let decoded = image::load_from_memory(&bytes).unwrap();
    assert_eq!((decoded.width(), decoded.height()), (1280, 800));
    assert_eq!(
        shot[1]["text"],
        "Android screen of emulator-5554, 1600x1000 shown at 1280x800. Use these pixel coordinates for the android_ tools."
    );
    // The screenshot's pixels are what a point is now in.
    call(
        &android,
        "android_tap",
        json!({"x": 640, "y": 400, "layout": false}),
    )
    .await
    .unwrap();
    assert_eq!(
        actions(&adb),
        vec!["-s emulator-5554 shell input tap 800 500"]
    );
}

#[tokio::test(start_paused = true)]
async fn a_model_that_reads_no_images_gets_the_screen_in_words() {
    let (android, _) = android(Box::new(|joined| {
        joined
            .ends_with("exec-out screencap -p")
            .then(|| Ok(png(400, 800)))
    }));
    let described = nothing_described();
    let shot = android
        .call(
            "android_screenshot",
            &Args::new(),
            Look {
                text_screenshots: true,
                describe: &described,
            },
        )
        .await
        .unwrap();
    assert_eq!(shot.len(), 1);
    assert_eq!(
        shot[0]["text"],
        "Text \"Go\" at 10,20.\nAndroid screen of emulator-5554, 400x800 shown at 400x800. The positions above are in these pixels, which the android_ tools take."
    );
    assert_eq!(*described.scale.lock().unwrap(), Some(1.0));
}

#[test]
fn the_tools_are_listed_with_a_screenshot_for_either_kind_of_model() {
    let names: Vec<String> = tools(false)
        .iter()
        .map(|t| t["name"].as_str().unwrap().to_string())
        .collect();
    assert_eq!(
        names,
        [
            "android_devices",
            "android_layout",
            "android_screenshot",
            "android_tap",
            "android_type",
            "android_key",
            "android_swipe",
            "android_open_app",
        ]
    );
    assert!(names.iter().all(|name| owns(name)));
    assert!(!owns("screenshot"));
    assert_eq!(tools(true)[2]["description"], SCREENSHOT_AS_TEXT);
    assert_eq!(tools(false)[2]["description"], SCREENSHOT);
}

#[test]
fn package_names_and_view_sizes() {
    assert!(valid_package("com.example.shop"));
    assert!(valid_package("dev.flutter.my_app2"));
    assert!(!valid_package("shop"));
    assert!(!valid_package("com.example.shop;reboot"));
    assert!(!valid_package("com.1example"));
    assert_eq!(
        view_size(ScreenSize {
            width: 1080,
            height: 2400
        }),
        ScreenSize {
            width: 576,
            height: 1280
        }
    );
    assert_eq!(
        view_size(ScreenSize {
            width: 2560,
            height: 1600
        }),
        ScreenSize {
            width: 1280,
            height: 800
        }
    );
    assert_eq!(
        view_size(ScreenSize {
            width: 400,
            height: 800
        }),
        ScreenSize {
            width: 400,
            height: 800
        }
    );
}
