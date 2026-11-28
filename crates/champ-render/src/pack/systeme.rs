//! Recherche des binaires déjà présents sur l'ordinateur (repli quand le pack n'est pas installé).

use std::collections::HashSet;
use std::ffi::OsString;
use std::path::{Path, PathBuf};

/// Où chercher les exécutables : le `PATH`, des dossiers courants, et des chemins complets pour Chrome.
/// Injectable pour les tests.
#[derive(Debug, Clone, Default)]
pub struct RechercheSysteme {
    /// Dossiers du `PATH`.
    pub path: Vec<PathBuf>,
    /// Emplacements d'installation courants, cherchés après le `PATH`.
    pub supplementaires: Vec<PathBuf>,
    /// Chemins complets possibles pour un Chrome ou un Chromium (applications macOS, Program Files).
    pub chrome_complets: Vec<PathBuf>,
}

/// Noms d'exécutable essayés pour Chrome, du plus adapté au plus général.
const NOMS_CHROME: &[&str] = &[
    "chrome-headless-shell",
    "google-chrome-stable",
    "google-chrome",
    "chromium",
    "chromium-browser",
    "chrome",
];

impl RechercheSysteme {
    /// `PATH` du processus plus les emplacements courants du système.
    pub fn du_systeme() -> Self {
        let path = std::env::var_os("PATH")
            .map(|p| std::env::split_paths(&p).collect())
            .unwrap_or_default();
        Self {
            path,
            supplementaires: dossiers_courants(),
            chrome_complets: chemins_chrome(),
        }
    }

    fn dossiers(&self) -> Option<OsString> {
        let mut vus = HashSet::new();
        let tous: Vec<&PathBuf> = self
            .path
            .iter()
            .chain(&self.supplementaires)
            .filter(|d| !d.as_os_str().is_empty() && vus.insert(*d))
            .collect();
        std::env::join_paths(tous).ok()
    }

    pub(crate) fn trouver(&self, nom: &str) -> Option<PathBuf> {
        which::which_in(nom, self.dossiers(), ".").ok()
    }

    pub(crate) fn trouver_chrome(&self) -> Option<PathBuf> {
        NOMS_CHROME
            .iter()
            .find_map(|n| self.trouver(n))
            .or_else(|| self.chrome_complets.iter().find(|p| p.is_file()).cloned())
    }
}

fn dossiers_courants() -> Vec<PathBuf> {
    let mut d = Vec::new();
    if let Some(home) = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" })
        .map(PathBuf::from)
        .filter(|p| !p.as_os_str().is_empty())
    {
        d.push(home.join(".local").join("bin"));
        d.push(home.join(".volta").join("bin"));
    }
    if cfg!(windows) {
        for (var, sous) in [("ProgramFiles", "nodejs"), ("LOCALAPPDATA", "Programs")] {
            if let Some(base) = std::env::var_os(var) {
                d.push(PathBuf::from(base).join(sous));
            }
        }
    } else {
        d.push(PathBuf::from("/opt/homebrew/bin"));
        d.push(PathBuf::from("/usr/local/bin"));
    }
    d
}

fn chemins_chrome() -> Vec<PathBuf> {
    let mut c = Vec::new();
    if cfg!(target_os = "macos") {
        c.push(PathBuf::from(
            "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
        ));
        c.push(PathBuf::from(
            "/Applications/Chromium.app/Contents/MacOS/Chromium",
        ));
    }
    if cfg!(windows) {
        for var in ["ProgramFiles", "ProgramFiles(x86)", "LOCALAPPDATA"] {
            if let Some(base) = std::env::var_os(var) {
                c.push(Path::new(&base).join("Google/Chrome/Application/chrome.exe"));
            }
        }
    }
    c
}
