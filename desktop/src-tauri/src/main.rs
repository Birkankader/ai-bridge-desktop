// A release build is a GUI program: no console window behind it on Windows.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    ai_bridge_desktop_lib::run();
}
