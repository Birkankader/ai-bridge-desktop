---
name: test-android-app
description: Use when the user asks to run, try or test an Android app (Flutter, Kotlin or Java) on an emulator or a phone. Gets a device and the app onto it, goes through the screens with the android_ tools by their elements instead of desktop screenshots, and turns a flow that works into an integration test that repeats it.
argument-hint: "[the flow or screen to test]"
---

# Test an Android app

Drive the device through adb, never through the emulator's window on the desktop. The android_ tools read the screen as accessibility tools see it, so every button has a target and a position, icon buttons included, and nothing of the user's desktop is touched. They are offered only when adb is found; without them, say that the Android SDK Platform-Tools are missing (Android Studio installs them, or set ANDROID_HOME) and stop.

## 1. Get a device and the app on it

- `android_devices` (or `adb devices -l`) lists what is connected. With none, `flutter emulators` lists the emulators and `flutter emulators --launch <id>` starts one (`emulator -list-avds` and `emulator -avd <name>` without Flutter). It has booted when `adb -s <serial> shell getprop sys.boot_completed` prints `1`.
- With several devices, pass `device` to every android_ tool and `-d <serial>` (Flutter) or `-s <serial>` (adb) to every command.
- Find the package name: `applicationId` in `android/app/build.gradle(.kts)` of a Flutter project, `app/build.gradle(.kts)` of a native one.
- Flutter: `flutter run -d <serial>` builds, installs and starts the app and keeps running for hot reload, so start it as a background process (`start_process`) and read its output until it says the app is running; do not wait on it as a command. For a build alone: `flutter build apk --debug`, then `adb -s <serial> install -r build/app/outputs/flutter-apk/app-debug.apk`.
- Native: `./gradlew installDebug` (`gradlew.bat` on Windows), then `android_open_app`.
- Runtime permissions: grant them before the screen asks, `adb -s <serial> shell pm grant <package> android.permission.CAMERA` (or install with `adb install -g -r …` for all of them). A system permission dialog can also be tapped: its elements are listed with `[com.android.permissioncontroller]`.

## 2. Go through the screens

- Start every screen with `android_layout`. Each line is a target number, the element's type, its label, `#id` (a native resource id, or a Flutter `Semantics(identifier: …)`), its state and `at x,y`.
- Act by target: `android_tap`, `android_type` (with `target`, `clear` to replace the text, `submit` to press Enter), `android_key` (`back`, `enter`), `android_swipe` with a `direction` (on a list's target to scroll that list), `android_open_app` with `restart` to begin again from the first screen.
- Each action answers with the new layout, so read it before the next step and use its targets: a target of an earlier layout is refused. When you already know several steps of one screen, send them in one reply with `"layout": false` on all but the last.
- An element listed as `(no label)` is a button with no words, usually an icon. Tell it apart by its position or with `android_screenshot`, and suggest a `tooltip` or a `Semantics` label for it in your report.
- `android_screenshot` is for what the layout cannot name: images, colours, a canvas, a game, a WebView without accessibility. Its pixels are the same as the layout's.
- `android_type` types plain ASCII only. For other characters (ş, ğ, ü, é, emoji) use test data without them, or enter the text in an integration test (`tester.enterText`).
- When a layout says the screen did not settle, an animation keeps running. Turn the device's animations off for the session: `adb -s <serial> shell settings put global window_animation_scale 0`, the same for `transition_animation_scale` and `animator_duration_scale`; tell the user, and set them back to `1` when done.
- When something goes wrong, read the app's log: the `flutter run` output, or `adb -s <serial> logcat -d -t 300`, and `adb -s <serial> logcat -b crash -d` for a crash. Check what you expect after each step from the new layout's words, not from the step having run.

## 3. Make the flow repeatable

A flow that worked by hand is worth an integration test, so the next run is one command. Ask before adding test files or changing app code.

- Flutter: the `integration_test` package (`dev_dependencies: integration_test: sdk: flutter`). One file per flow under `integration_test/`, starting with `IntegrationTestWidgetsFlutterBinding.ensureInitialized();`, pumping the app's `main` widget, and finding widgets with `find.byKey(const Key('login_button'))`, `find.text('Sign in')` or `find.bySemanticsLabel('Sign in')`. Read the widget code first and use the keys it already has; where a widget has none, propose adding a `Key`. Run it with `flutter test integration_test/<flow>_test.dart -d <serial>`.
- An integration test cannot tap the system's own dialogs: grant permissions with adb before the run, or use the project's Patrol setup if it has one.
- Native: Espresso or UI Automator tests under `app/src/androidTest/`, run with `./gradlew connectedDebugAndroidTest`.
- Run the test once against the working app and once with the expected text changed, so you have seen it fail.

## Report

The device and build you used, the flow step by step with what each screen showed, what failed with the words on that screen and the log lines around it, the commands that run the tests you added, and the elements that need a label or a key.
