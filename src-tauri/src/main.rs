//! Starts the app. Everything else is in the library (`lib.rs`).

// Prevents an extra console window on Windows in release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    if momw_tools_gui_lib::process::handle_interrupt_args() {
        return;
    }
    // Started by a Nexus link: pass it on without opening a window.
    if momw_tools_gui_lib::nxm::handle_args() {
        return;
    }
    momw_tools_gui_lib::run()
}
