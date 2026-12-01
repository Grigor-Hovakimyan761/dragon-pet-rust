#![cfg_attr(not(test), windows_subsystem = "windows")]

mod art;
mod desktop;
mod fire;
mod flight;
mod instance;
mod mist;
mod motion;
mod native;
mod preferences;
mod resize;
mod rest;
mod run_options;
mod surfaces;

fn main() {
    if let Err(error) = native::run() {
        if let Ok(exe) = std::env::current_exe() {
            let _ = std::fs::write(exe.with_file_name("dragon-rust-error.log"), error);
        }
        std::process::exit(1);
    }
}
