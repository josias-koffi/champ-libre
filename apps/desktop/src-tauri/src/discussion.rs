//! Le journal de discussion d'un projet : `<projet>/.champ/discussion.jsonl`, une ligne JSON par entrée.
//!
//! Le journal survit au redémarrage de l'app. La session avec l'agent, elle, repart neuve : il n'y a pas
//! de reprise de session ACP en L2, l'agent ne se souvient donc pas de ce qui est écrit ici. `.champ/` est
//! ignoré par la surveillance du disque : écrire le journal ne produit aucun événement d'arbre.

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};

use champ_agent::{FinDeTour, StatutAgent};
use champ_core::autonomie::GenreAction;
use serde::{Deserialize, Serialize};
use time::format_description::well_known::Rfc3339;
use time::OffsetDateTime;

use crate::cartes::{Carte, ReponseCarte};

/// Nom du journal, dans le dossier `.champ/` du projet.
pub const FICHIER_DISCUSSION: &str = "discussion.jsonl";

/// Ce que dit une entrée du journal.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[serde(tag = "type", rename_all = "snake_case")]
#[ts(export)]
pub enum ContenuEntree {
    /// Un message de la personne.
    Personne {
        /// Le texte.
        texte: String,
    },
    /// Un bloc de texte continu de l'agent.
    Agent {
        /// Le texte.
        texte: String,
    },
    /// Un outil de l'agent, une seule entrée, à son statut final.
    Outil {
        /// Identifiant de l'appel.
        id: String,
        /// Titre lisible.
        titre: String,
        /// Genre d'action.
        genre: GenreAction,
        /// Statut final (ou dernier connu si le tour s'est arrêté avant).
        statut: StatutAgent,
    },
    /// Une carte montrée à la personne. Sans réponse : elle a expiré (annulation, fermeture, redémarrage).
    Carte {
        /// La carte.
        carte: Carte,
        /// La réponse, si la personne en a donné une.
        reponse: Option<ReponseCarte>,
    },
    /// Une action que l'autonomie a laissé passer sans demander.
    AccordeSeul {
        /// Titre de l'action.
        titre: String,
    },
    /// Fin d'un tour.
    Fin {
        /// Comment le tour s'est terminé.
        fin: FinDeTour,
    },
    /// Une erreur pendant un tour.
    Erreur {
        /// Message lisible.
        message: String,
    },
}

/// Une ligne du journal.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export)]
pub struct EntreeDiscussion {
    /// Quand, en RFC 3339 (UTC).
    pub quand: String,
    /// Ce qui s'est passé.
    pub contenu: ContenuEntree,
}

impl EntreeDiscussion {
    /// Une entrée datée de maintenant.
    pub fn maintenant(contenu: ContenuEntree) -> Self {
        let quand = OffsetDateTime::now_utc()
            .format(&Rfc3339)
            .unwrap_or_default();
        Self { quand, contenu }
    }
}

/// Chemin du journal d'un projet.
pub fn chemin_journal(dossier_projet: &Path) -> PathBuf {
    dossier_projet.join(".champ").join(FICHIER_DISCUSSION)
}

/// Ajoute une entrée au journal (crée `.champ/` au besoin).
pub fn ajouter(dossier_projet: &Path, entree: &EntreeDiscussion) -> std::io::Result<()> {
    let chemin = chemin_journal(dossier_projet);
    if let Some(parent) = chemin.parent() {
        fs::create_dir_all(parent)?;
    }
    let mut ligne = serde_json::to_string(entree).map_err(std::io::Error::other)?;
    ligne.push('\n');
    let mut fichier = OpenOptions::new().create(true).append(true).open(chemin)?;
    // Une seule écriture : la ligne n'est jamais coupée par une autre.
    fichier.write_all(ligne.as_bytes())
}

/// Lit le journal. Un journal absent donne une liste vide ; les lignes illisibles sont ignorées.
pub fn lire(dossier_projet: &Path) -> std::io::Result<Vec<EntreeDiscussion>> {
    let octets = match fs::read(chemin_journal(dossier_projet)) {
        Ok(o) => o,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(e),
    };
    Ok(String::from_utf8_lossy(&octets)
        .lines()
        .filter_map(|l| serde_json::from_str(l.trim()).ok())
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ecrire_puis_lire_ignore_les_lignes_illisibles() {
        let t = tempfile::tempdir().unwrap();
        assert!(lire(t.path()).unwrap().is_empty());
        let a = EntreeDiscussion::maintenant(ContenuEntree::Personne { texte: "a".into() });
        let b = EntreeDiscussion::maintenant(ContenuEntree::Fin {
            fin: FinDeTour::Termine,
        });
        ajouter(t.path(), &a).unwrap();
        let mut f = OpenOptions::new()
            .append(true)
            .open(chemin_journal(t.path()))
            .unwrap();
        f.write_all(b"pas du json\n{\"quand\":1}\n\n").unwrap();
        ajouter(t.path(), &b).unwrap();
        assert_eq!(lire(t.path()).unwrap(), vec![a, b]);
    }

    #[test]
    fn la_date_est_en_rfc3339() {
        let e = EntreeDiscussion::maintenant(ContenuEntree::Erreur {
            message: "x".into(),
        });
        assert!(OffsetDateTime::parse(&e.quand, &Rfc3339).is_ok());
    }
}
