// L'exécutable est une application Windows (sous-système graphique) : aucune
// console ne s'ouvre avec l'interface et fermer une fenêtre de terminal ne
// tue plus DFWGHub. Pour les sous-commandes CLI, `commands` se rattache à la
// console du terminal parent afin que la sortie s'y affiche normalement.
#![cfg_attr(all(windows, not(test)), windows_subsystem = "windows")]

mod commands;
mod devops;
mod engine;
mod gui;
mod model;
mod platform;
mod rgb_api;
mod rgb_live;
mod slots;
mod tray;
mod update;

fn main() {
    std::process::exit(commands::main_entry());
}
