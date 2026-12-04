#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod storage;

fn main() {
    app::run();
}
