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
#[allow(clippy::large_enum_variant)]
pub enum ContenuEntree {
    /// Un message de la personne.
    Personne {
        /// Le texte.
        texte: String,
        /// Les fichiers joints au message (`sources/…`). Absent des anciennes lignes du journal.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        fichiers: Vec<String>,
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

/// Un fichier joint à un message : son chemin `sources/…` et sa durée si on la connaît.
#[derive(Debug, Clone, PartialEq)]
pub struct FichierJoint {
    /// `sources/<relatif>`.
    pub chemin: String,
    /// Durée en secondes, quand la source a été sondée.
    pub duree_s: Option<f64>,
}

/// Vérifie les chemins des fichiers joints : sous `sources/`, sans `..`, ni chemin absolu.
///
/// # Erreurs
/// Un message lisible pour le premier chemin refusé.
pub fn valider_fichiers(fichiers: &[String]) -> Result<(), String> {
    for f in fichiers {
        let reste = f.strip_prefix("sources/").unwrap_or("");
        let mauvais = reste.trim().is_empty()
            || f.contains('\\')
            || f.contains('\0')
            || f.split('/').any(|p| p == ".." || p == ".");
        if mauvais {
            return Err(format!(
                "« {f} » n'est pas un fichier du dossier sources/ : il ne peut pas être joint."
            ));
        }
    }
    Ok(())
}

/// `1:00`, ou `1:12:04` à partir d'une heure.
pub fn formater_duree(secondes: f64) -> String {
    let s = secondes.max(0.0).round() as u64;
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, (s % 3600) / 60, s % 60)
    } else {
        format!("{}:{:02}", s / 60, s % 60)
    }
}

/// Le texte du message quand la personne n'a rien écrit et n'envoie que des fichiers.
pub fn texte_sans_mot(fichiers: &[FichierJoint]) -> String {
    let liste: Vec<&str> = fichiers.iter().map(|f| f.chemin.as_str()).collect();
    format!("J'ai ajouté {}.", liste.join(", "))
}

/// Le texte reçu par l'agent : le message, suivi d'une ligne « Fichiers joints : … » s'il y en a.
/// Cette ligne n'est pas gardée dans le journal.
pub fn texte_pour_agent(texte: &str, fichiers: &[FichierJoint]) -> String {
    if fichiers.is_empty() {
        return texte.to_string();
    }
    let liste: Vec<String> = fichiers
        .iter()
        .map(|f| match f.duree_s {
            Some(d) => format!("{} ({})", f.chemin, formater_duree(d)),
            None => f.chemin.clone(),
        })
        .collect();
    format!("{texte}\n\nFichiers joints : {}", liste.join(", "))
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
        let a = EntreeDiscussion::maintenant(ContenuEntree::Personne {
            texte: "a".into(),
            fichiers: vec![],
        });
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

    fn joint(chemin: &str, duree_s: Option<f64>) -> FichierJoint {
        FichierJoint {
            chemin: chemin.into(),
            duree_s,
        }
    }

    #[test]
    fn une_ancienne_ligne_sans_fichiers_se_relit() {
        let t = tempfile::tempdir().unwrap();
        fs::create_dir_all(t.path().join(".champ")).unwrap();
        fs::write(
            chemin_journal(t.path()),
            "{\"quand\":\"x\",\"contenu\":{\"type\":\"personne\",\"texte\":\"Salut\"}}\n",
        )
        .unwrap();
        let e = lire(t.path()).unwrap();
        assert_eq!(
            e[0].contenu,
            ContenuEntree::Personne {
                texte: "Salut".into(),
                fichiers: vec![]
            }
        );
    }

    #[test]
    fn les_fichiers_joints_s_ecrivent_et_se_relisent_sans_encombrer_les_messages_simples() {
        let t = tempfile::tempdir().unwrap();
        let avec = EntreeDiscussion::maintenant(ContenuEntree::Personne {
            texte: "Résume".into(),
            fichiers: vec!["sources/essai.mp4".into()],
        });
        let sans = EntreeDiscussion::maintenant(ContenuEntree::Personne {
            texte: "Merci".into(),
            fichiers: vec![],
        });
        ajouter(t.path(), &avec).unwrap();
        ajouter(t.path(), &sans).unwrap();
        let brut = fs::read_to_string(chemin_journal(t.path())).unwrap();
        let lignes: Vec<&str> = brut.lines().collect();
        assert!(lignes[0].contains("\"fichiers\":[\"sources/essai.mp4\"]"));
        assert!(!lignes[1].contains("fichiers"));
        assert_eq!(lire(t.path()).unwrap(), vec![avec, sans]);
    }

    #[test]
    fn les_chemins_hors_de_sources_sont_refuses() {
        assert!(
            valider_fichiers(&["sources/a.mp4".into(), "sources/sous/b (2).mp4".into()]).is_ok()
        );
        assert!(valider_fichiers(&[]).is_ok());
        for mauvais in [
            "essai.mp4",
            "/etc/passwd",
            "sources/../secret.txt",
            "sources/..",
            "sources/",
            "sources",
            "rendus/v1/film.mp4",
            "sources\\a.mp4",
            "autre/sources/a.mp4",
        ] {
            assert!(
                valider_fichiers(&["sources/ok.mp4".into(), mauvais.into()]).is_err(),
                "{mauvais}"
            );
        }
    }

    #[test]
    fn le_texte_pour_l_agent_ajoute_une_ligne_jointe_seulement_s_il_y_a_des_fichiers() {
        assert_eq!(texte_pour_agent("Salut", &[]), "Salut");
        let t = texte_pour_agent(
            "Résume",
            &[
                joint("sources/essai.mp4", Some(60.0)),
                joint("sources/voix.mp3", None),
            ],
        );
        assert_eq!(
            t,
            "Résume\n\nFichiers joints : sources/essai.mp4 (1:00), sources/voix.mp3"
        );
        assert_eq!(formater_duree(4324.0), "1:12:04");
        assert_eq!(
            texte_sans_mot(&[joint("sources/essai.mp4", None)]),
            "J'ai ajouté sources/essai.mp4."
        );
    }
}
