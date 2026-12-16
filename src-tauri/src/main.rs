// Konsol penceresini release'de gizle
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    gamer_companion_browser_lib::run()
}
