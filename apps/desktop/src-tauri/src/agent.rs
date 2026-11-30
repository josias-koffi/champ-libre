//! Quel agent est disponible : détection au démarrage, choix de la personne, phrase simple s'il y a un
//! problème. Rien ici ne dépend de la fenêtre Tauri.

use std::path::{Path, PathBuf};

use champ_agent::CommandeAgent;
use champ_core::marques::{DOSSIER_CHARTE, DOSSIER_MARQUES};
use tauri::State;

use crate::cartes::ReponseCarte;
use crate::discussion::{self, EntreeDiscussion};
use crate::sessions::{est_dossier_de_marque, EtatAgents, StatutSession};
use crate::EtatReglages;
use champ_core::agents::{adaptateur_present, AgentTrouve, GenreAgent, Outils};
use champ_core::reglages::choisir_agent;
use serde::Serialize;

/// Résultat d'une détection des agents et des outils (Node, npm).
#[derive(Debug, Clone, Default)]
pub struct Detection {
    /// Les agents trouvés, dans l'ordre de préférence par défaut.
    pub agents: Vec<AgentTrouve>,
    /// Node et npm : ceux de l'ordinateur, complétés par ceux du pack d'exécution s'il est installé.
    pub outils: Outils,
    /// Node manque, mais le pack d'exécution peut l'installer à la demande (premier tour avec l'agent).
    pub node_installable: bool,
}

/// Ce que l'interface sait de l'agent.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, ts_rs::TS)]
#[ts(export)]
pub struct EtatAgent {
    /// Les agents trouvés sur l'ordinateur.
    pub trouves: Vec<AgentTrouve>,
    /// Celui qui sera lancé : le choix de la personne s'il est trouvé, sinon Claude Code, Codex, Gemini.
    pub choisi: Option<GenreAgent>,
    /// Node.js est-il utilisable (installé, ou installable par Champ Libre à la demande) ?
    pub node: bool,
    /// Ce qui empêche de travailler, en une phrase simple (absent si tout va bien).
    pub probleme: Option<String>,
}

/// Construit l'état à montrer à partir d'une détection et du choix enregistré.
pub fn etat_agent(
    detection: &Detection,
    prefere: Option<GenreAgent>,
    dossier_adaptateurs: &Path,
) -> EtatAgent {
    let choisi = choisir_agent(&detection.agents, prefere);
    EtatAgent {
        trouves: detection.agents.clone(),
        choisi: choisi.map(|a| a.genre),
        node: detection.outils.node.is_some() || detection.node_installable,
        probleme: probleme(detection, choisi, dossier_adaptateurs),
    }
}

fn probleme(
    detection: &Detection,
    choisi: Option<&AgentTrouve>,
    dossier_adaptateurs: &Path,
) -> Option<String> {
    let Some(agent) = choisi else {
        return Some(
            "Aucun agent n'a été trouvé sur cet ordinateur. Installe Claude Code, Codex ou Gemini CLI, \
             puis relance la recherche."
                .to_string(),
        );
    };
    let genre = agent.genre;
    // Gemini CLI parle ACP seul : ni Node ni adaptateur à nous.
    if genre == GenreAgent::Gemini {
        return None;
    }
    // Node absent mais installable : Champ Libre le télécharge au premier tour (pack d'exécution).
    let node_a_venir = detection.node_installable;
    if detection.outils.node.is_none() && !node_a_venir {
        return Some(format!(
            "Node.js est introuvable : il est nécessaire pour utiliser {}. Installe Node.js, puis \
             relance la recherche.",
            genre.nom()
        ));
    }
    if !adaptateur_present(genre, dossier_adaptateurs)
        && detection.outils.npm.is_none()
        && !node_a_venir
    {
        return Some(format!(
            "npm est introuvable : il est nécessaire pour préparer {}. Installe Node.js avec npm, \
             puis relance la recherche.",
            genre.nom()
        ));
    }
    None
}

/// Entrée du coffre pour la clé API de l'agent (Claude Code), à la place d'une connexion.
pub const COFFRE_CLE_AGENT: &str = "agent/anthropic";

/// Variable d'environnement lue par l'adaptateur de Claude Code.
pub const VARIABLE_CLE_AGENT: &str = "ANTHROPIC_API_KEY";

/// Range la clé API de l'agent au coffre du système. Jamais dans un fichier, jamais journalisée.
pub fn cle_agent_enregistrer(cle: &str) -> Result<(), String> {
    champ_secrets::enregistrer(COFFRE_CLE_AGENT, cle).map_err(|e| e.to_string())
}

/// Y a-t-il une clé API de l'agent au coffre ?
pub fn cle_agent_presente() -> Result<bool, String> {
    champ_secrets::presente(COFFRE_CLE_AGENT).map_err(|e| e.to_string())
}

/// Retire la clé API de l'agent du coffre (sans erreur si elle n'y était pas).
pub fn cle_agent_retirer() -> Result<(), String> {
    champ_secrets::retirer(COFFRE_CLE_AGENT).map_err(|e| e.to_string())
}

/// La variable d'environnement à passer au lancement de `genre` : la clé du coffre pour Claude Code, s'il y
/// en a une. Un coffre illisible n'empêche pas de lancer l'agent (il se connectera comme d'habitude).
pub fn variable_cle_agent(genre: GenreAgent) -> Option<(String, String)> {
    if genre != GenreAgent::ClaudeCode {
        return None;
    }
    let cle = champ_secrets::lire(COFFRE_CLE_AGENT).ok().flatten()?;
    Some((VARIABLE_CLE_AGENT.to_string(), cle.exposer().to_string()))
}

/// Range la clé API de l'agent (saisie masquée dans l'onboarding).
#[tauri::command]
pub(crate) async fn agent_cle_enregistrer(cle: String) -> Result<(), String> {
    cle_agent_enregistrer(&cle)
}

/// Une clé API est-elle au coffre ? (Jamais la clé elle-même.)
#[tauri::command]
pub(crate) async fn agent_cle_presente() -> Result<bool, String> {
    cle_agent_presente()
}

/// Retire la clé API de l'agent.
#[tauri::command]
pub(crate) async fn agent_cle_retirer() -> Result<(), String> {
    cle_agent_retirer()
}

/// Le dossier d'une marque du dossier de travail (`dossier` : son nom de dossier) et la clé de sa session
/// (`marques/<dossier>`, comme le chemin relatif d'un projet).
///
/// # Erreurs
/// Nom dangereux, ou pas de marque de ce nom.
pub fn dossier_de_session_marque(
    dossier_travail: &Path,
    dossier: &str,
) -> Result<(String, PathBuf), String> {
    let nom = dossier.trim();
    if nom.is_empty() || nom == ".." || nom == "." || nom.contains(['/', '\\']) {
        return Err(format!("« {dossier} » n'est pas un nom de marque."));
    }
    let chemin = dossier_travail.join(DOSSIER_MARQUES).join(nom);
    if !est_dossier_de_marque(&chemin) {
        return Err(format!("La marque « {nom} » n'existe pas."));
    }
    Ok((format!("{DOSSIER_MARQUES}/{nom}"), chemin))
}

/// Les fichiers de `charte/` et le logo, en phrases pour le premier message de l'import.
fn liste_de_la_charte(dossier_marque: &Path) -> (Vec<String>, Option<String>) {
    let mut fichiers: Vec<String> = std::fs::read_dir(dossier_marque.join(DOSSIER_CHARTE))
        .map(|l| {
            l.flatten()
                .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
                .filter_map(|e| e.file_name().to_str().map(str::to_string))
                .filter(|n| !n.starts_with('.'))
                .map(|n| format!("{DOSSIER_CHARTE}/{n}"))
                .collect()
        })
        .unwrap_or_default();
    fichiers.sort();
    let logo = champ_core::marques::lire(dossier_marque)
        .ok()
        .and_then(|m| m.logo);
    (fichiers, logo)
}

/// Le premier message de l'import d'une charte : ce qui a été déposé, le site si donné, et la demande.
pub fn message_d_import(dossier_marque: &Path, adresse: Option<&str>) -> String {
    let (fichiers, logo) = liste_de_la_charte(dossier_marque);
    let mut t = String::from("Voici la marque à importer.\n");
    if fichiers.is_empty() {
        t.push_str("Documents de charte : aucun.\n");
    } else {
        t.push_str(&format!("Documents de charte : {}.\n", fichiers.join(", ")));
    }
    match logo {
        Some(l) => t.push_str(&format!("Logo : {l}.\n")),
        None => t.push_str("Logo : aucun.\n"),
    }
    if let Some(a) = adresse.map(str::trim).filter(|a| !a.is_empty()) {
        t.push_str(&format!("Site de la marque : {a}\n"));
    }
    t.push_str(
        "Lis ces documents et propose la fiche de la marque avec marque_proposer. N'invente ni couleur \
         ni police absente des documents : dis ce qui manque.",
    );
    t
}

fn dossier_travail_regle(reglages: &EtatReglages) -> Result<PathBuf, String> {
    reglages
        .reglages
        .lock()
        .map_err(|_| "les réglages sont inaccessibles".to_string())?
        .dossier_travail
        .clone()
        .ok_or_else(|| "Aucun dossier de travail n'est choisi.".to_string())
}

/// Ouvre la session d'import d'une marque (dossier `marques/<dossier>/`) et envoie son premier message.
/// Le tour se suit par les événements `agent:*`, avec la clé `marques/<dossier>`.
#[tauri::command]
pub(crate) async fn marque_lancer_import(
    dossier: String,
    adresse: Option<String>,
    agents: State<'_, EtatAgents>,
    reglages: State<'_, EtatReglages>,
) -> Result<String, String> {
    let travail = dossier_travail_regle(&reglages)?;
    let (cle, chemin) = dossier_de_session_marque(&travail, &dossier)?;
    let message = message_d_import(&chemin, adresse.as_deref());
    agents.envoyer(&cle, &chemin, &message, &[])?;
    Ok(cle)
}

/// Envoie un message de la personne dans la session d'une marque (après le premier message d'import).
#[tauri::command]
pub(crate) async fn marque_agent_envoyer(
    dossier: String,
    texte: String,
    agents: State<'_, EtatAgents>,
    reglages: State<'_, EtatReglages>,
) -> Result<(), String> {
    let (cle, chemin) = dossier_de_session_marque(&dossier_travail_regle(&reglages)?, &dossier)?;
    agents.envoyer(&cle, &chemin, &texte, &[])
}

/// Arrête le tour en cours d'une session de marque.
#[tauri::command]
pub(crate) async fn marque_agent_annuler(
    dossier: String,
    agents: State<'_, EtatAgents>,
    reglages: State<'_, EtatReglages>,
) -> Result<(), String> {
    let (cle, _) = dossier_de_session_marque(&dossier_travail_regle(&reglages)?, &dossier)?;
    agents.annuler(&cle).await;
    Ok(())
}

/// Ferme la session d'une marque (la discussion écrite reste).
#[tauri::command]
pub(crate) async fn marque_agent_fermer(
    dossier: String,
    agents: State<'_, EtatAgents>,
    reglages: State<'_, EtatReglages>,
) -> Result<(), String> {
    let (cle, _) = dossier_de_session_marque(&dossier_travail_regle(&reglages)?, &dossier)?;
    agents.fermer(&cle).await;
    Ok(())
}

/// Répond à une carte de la session d'une marque.
#[tauri::command]
pub(crate) async fn marque_agent_repondre(
    dossier: String,
    id: String,
    reponse: ReponseCarte,
    agents: State<'_, EtatAgents>,
    reglages: State<'_, EtatReglages>,
) -> Result<(), String> {
    let (cle, _) = dossier_de_session_marque(&dossier_travail_regle(&reglages)?, &dossier)?;
    agents.repondre(&cle, &id, reponse)
}

/// Où en est la session d'une marque : tour en cours, cartes en attente.
#[tauri::command]
pub(crate) async fn marque_agent_statut(
    dossier: String,
    agents: State<'_, EtatAgents>,
    reglages: State<'_, EtatReglages>,
) -> Result<StatutSession, String> {
    let (cle, _) = dossier_de_session_marque(&dossier_travail_regle(&reglages)?, &dossier)?;
    Ok(agents.statut(&cle))
}

/// Le journal de discussion d'une marque (`<marque>/.champ/discussion.jsonl`).
#[tauri::command]
pub(crate) async fn marque_discussion_lire(
    dossier: String,
    reglages: State<'_, EtatReglages>,
) -> Result<Vec<EntreeDiscussion>, String> {
    let (_, chemin) = dossier_de_session_marque(&dossier_travail_regle(&reglages)?, &dossier)?;
    discussion::lire(&chemin).map_err(|e| format!("Impossible de lire la discussion : {e}"))
}

/// Dossier du faux agent ACP (Node, sans modèle ni réseau), dans le dépôt.
fn dossier_faux_agent() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../crates/champ-agent/tests/faux-agent")
}

/// Le fichier d'un scénario du faux agent : un chemin existant tel quel, sinon un nom court (`demo`,
/// avec ou sans `.json`) cherché dans `scenarios/`.
pub fn scenario_faux_agent(valeur: &str) -> Result<PathBuf, String> {
    let direct = PathBuf::from(valeur);
    if direct.is_file() {
        return Ok(direct);
    }
    let nom = valeur.strip_suffix(".json").unwrap_or(valeur);
    let court = dossier_faux_agent()
        .join("scenarios")
        .join(format!("{nom}.json"));
    if !nom.contains(['/', '\\']) && court.is_file() {
        return Ok(court);
    }
    Err(format!(
        "CHAMP_FAUX_AGENT : scénario « {valeur} » introuvable (ni fichier, ni nom dans \
         crates/champ-agent/tests/faux-agent/scenarios/)."
    ))
}

/// Développement seulement : la commande du faux agent pour ce scénario, et la détection qui le présente
/// comme l'agent « Faux agent ». Le type d'agent ne change pas : il passe pour un Gemini CLI (qui ne
/// demande ni Node ni adaptateur), avec « Faux agent » en version.
pub fn faux_agent_de_dev(valeur: &str) -> Result<(CommandeAgent, Detection), String> {
    let scenario = scenario_faux_agent(valeur)?;
    let script = dossier_faux_agent().join("faux-agent.mjs");
    let commande = CommandeAgent {
        programme: PathBuf::from("node"),
        args: vec![
            script.display().to_string(),
            "--scenario".into(),
            scenario.display().to_string(),
        ],
        env: vec![],
    };
    let nom = scenario
        .file_stem()
        .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
    let detection = Detection {
        agents: vec![AgentTrouve {
            genre: GenreAgent::Gemini,
            executable: script,
            version: Some(format!("Faux agent ({nom})")),
        }],
        outils: Outils::default(),
        node_installable: false,
    };
    Ok((commande, detection))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn le_message_d_import_liste_la_charte_le_logo_et_le_site() {
        let t = tempfile::tempdir().unwrap();
        let (dossier, mut m) =
            champ_core::marques::creer(t.path().join("marques"), "Acme").unwrap();
        std::fs::write(dossier.join("charte/guide.pdf"), "x").unwrap();
        m.logo = Some("logo.svg".into());
        champ_core::marques::ecrire(&dossier, &m).unwrap();
        let msg = message_d_import(&dossier, Some(" https://acme.example "));
        assert!(msg.contains("charte/guide.pdf") && msg.contains("Logo : logo.svg"));
        assert!(msg.contains("https://acme.example") && msg.contains("marque_proposer"));
        let sans = message_d_import(&dossier, None);
        assert!(!sans.contains("Site de la marque"));
        let (cle, chemin) = dossier_de_session_marque(t.path(), "acme").unwrap();
        assert_eq!(cle, "marques/acme");
        assert_eq!(chemin, dossier);
        assert!(dossier_de_session_marque(t.path(), "../x").is_err());
        assert!(dossier_de_session_marque(t.path(), "autre").is_err());
    }

    #[test]
    fn la_cle_de_l_agent_va_au_coffre_et_seulement_a_claude_code() {
        champ_secrets::utiliser_faux_coffre();
        assert_eq!(cle_agent_presente(), Ok(false));
        assert_eq!(variable_cle_agent(GenreAgent::ClaudeCode), None);
        assert!(cle_agent_enregistrer("  ").is_err());
        cle_agent_enregistrer(" sk-ant-test-1234 ").unwrap();
        assert_eq!(cle_agent_presente(), Ok(true));
        assert_eq!(
            variable_cle_agent(GenreAgent::ClaudeCode),
            Some((
                "ANTHROPIC_API_KEY".to_string(),
                "sk-ant-test-1234".to_string()
            ))
        );
        assert_eq!(variable_cle_agent(GenreAgent::Codex), None);
        assert_eq!(variable_cle_agent(GenreAgent::Gemini), None);
        cle_agent_retirer().unwrap();
        assert_eq!(cle_agent_presente(), Ok(false));
        assert_eq!(variable_cle_agent(GenreAgent::ClaudeCode), None);
    }

    fn trouve(genre: GenreAgent) -> AgentTrouve {
        AgentTrouve {
            genre,
            executable: PathBuf::from("/bin/x"),
            version: None,
        }
    }

    fn outils(node: bool, npm: bool) -> Outils {
        Outils {
            node: node.then(|| PathBuf::from("/bin/node")),
            npm: npm.then(|| PathBuf::from("/bin/npm")),
        }
    }

    #[test]
    fn aucun_agent_donne_une_phrase_simple() {
        let e = etat_agent(&Detection::default(), None, Path::new("/a"));
        assert_eq!(e.choisi, None);
        assert!(!e.node);
        assert!(e.probleme.unwrap().contains("Aucun agent"));
    }

    #[test]
    fn claude_sans_node_est_un_probleme_mais_pas_gemini() {
        let d = Detection {
            agents: vec![trouve(GenreAgent::ClaudeCode), trouve(GenreAgent::Gemini)],
            outils: outils(false, false),
            ..Detection::default()
        };
        let e = etat_agent(&d, None, Path::new("/a"));
        assert_eq!(e.choisi, Some(GenreAgent::ClaudeCode));
        assert!(e.probleme.unwrap().contains("Node.js"));
        let e = etat_agent(&d, Some(GenreAgent::Gemini), Path::new("/a"));
        assert_eq!(e.choisi, Some(GenreAgent::Gemini));
        assert_eq!(e.probleme, None);
    }

    #[test]
    fn node_installable_par_le_pack_n_est_pas_un_probleme() {
        let d = Detection {
            agents: vec![trouve(GenreAgent::ClaudeCode)],
            outils: outils(false, false),
            node_installable: true,
        };
        let e = etat_agent(&d, None, Path::new("/introuvable"));
        assert!(e.node);
        assert_eq!(e.probleme, None);
        // Pack indisponible pour cet ordinateur : le problème revient.
        let d = Detection {
            node_installable: false,
            ..d
        };
        assert!(etat_agent(&d, None, Path::new("/a"))
            .probleme
            .unwrap()
            .contains("Node.js"));
    }

    #[test]
    fn adaptateur_absent_sans_npm_est_un_probleme() {
        let d = Detection {
            agents: vec![trouve(GenreAgent::Codex)],
            outils: outils(true, false),
            ..Detection::default()
        };
        let e = etat_agent(&d, None, Path::new("/introuvable"));
        assert!(e.probleme.unwrap().contains("npm"));
        let d = Detection {
            outils: outils(true, true),
            ..d
        };
        assert_eq!(
            etat_agent(&d, None, Path::new("/introuvable")).probleme,
            None
        );
    }

    #[test]
    fn le_choix_enregistre_est_pris_s_il_est_trouve() {
        let d = Detection {
            agents: vec![trouve(GenreAgent::ClaudeCode), trouve(GenreAgent::Codex)],
            outils: outils(true, true),
            ..Detection::default()
        };
        let e = etat_agent(&d, Some(GenreAgent::Codex), Path::new("/a"));
        assert_eq!(e.choisi, Some(GenreAgent::Codex));
        // Un choix introuvable laisse la préférence par défaut.
        let e = etat_agent(&d, Some(GenreAgent::Gemini), Path::new("/a"));
        assert_eq!(e.choisi, Some(GenreAgent::ClaudeCode));
    }

    #[test]
    fn le_faux_agent_se_resout_par_nom_court_ou_chemin() {
        let court = scenario_faux_agent("demo").unwrap();
        assert!(court.ends_with("scenarios/demo.json"));
        assert_eq!(scenario_faux_agent("demo.json").unwrap(), court);
        assert_eq!(scenario_faux_agent(court.to_str().unwrap()).unwrap(), court);
        assert!(scenario_faux_agent("nexiste-pas")
            .unwrap_err()
            .contains("introuvable"));
        assert!(scenario_faux_agent("../x").is_err());
    }

    #[test]
    fn le_faux_agent_est_presente_sans_probleme() {
        let (commande, detection) = faux_agent_de_dev("demo").unwrap();
        assert_eq!(commande.programme, PathBuf::from("node"));
        assert_eq!(commande.args[1], "--scenario");
        let e = etat_agent(&detection, None, Path::new("/a"));
        assert_eq!(e.choisi, Some(GenreAgent::Gemini));
        assert_eq!(e.probleme, None);
        assert_eq!(e.trouves[0].version.as_deref(), Some("Faux agent (demo)"));
    }
}
