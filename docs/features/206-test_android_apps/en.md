# The agent tests Android apps on an emulator through adb

An agent asked to test a Flutter or native Android app used to work through the emulator's window on
your desktop: a screenshot of the whole screen, a guess at where a button is, a click. Buttons with
no words, such as icons, a floating action button or the bottom navigation, were hard to find that
way, and some screens could not be passed at all.

Now, when **Computer use** is on (Settings › Computer & remote access) and `adb` is on this computer, the agent
has tools that talk to the emulator or phone itself. It reads the screen as Android's accessibility
tools see it, so every element has a number and a position, icon buttons included. It taps, types,
presses keys, scrolls and starts apps through adb, and nothing on your desktop moves: the emulator's
window can be behind others or minimized, and your mouse and keyboard stay yours.

## What the agent can do

| Tool | What it does | The adb command it runs |
|------|------|------|
| `android_devices` | Lists the emulators and phones, and why one cannot be used (USB debugging not allowed, offline) | `adb devices -l` |
| `android_layout` | Lists the screen: each element with a target number, its type, label, id, state (clickable, checked, disabled, focused…) and position | `adb exec-out uiautomator dump` |
| `android_tap` | Taps a target, or a point; `long` holds it | `adb shell input tap` / `input swipe` |
| `android_type` | Types into a target or the focused field; `clear` deletes its text first, `submit` presses Enter | `adb shell input text`, `input keyevent` |
| `android_key` | Back, Home, Enter, Tab, Delete, the arrows, volume, power, or any Android key code | `adb shell input keyevent` |
| `android_swipe` | Scrolls the screen or one list in a direction, or swipes from one point to another | `adb shell input swipe` |
| `android_open_app` | Starts an installed app by its package name, `restart` from its first screen | `adb shell monkey -p <package>` |
| `android_screenshot` | The phone's own screen, not the desktop's, for pictures and anything the layout cannot name | `adb exec-out screencap -p` |

These are the commands an Android developer runs in a terminal; the agent runs nothing you could
not run yourself.

- **Each action answers with the new screen**, so one step is one reply. When the agent already
  knows several steps of a screen it sends them together and reads the screen once at the end.
- **A target belongs to one reading of the screen.** After the screen is read again, an old number
  is refused instead of landing on whatever is there now.
- **Positions** are the phone's pixels scaled to fit 800×1280, the same in the layout and the
  screenshot.
- **Several devices**: the agent names one with `device`; with one connected it needs nothing.
- **A model that reads no images** gets the phone's screenshot as a text description, as with the
  desktop's.

## A Flutter app shows its semantics

The layout lists what a Flutter app gives Android's accessibility: a `Text` or a button's label is
the element's label, a `TextField` is a text field with its hint, and `Semantics(identifier: …)`
(Flutter 3.19 and later) shows as the element's `#id`. A button with no words is listed as
`(no label)` with its position. Giving icon buttons a `tooltip` or a `Semantics` label makes them as
easy for the agent to find as they are for a screen reader. A screen drawn without semantics, a game
or a video lists nothing, and the agent uses the screenshot.

## The `/test-android-app` skill

A skill that comes with the app tells the agent how to go about it: find or start an emulator
(`flutter emulators --launch`), build and install the app (`flutter run` in the background, or
`./gradlew installDebug`), grant runtime permissions with `adb shell pm grant` before a screen asks,
go through the screens by their targets, read `adb logcat` when something fails, and turn a flow
that worked into an `integration_test` (Flutter) or an `androidTest` (native) that runs with one
command. Start it with `/test-android-app` and the flow you want tested, or just ask the agent to
test the app: it picks the skill up by itself. It is on the **Skills** tab (**Subagents &
skills** in the sidebar), with its switch.

## Good to know

- **Where adb is found**: the SDK `ANDROID_HOME` or `ANDROID_SDK_ROOT` names, the PATH, then the
  SDK's default folder (`%LOCALAPPDATA%\Android\Sdk` on Windows). Android Studio installs it. The
  tools are offered from the next message after adb appears.
- **Approval** works as for every computer-use tool: a card for each call unless **Full control of
  the computer** is on. No frame is drawn around your screens for these tools, since they do not use
  your desktop.
- **Typing is plain ASCII only.** Android's `input text` cannot type ş, ğ, ü, é or emoji, and the
  agent is told so before anything is typed. Use test data without them, or an integration test,
  whose `enterText` types anything.
- **A screen that never settles**, such as one with a spinner or a shimmer that never stops, cannot
  be read by `uiautomator`. The agent says so and can turn the device's animations off with
  `adb shell settings put global window_animation_scale 0` (and the same for
  `transition_animation_scale` and `animator_duration_scale`).
- **Claude Code and the ACP agents** get the same tools, since they use the app's computer-use
  server too.

See also [The built-in agent can use your computer](../078-built_in_agent_computer_use_and_recovery/en.md).
