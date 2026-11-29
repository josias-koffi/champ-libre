//! Quel agent est disponible : détection au démarrage, choix de la personne, phrase simple s'il y a un
//! problème. Rien ici ne dépend de la fenêtre Tauri.

use std::path::{Path, PathBuf};

use champ_agent::CommandeAgent;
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
