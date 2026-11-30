//! Agents installés sur l'ordinateur et manière de les lancer en ACP (L2.5).
//!
//! Trois agents sont gérés. Pour chacun, la source qui confirme le paquet et le drapeau :
//!
//! - **Claude Code** : adaptateur officiel `@agentclientprotocol/claude-agent-acp`, version figée
//!   [`VERSION_ADAPTATEUR_CLAUDE`] (`npm view` : dernière version = 0.113.0 le 28/11/2026 ; champ
//!   `bin` : `claude-agent-acp` -> `dist/index.js`, lu dans le `package.json` de l'essai E2). On lance
//!   `node …/dist/index.js` avec `CLAUDE_CODE_EXECUTABLE` vers le `claude` de la personne.
//! - **Codex** : adaptateur `@agentclientprotocol/codex-acp`, version figée [`VERSION_ADAPTATEUR_CODEX`]
//!   (`npm view` : 2.12.1, `bin` : `codex-acp` -> `dist/index.js` ; dépôt
//!   <https://github.com/agentclientprotocol/codex-acp>, README : « Set `CODEX_PATH` … to run a different
//!   Codex binary », confirmé dans `dist/index.js` : `process.env["CODEX_PATH"]`). L'ancien paquet
//!   `@zed-industries/codex-acp` est marqué obsolète par npm au profit de celui-ci.
//! - **Gemini CLI** : mode ACP intégré, drapeau `--experimental-acp` (tableau des options de
//!   `docs/cli/cli-reference.md` du dépôt <https://github.com/google-gemini/gemini-cli>). Rien à installer.
//!
//! Une application lancée depuis le Finder ou un menu n'hérite pas du `PATH` du terminal : [`Recherche`]
//! ajoute donc les emplacements d'installation courants.

use std::collections::HashSet;
use std::ffi::OsString;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

/// Version figée de l'adaptateur ACP de Claude Code.
pub const VERSION_ADAPTATEUR_CLAUDE: &str = "0.113.0";
/// Version figée de l'adaptateur ACP de Codex.
pub const VERSION_ADAPTATEUR_CODEX: &str = "2.12.1";
/// Drapeau qui met Gemini CLI en mode ACP.
pub const DRAPEAU_ACP_GEMINI: &str = "--experimental-acp";
/// Délai maximal pour lire la version d'un agent.
pub const DELAI_VERSION: Duration = Duration::from_secs(2);

const PAQUET_CLAUDE: &str = "@agentclientprotocol/claude-agent-acp";
const PAQUET_CODEX: &str = "@agentclientprotocol/codex-acp";

/// Les agents que Champ sait piloter.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub enum GenreAgent {
    /// Claude Code, par l'adaptateur ACP officiel.
    ClaudeCode,
    /// Codex d'OpenAI, par son adaptateur ACP.
    Codex,
    /// Gemini CLI, qui parle ACP seul.
    Gemini,
}

impl GenreAgent {
    /// Ordre de préférence par défaut.
    pub const TOUS: [GenreAgent; 3] = [
        GenreAgent::ClaudeCode,
        GenreAgent::Codex,
        GenreAgent::Gemini,
    ];

    /// Nom du programme à chercher.
    fn programme(self) -> &'static str {
        match self {
            Self::ClaudeCode => "claude",
            Self::Codex => "codex",
            Self::Gemini => "gemini",
        }
    }

    /// Nom du sous-dossier d'adaptateur.
    fn dossier(self) -> &'static str {
        match self {
            Self::ClaudeCode => "claude",
            Self::Codex => "codex",
            Self::Gemini => "gemini",
        }
    }

    /// Nom lisible, pour les messages.
    pub fn nom(self) -> &'static str {
        match self {
            Self::ClaudeCode => "Claude Code",
            Self::Codex => "Codex",
            Self::Gemini => "Gemini CLI",
        }
    }

    /// Paquet npm de l'adaptateur et sa version (`None` : pas d'adaptateur).
    fn paquet(self) -> Option<(&'static str, &'static str)> {
        match self {
            Self::ClaudeCode => Some((PAQUET_CLAUDE, VERSION_ADAPTATEUR_CLAUDE)),
            Self::Codex => Some((PAQUET_CODEX, VERSION_ADAPTATEUR_CODEX)),
            Self::Gemini => None,
        }
    }

    /// Point d'entrée de l'adaptateur, relatif à `<dossier_adaptateurs>/<genre>`.
    fn point_entree(self) -> Option<PathBuf> {
        let (paquet, _) = self.paquet()?;
        let mut p = PathBuf::from("node_modules");
        p.extend(paquet.split('/'));
        p.extend(["dist", "index.js"]);
        Some(p)
    }

    /// Variable d'environnement qui indique à l'adaptateur le binaire de la personne.
    fn variable_executable(self) -> Option<&'static str> {
        match self {
            Self::ClaudeCode => Some("CLAUDE_CODE_EXECUTABLE"),
            Self::Codex => Some("CODEX_PATH"),
            Self::Gemini => None,
        }
    }
}

/// Un agent trouvé sur l'ordinateur.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct AgentTrouve {
    /// Quel agent.
    pub genre: GenreAgent,
    /// Chemin de l'exécutable.
    #[cfg_attr(feature = "ts", ts(type = "string"))]
    pub executable: PathBuf,
    /// Première ligne de `--version`, si elle a pu être lue.
    pub version: Option<String>,
}

/// Node et npm, nécessaires aux adaptateurs.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Outils {
    /// Chemin de `node`.
    pub node: Option<PathBuf>,
    /// Chemin de `npm`.
    pub npm: Option<PathBuf>,
}

/// Où chercher les exécutables : le `PATH` et des dossiers en plus, injectables pour les tests.
#[derive(Debug, Clone, Default)]
pub struct Recherche {
    /// Dossiers du `PATH`.
    pub path: Vec<PathBuf>,
    /// Emplacements d'installation courants, cherchés après le `PATH`.
    pub supplementaires: Vec<PathBuf>,
}

impl Recherche {
    /// `PATH` du processus plus les emplacements courants du système.
    pub fn du_systeme() -> Self {
        let path = std::env::var_os("PATH")
            .map(|p| std::env::split_paths(&p).collect())
            .unwrap_or_default();
        Self {
            path,
            supplementaires: dossiers_courants(),
        }
    }

    fn chemins(&self) -> Option<OsString> {
        let mut vus = HashSet::new();
        let tous: Vec<&PathBuf> = self
            .path
            .iter()
            .chain(&self.supplementaires)
            .filter(|d| !d.as_os_str().is_empty() && vus.insert(*d))
            .collect();
        std::env::join_paths(tous).ok()
    }

    fn trouver(&self, nom: &str) -> Option<PathBuf> {
        let chemins = self.chemins()?;
        which::which_in(nom, Some(chemins), ".").ok()
    }
}

fn dossier_personnel() -> Option<PathBuf> {
    let var = if cfg!(windows) { "USERPROFILE" } else { "HOME" };
    std::env::var_os(var)
        .map(PathBuf::from)
        .filter(|p| !p.as_os_str().is_empty())
}

/// Dossier `bin` de la version de Node la plus récente gérée par nvm.
fn dernier_nvm(racine: &Path) -> Option<PathBuf> {
    let versions = racine.join(".nvm").join("versions").join("node");
    let mut candidats: Vec<(Vec<u64>, PathBuf)> = fs::read_dir(versions)
        .ok()?
        .filter_map(Result::ok)
        .filter_map(|e| {
            let nom = e.file_name().to_string_lossy().into_owned();
            let numeros: Vec<u64> = nom
                .trim_start_matches('v')
                .split('.')
                .map(|n| n.parse().ok())
                .collect::<Option<_>>()?;
            Some((numeros, e.path().join("bin")))
        })
        .collect();
    candidats.sort();
    candidats.pop().map(|(_, p)| p)
}

fn dossiers_courants() -> Vec<PathBuf> {
    let mut d = Vec::new();
    if let Some(home) = dossier_personnel() {
        d.push(home.join(".local").join("bin"));
        d.push(home.join(".claude").join("local"));
        d.push(home.join(".npm-global").join("bin"));
        d.push(home.join(".bun").join("bin"));
        d.push(home.join(".volta").join("bin"));
        d.extend(dernier_nvm(&home));
    }
    if cfg!(windows) {
        for (var, sous) in [
            ("APPDATA", "npm"),
            ("LOCALAPPDATA", "Programs"),
            ("ProgramFiles", "nodejs"),
        ] {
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

/// Lit la première ligne de `<exe> --version`. Au-delà de `delai`, tue le processus : `None`.
fn lire_version(exe: &Path, delai: Duration) -> Option<String> {
    // Quelques essais : un exécutable tout juste écrit peut répondre « fichier occupé » (ETXTBSY).
    let mut essais = 0;
    let mut enfant = loop {
        match Command::new(exe)
            .arg("--version")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
        {
            Ok(e) => break e,
            Err(_) if essais < 3 => {
                essais += 1;
                std::thread::sleep(Duration::from_millis(50));
            }
            Err(_) => return None,
        }
    };
    let debut = Instant::now();
    let statut = loop {
        match enfant.try_wait() {
            Ok(Some(s)) => break s,
            Ok(None) if debut.elapsed() < delai => std::thread::sleep(Duration::from_millis(20)),
            _ => {
                let _ = enfant.kill();
                let _ = enfant.wait();
                return None;
            }
        }
    };
    if !statut.success() {
        return None;
    }
    let mut sortie = String::new();
    enfant.stdout.take()?.read_to_string(&mut sortie).ok()?;
    let ligne = sortie.lines().next()?.trim();
    (!ligne.is_empty()).then(|| ligne.to_owned())
}

/// Cherche les agents et les outils (Node, npm) installés. Ne bloque jamais plus de
/// [`DELAI_VERSION`] par agent trouvé.
pub fn detecter(recherche: &Recherche) -> (Vec<AgentTrouve>, Outils) {
    detecter_avec_delai(recherche, DELAI_VERSION)
}

fn detecter_avec_delai(recherche: &Recherche, delai: Duration) -> (Vec<AgentTrouve>, Outils) {
    let agents = GenreAgent::TOUS
        .into_iter()
        .filter_map(|genre| {
            let executable = recherche.trouver(genre.programme())?;
            let version = lire_version(&executable, delai);
            Some(AgentTrouve {
                genre,
                executable,
                version,
            })
        })
        .collect();
    let outils = Outils {
        node: recherche.trouver("node"),
        npm: recherche.trouver("npm"),
    };
    (agents, outils)
}

/// Commande qui lance un agent en ACP (stdio).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandeAgent {
    /// Programme à lancer.
    pub programme: PathBuf,
    /// Arguments.
    pub args: Vec<String>,
    /// Variables d'environnement à ajouter.
    pub env: Vec<(String, String)>,
}

/// Ce qui peut empêcher de lancer ou d'installer un agent.
#[derive(Debug, thiserror::Error)]
pub enum ErreurAgent {
    /// Node est introuvable.
    #[error("Node.js est introuvable sur cet ordinateur : il est nécessaire pour lancer {}", .0.nom())]
    NodeAbsent(GenreAgent),
    /// npm est introuvable.
    #[error("npm est introuvable sur cet ordinateur : il est nécessaire pour préparer {}", .0.nom())]
    NpmAbsent(GenreAgent),
    /// L'adaptateur n'est pas installé.
    #[error("{} n'est pas encore prêt : son adaptateur doit être installé", .genre.nom())]
    AdaptateurAbsent {
        /// Agent concerné.
        genre: GenreAgent,
    },
    /// L'installation a échoué.
    #[error("l'installation de l'adaptateur de {} a échoué : {detail}", .genre.nom())]
    InstallationEchouee {
        /// Agent concerné.
        genre: GenreAgent,
        /// Fin de la sortie d'erreur de npm.
        detail: String,
    },
    /// Erreur du système de fichiers.
    #[error("{contexte} : {source}")]
    Io {
        /// Ce qu'on essayait de faire.
        contexte: String,
        /// Erreur d'origine.
        #[source]
        source: std::io::Error,
    },
}

fn dossier_genre(dossier_adaptateurs: &Path, genre: GenreAgent) -> PathBuf {
    dossier_adaptateurs.join(genre.dossier())
}

/// Dossier des adaptateurs livrés avec l'installeur (`<ressources>/embarques/adaptateurs`), posé une fois au
/// lancement. Absent (tests, `tauri dev` sans ressources préparées) : seuls les adaptateurs installés au
/// premier usage comptent.
static ADAPTATEURS_EMBARQUES: OnceLock<PathBuf> = OnceLock::new();

/// Déclare le dossier des adaptateurs embarqués (`<ressources>/embarques/adaptateurs`). Sans effet après le
/// premier appel.
pub fn definir_adaptateurs_embarques(dossier: PathBuf) {
    let _ = ADAPTATEURS_EMBARQUES.set(dossier);
}

/// Où se trouve l'adaptateur de `genre` : l'embarqué s'il est complet, sinon le dossier des adaptateurs
/// installés au premier usage (même s'il est vide : c'est là qu'on installera).
pub fn dossier_adaptateur(
    genre: GenreAgent,
    dossier_adaptateurs: &Path,
    embarques: Option<&Path>,
) -> PathBuf {
    if let (Some(embarques), Some(entree)) = (embarques, genre.point_entree()) {
        let embarque = embarques.join(genre.dossier());
        if embarque.join(entree).is_file() {
            return embarque;
        }
    }
    dossier_genre(dossier_adaptateurs, genre)
}

fn dossier_utilise(genre: GenreAgent, dossier_adaptateurs: &Path) -> PathBuf {
    dossier_adaptateur(
        genre,
        dossier_adaptateurs,
        ADAPTATEURS_EMBARQUES.get().map(PathBuf::as_path),
    )
}

/// Vrai si l'adaptateur de `genre` est présent, embarqué ou installé (toujours vrai pour Gemini, qui n'en a pas).
pub fn adaptateur_present(genre: GenreAgent, dossier_adaptateurs: &Path) -> bool {
    match genre.point_entree() {
        Some(entree) => dossier_utilise(genre, dossier_adaptateurs)
            .join(entree)
            .is_file(),
        None => true,
    }
}

/// Construit la commande ACP d'un agent trouvé.
///
/// # Erreurs
///
/// [`ErreurAgent::NodeAbsent`] et [`ErreurAgent::AdaptateurAbsent`] (Claude Code et Codex).
pub fn commande_acp(
    agent: &AgentTrouve,
    outils: &Outils,
    dossier_adaptateurs: &Path,
) -> Result<CommandeAgent, ErreurAgent> {
    let genre = agent.genre;
    let Some(entree) = genre.point_entree() else {
        return Ok(CommandeAgent {
            programme: agent.executable.clone(),
            args: vec![DRAPEAU_ACP_GEMINI.to_owned()],
            env: Vec::new(),
        });
    };
    let node = outils.node.clone().ok_or(ErreurAgent::NodeAbsent(genre))?;
    if !adaptateur_present(genre, dossier_adaptateurs) {
        return Err(ErreurAgent::AdaptateurAbsent { genre });
    }
    let script = dossier_utilise(genre, dossier_adaptateurs).join(entree);
    let env = genre
        .variable_executable()
        .map(|v| {
            (
                v.to_owned(),
                agent.executable.to_string_lossy().into_owned(),
            )
        })
        .into_iter()
        .collect();
    Ok(CommandeAgent {
        programme: node,
        args: vec![script.to_string_lossy().into_owned()],
        env,
    })
}

/// Arguments de `npm` pour installer l'adaptateur de `genre` dans `prefixe` (`None` pour Gemini).
///
/// `--omit=optional` évite le Claude Code embarqué (381 Mo) et le Codex embarqué : on lance ceux de la
/// personne. `--ignore-scripts` : aucun script d'installation n'est exécuté.
fn arguments_installation(genre: GenreAgent, prefixe: &Path) -> Option<Vec<String>> {
    let (paquet, version) = genre.paquet()?;
    Some(vec![
        "install".into(),
        "--omit=optional".into(),
        "--ignore-scripts".into(),
        "--no-audit".into(),
        "--no-fund".into(),
        "--prefix".into(),
        prefixe.to_string_lossy().into_owned(),
        format!("{paquet}@{version}"),
    ])
}

fn io(contexte: impl Into<String>) -> impl FnOnce(std::io::Error) -> ErreurAgent {
    let contexte = contexte.into();
    move |source| ErreurAgent::Io { contexte, source }
}

/// Installe l'adaptateur de `genre` dans `<dossier_adaptateurs>/<genre>` (sans effet pour Gemini).
///
/// L'installation se fait dans un dossier temporaire voisin, renommé à la fin : un adaptateur à moitié
/// installé n'existe jamais. Bloquant : à appeler dans un `spawn_blocking`.
///
/// # Erreurs
///
/// Node ou npm absents, échec de npm, erreur disque.
pub fn installer_adaptateur(
    genre: GenreAgent,
    outils: &Outils,
    dossier_adaptateurs: &Path,
) -> Result<(), ErreurAgent> {
    let temporaire = dossier_adaptateurs.join(format!(".{}.installation", genre.dossier()));
    let Some(args) = arguments_installation(genre, &temporaire) else {
        return Ok(());
    };
    let node = outils.node.as_ref().ok_or(ErreurAgent::NodeAbsent(genre))?;
    let npm = outils.npm.as_ref().ok_or(ErreurAgent::NpmAbsent(genre))?;

    fs::create_dir_all(dossier_adaptateurs).map_err(io(format!(
        "création du dossier {}",
        dossier_adaptateurs.display()
    )))?;
    if temporaire.exists() {
        fs::remove_dir_all(&temporaire).map_err(io("nettoyage d'une installation interrompue"))?;
    }

    // npm est un script qui cherche `node` dans le PATH : on y met les dossiers de Node et de npm.
    let mut dossiers: Vec<PathBuf> = [node, npm]
        .iter()
        .filter_map(|p| p.parent().map(Path::to_path_buf))
        .collect();
    if let Some(path) = std::env::var_os("PATH") {
        dossiers.extend(std::env::split_paths(&path));
    }
    let path = std::env::join_paths(dossiers).map_err(|e| ErreurAgent::InstallationEchouee {
        genre,
        detail: e.to_string(),
    })?;

    let sortie = Command::new(npm)
        .args(&args)
        .env("PATH", path)
        .stdin(Stdio::null())
        .output()
        .map_err(io("lancement de npm"))?;
    if !sortie.status.success() {
        let _ = fs::remove_dir_all(&temporaire);
        let erreur = String::from_utf8_lossy(&sortie.stderr);
        let fin: Vec<&str> = erreur.lines().rev().take(5).collect();
        return Err(ErreurAgent::InstallationEchouee {
            genre,
            detail: fin.into_iter().rev().collect::<Vec<_>>().join(" / "),
        });
    }

    let cible = dossier_genre(dossier_adaptateurs, genre);
    if cible.exists() {
        fs::remove_dir_all(&cible).map_err(io("remplacement de l'ancien adaptateur"))?;
    }
    if let Err(e) = fs::rename(&temporaire, &cible) {
        let _ = fs::remove_dir_all(&temporaire);
        return Err(io(format!("mise en place de {}", cible.display()))(e));
    }
    if !adaptateur_present(genre, dossier_adaptateurs) {
        return Err(ErreurAgent::InstallationEchouee {
            genre,
            detail: "le point d'entrée de l'adaptateur est introuvable après l'installation".into(),
        });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Écrit un faux exécutable `nom` qui exécute `corps` (sh sous Unix, cmd sous Windows).
    fn faux(dossier: &Path, nom: &str, corps_unix: &str, corps_windows: &str) -> PathBuf {
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = corps_windows;
            let p = dossier.join(nom);
            fs::write(&p, format!("#!/bin/sh\n{corps_unix}\n")).unwrap();
            fs::set_permissions(&p, fs::Permissions::from_mode(0o755)).unwrap();
            p
        }
        #[cfg(windows)]
        {
            let _ = corps_unix;
            let p = dossier.join(format!("{nom}.cmd"));
            fs::write(&p, format!("@echo off\r\n{corps_windows}\r\n")).unwrap();
            p
        }
    }

    fn version_de(dossier: &Path, nom: &str, texte: &str) -> PathBuf {
        faux(
            dossier,
            nom,
            &format!("echo '{texte}'\necho 'deuxième ligne'"),
            &format!("echo {texte}\r\necho deuxieme ligne"),
        )
    }

    fn recherche(path: &[&Path], en_plus: &[&Path]) -> Recherche {
        Recherche {
            path: path.iter().map(|p| p.to_path_buf()).collect(),
            supplementaires: en_plus.iter().map(|p| p.to_path_buf()).collect(),
        }
    }

    fn trouve(genre: GenreAgent, exe: &str) -> AgentTrouve {
        AgentTrouve {
            genre,
            executable: PathBuf::from(exe),
            version: None,
        }
    }

    fn outils_avec_node() -> Outils {
        Outils {
            node: Some(PathBuf::from("/x/node")),
            npm: Some(PathBuf::from("/x/npm")),
        }
    }

    /// Crée un faux adaptateur installé.
    fn installer_faux(dossier: &Path, genre: GenreAgent) -> PathBuf {
        let p = dossier_genre(dossier, genre).join(genre.point_entree().unwrap());
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(&p, "// faux").unwrap();
        p
    }

    /// Écrit le point d'entrée de l'adaptateur de `genre` sous `<racine>/<genre>/…`.
    fn poser_adaptateur(racine: &Path, genre: GenreAgent) {
        let entree = racine
            .join(genre.dossier())
            .join(genre.point_entree().unwrap());
        fs::create_dir_all(entree.parent().unwrap()).unwrap();
        fs::write(entree, "").unwrap();
    }

    #[test]
    fn adaptateur_embarque_present_il_est_utilise() {
        let installes = tempfile::tempdir().unwrap();
        let embarques = tempfile::tempdir().unwrap();
        poser_adaptateur(embarques.path(), GenreAgent::ClaudeCode);
        // Même si un adaptateur installé existe aussi : l'embarqué passe avant.
        poser_adaptateur(installes.path(), GenreAgent::ClaudeCode);
        let d = dossier_adaptateur(
            GenreAgent::ClaudeCode,
            installes.path(),
            Some(embarques.path()),
        );
        assert_eq!(d, embarques.path().join("claude"));
    }

    #[test]
    fn adaptateur_embarque_absent_dossier_de_donnees() {
        let installes = tempfile::tempdir().unwrap();
        let embarques = tempfile::tempdir().unwrap();
        // Un `.gitkeep` seul (ressources non préparées) ne compte pas ; Codex n'est pas embarqué.
        fs::write(embarques.path().join(".gitkeep"), "").unwrap();
        poser_adaptateur(embarques.path(), GenreAgent::ClaudeCode);
        for (genre, embarques) in [
            (GenreAgent::Codex, Some(embarques.path())),
            (GenreAgent::ClaudeCode, None),
        ] {
            let d = dossier_adaptateur(genre, installes.path(), embarques);
            assert_eq!(d, installes.path().join(genre.dossier()));
        }
        // Dossier embarqué inexistant : même repli.
        let d = dossier_adaptateur(
            GenreAgent::ClaudeCode,
            installes.path(),
            Some(&installes.path().join("nulle-part")),
        );
        assert_eq!(d, installes.path().join("claude"));
    }

    #[test]
    fn detection_par_le_path_avec_version() {
        let t = tempfile::tempdir().unwrap();
        version_de(t.path(), "claude", "2.1.332 (Claude Code)");
        version_de(t.path(), "node", "v24.16.0");
        let (agents, outils) = detecter(&recherche(&[t.path()], &[]));
        assert_eq!(agents.len(), 1);
        assert_eq!(agents[0].genre, GenreAgent::ClaudeCode);
        assert_eq!(agents[0].version.as_deref(), Some("2.1.332 (Claude Code)"));
        assert!(agents[0].executable.starts_with(t.path()));
        assert!(outils.node.is_some());
        assert_eq!(outils.npm, None);
    }

    #[test]
    fn detection_par_un_dossier_supplementaire() {
        let vide = tempfile::tempdir().unwrap();
        let extra = tempfile::tempdir().unwrap();
        version_de(extra.path(), "codex", "codex-cli 0.9.0");
        version_de(extra.path(), "gemini", "0.71.1");
        let (agents, _) = detecter(&recherche(&[vide.path()], &[extra.path()]));
        let genres: Vec<_> = agents.iter().map(|a| a.genre).collect();
        assert_eq!(genres, vec![GenreAgent::Codex, GenreAgent::Gemini]);
    }

    #[test]
    fn le_path_passe_avant_les_dossiers_supplementaires() {
        let a = tempfile::tempdir().unwrap();
        let b = tempfile::tempdir().unwrap();
        version_de(a.path(), "claude", "1");
        version_de(b.path(), "claude", "2");
        let (agents, _) = detecter(&recherche(&[a.path()], &[b.path()]));
        assert_eq!(agents[0].version.as_deref(), Some("1"));
    }

    #[test]
    fn rien_de_trouve() {
        let vide = tempfile::tempdir().unwrap();
        let (agents, outils) = detecter(&recherche(&[vide.path()], &[]));
        assert!(agents.is_empty());
        assert_eq!(outils, Outils::default());
    }

    #[test]
    fn version_en_echec_laisse_l_agent_liste() {
        let t = tempfile::tempdir().unwrap();
        faux(t.path(), "codex", "exit 3", "exit /b 3");
        let (agents, _) = detecter(&recherche(&[t.path()], &[]));
        assert_eq!(agents.len(), 1);
        assert_eq!(agents[0].version, None);
    }

    #[test]
    fn version_qui_pend_est_abandonnee() {
        let t = tempfile::tempdir().unwrap();
        faux(
            t.path(),
            "gemini",
            "exec sleep 10",
            "ping -n 11 127.0.0.1 >nul",
        );
        let debut = Instant::now();
        let (agents, _) =
            detecter_avec_delai(&recherche(&[t.path()], &[]), Duration::from_millis(300));
        assert!(debut.elapsed() < Duration::from_secs(5));
        assert_eq!(agents.len(), 1);
        assert_eq!(agents[0].version, None);
    }

    #[test]
    fn commande_claude_code() {
        let t = tempfile::tempdir().unwrap();
        let entree = installer_faux(t.path(), GenreAgent::ClaudeCode);
        let agent = trouve(GenreAgent::ClaudeCode, "/home/a/.local/bin/claude");
        let c = commande_acp(&agent, &outils_avec_node(), t.path()).unwrap();
        assert_eq!(c.programme, PathBuf::from("/x/node"));
        assert_eq!(c.args, vec![entree.to_string_lossy().into_owned()]);
        assert!(c.args[0]
            .replace('\\', "/")
            .ends_with("claude/node_modules/@agentclientprotocol/claude-agent-acp/dist/index.js"));
        assert_eq!(
            c.env,
            vec![(
                "CLAUDE_CODE_EXECUTABLE".to_owned(),
                "/home/a/.local/bin/claude".to_owned()
            )]
        );
    }

    #[test]
    fn commande_codex() {
        let t = tempfile::tempdir().unwrap();
        installer_faux(t.path(), GenreAgent::Codex);
        let agent = trouve(GenreAgent::Codex, "/usr/bin/codex");
        let c = commande_acp(&agent, &outils_avec_node(), t.path()).unwrap();
        assert_eq!(c.programme, PathBuf::from("/x/node"));
        assert!(c.args[0]
            .replace('\\', "/")
            .ends_with("codex/node_modules/@agentclientprotocol/codex-acp/dist/index.js"));
        assert_eq!(
            c.env,
            vec![("CODEX_PATH".to_owned(), "/usr/bin/codex".to_owned())]
        );
    }

    #[test]
    fn commande_gemini_sans_node_ni_adaptateur() {
        let t = tempfile::tempdir().unwrap();
        let agent = trouve(GenreAgent::Gemini, "/usr/bin/gemini");
        let c = commande_acp(&agent, &Outils::default(), t.path()).unwrap();
        assert_eq!(c.programme, PathBuf::from("/usr/bin/gemini"));
        assert_eq!(c.args, vec!["--experimental-acp".to_owned()]);
        assert!(c.env.is_empty());
        assert!(adaptateur_present(GenreAgent::Gemini, t.path()));
    }

    #[test]
    fn node_absent_puis_adaptateur_absent() {
        let t = tempfile::tempdir().unwrap();
        installer_faux(t.path(), GenreAgent::ClaudeCode);
        let agent = trouve(GenreAgent::ClaudeCode, "/bin/claude");
        let e = commande_acp(&agent, &Outils::default(), t.path()).unwrap_err();
        assert!(matches!(e, ErreurAgent::NodeAbsent(GenreAgent::ClaudeCode)));
        assert!(e.to_string().contains("Node.js est introuvable"));

        let agent = trouve(GenreAgent::Codex, "/bin/codex");
        let e = commande_acp(&agent, &outils_avec_node(), t.path()).unwrap_err();
        assert!(matches!(
            e,
            ErreurAgent::AdaptateurAbsent {
                genre: GenreAgent::Codex
            }
        ));
        assert!(!adaptateur_present(GenreAgent::Codex, t.path()));
        assert!(adaptateur_present(GenreAgent::ClaudeCode, t.path()));
    }

    #[test]
    fn arguments_d_installation() {
        let args = arguments_installation(GenreAgent::ClaudeCode, Path::new("/d/claude")).unwrap();
        assert_eq!(
            args,
            [
                "install",
                "--omit=optional",
                "--ignore-scripts",
                "--no-audit",
                "--no-fund",
                "--prefix",
                "/d/claude",
                "@agentclientprotocol/claude-agent-acp@0.113.0"
            ]
        );
        let args = arguments_installation(GenreAgent::Codex, Path::new("/d/codex")).unwrap();
        assert_eq!(
            args.last().unwrap(),
            "@agentclientprotocol/codex-acp@2.12.1"
        );
        assert!(arguments_installation(GenreAgent::Gemini, Path::new("/d")).is_none());
    }

    #[test]
    fn installation_sans_outils_ou_pour_gemini() {
        let t = tempfile::tempdir().unwrap();
        let e = installer_adaptateur(GenreAgent::Codex, &Outils::default(), t.path()).unwrap_err();
        assert!(matches!(e, ErreurAgent::NodeAbsent(_)));
        let sans_npm = Outils {
            node: Some(PathBuf::from("/x/node")),
            npm: None,
        };
        let e = installer_adaptateur(GenreAgent::Codex, &sans_npm, t.path()).unwrap_err();
        assert!(matches!(e, ErreurAgent::NpmAbsent(_)));
        installer_adaptateur(GenreAgent::Gemini, &Outils::default(), t.path()).unwrap();
        assert_eq!(fs::read_dir(t.path()).unwrap().count(), 0);
    }

    #[cfg(unix)]
    #[test]
    fn installation_avec_un_faux_npm_est_atomique() {
        let t = tempfile::tempdir().unwrap();
        let outils_dir = tempfile::tempdir().unwrap();
        let node = faux(outils_dir.path(), "node", "exit 0", "exit /b 0");
        // Faux npm : crée le point d'entrée sous le préfixe reçu après `--prefix`.
        let npm = faux(
            outils_dir.path(),
            "npm",
            "while [ \"$1\" != --prefix ]; do shift; done\nP=\"$2\"\n\
             mkdir -p \"$P/node_modules/@agentclientprotocol/claude-agent-acp/dist\"\n\
             echo ok > \"$P/node_modules/@agentclientprotocol/claude-agent-acp/dist/index.js\"",
            "",
        );
        let outils = Outils {
            node: Some(node),
            npm: Some(npm),
        };
        let dossier = t.path().join("adaptateurs");
        installer_adaptateur(GenreAgent::ClaudeCode, &outils, &dossier).unwrap();
        assert!(adaptateur_present(GenreAgent::ClaudeCode, &dossier));
        // Aucun dossier temporaire ne reste.
        let noms: Vec<_> = fs::read_dir(&dossier)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(noms, vec!["claude".to_owned()]);

        // Un npm qui échoue ne laisse rien et conserve l'adaptateur déjà là.
        let npm_ko = faux(outils_dir.path(), "npm", "echo 'ça casse' >&2\nexit 1", "");
        let outils_ko = Outils {
            npm: Some(npm_ko),
            ..outils
        };
        let e = installer_adaptateur(GenreAgent::ClaudeCode, &outils_ko, &dossier).unwrap_err();
        assert!(matches!(e, ErreurAgent::InstallationEchouee { .. }));
        assert!(e.to_string().contains("ça casse"));
        assert!(adaptateur_present(GenreAgent::ClaudeCode, &dossier));
        assert_eq!(fs::read_dir(&dossier).unwrap().count(), 1);
    }

    #[test]
    #[ignore = "vrai npm install : réseau et plusieurs dizaines de Mo"]
    fn vraie_installation_de_l_adaptateur_claude() {
        let t = tempfile::tempdir().unwrap();
        let (_, outils) = detecter(&Recherche::du_systeme());
        installer_adaptateur(GenreAgent::ClaudeCode, &outils, t.path()).unwrap();
        assert!(adaptateur_present(GenreAgent::ClaudeCode, t.path()));
    }

    #[test]
    fn nvm_garde_la_version_la_plus_recente() {
        let t = tempfile::tempdir().unwrap();
        for v in ["v9.11.2", "v24.16.0", "v18.20.4"] {
            fs::create_dir_all(t.path().join(".nvm/versions/node").join(v).join("bin")).unwrap();
        }
        let bin = dernier_nvm(t.path()).unwrap();
        assert!(bin.to_string_lossy().contains("v24.16.0"));
        assert_eq!(dernier_nvm(&t.path().join("rien")), None);
    }

    #[test]
    fn genre_serialise_en_snake_case() {
        assert_eq!(
            serde_json::to_string(&GenreAgent::ClaudeCode).unwrap(),
            "\"claude_code\""
        );
    }
}
