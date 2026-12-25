#![cfg_attr(
    all(windows, any(not(debug_assertions), feature = "custom-protocol")),
    windows_subsystem = "windows"
)]

fn main() {
    movex_desktop_lib::run()
}
