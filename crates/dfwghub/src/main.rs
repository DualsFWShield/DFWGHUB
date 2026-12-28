mod commands;
mod devops;
mod engine;
mod gui;
mod model;
mod platform;
mod slots;
mod tray;

fn main() {
    std::process::exit(commands::main_entry());
}
