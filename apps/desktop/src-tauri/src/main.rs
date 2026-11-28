// Pas de console supplémentaire sous Windows en version finale.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() -> std::process::ExitCode {
    // `champ mcp` : serveur MCP de Champ pour l'agent, sans interface (rien d'autre que du MCP sur stdout).
    if std::env::args().nth(1).as_deref() == Some("mcp") {
        return champ_libre_lib::servir_mcp();
    }
    champ_libre_lib::run();
    std::process::ExitCode::SUCCESS
}
