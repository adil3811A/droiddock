// No extra console window on Windows.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    match droiddock_app::cli::wants(&arguments) {
        true => std::process::exit(droiddock_app::cli::run(&arguments)),
        false => droiddock_app::run(),
    }
}
