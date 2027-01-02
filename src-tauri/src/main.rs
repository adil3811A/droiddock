// No extra console window on Windows.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    // The word `droiddock` alone, in a terminal or from a menu that finds the
    // terminal command first, explains itself and opens the window as well.
    if droiddock_app::cli::is_bare(&arguments) {
        droiddock_app::shortcut::open_window();
    }
    match droiddock_app::cli::wants(&arguments) {
        true => std::process::exit(droiddock_app::cli::run(&arguments)),
        false => droiddock_app::run(),
    }
}
