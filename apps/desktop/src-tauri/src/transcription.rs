//! Correction de la transcription d'une source (lot L4.12).
//!
//! # Pour l'interface
//!
//! `source` vaut `sources/x.mp4` (ou `x.mp4`), `projet` est le chemin du projet, comme pour
//! `transcription_lire`.
//!
//! - `transcription_ecrire(projet, source, mots: MotCorrige[])` remplace les mots de
//!   `transcriptions/<source>.json` et garde `langue`, `modele` et `duree_s`. Un mot sans `proba` prend 1
//!   (la personne l'a relu). Avant la première écriture, l'original est copié dans
//!   `transcriptions/.brut/<source>.json` ;
//! - `transcription_revenir(projet, source) -> Transcription` remet l'original et supprime la copie ;
//! - `transcription_originale_existe(projet, source) -> bool` dit s'il y a une version d'origine à retrouver.
//!
//! Le dossier `.brut` est caché : l'index (`champ-index`) ignore les dossiers dont le nom commence par un point,
//! l'original n'est donc pas cherché comme une seconde transcription.

use std::path::{Path, PathBuf};

use champ_transcribe::{Mot, Transcription};
use serde::Deserialize;
use tauri::State;

use crate::espace::EtatEspace;
use crate::sources::MoteurSources;

/// Un mot corrigé, tel que l'interface le renvoie.
#[derive(Debug, Clone, PartialEq, Deserialize, ts_rs::TS)]
#[ts(export)]
pub struct MotCorrige {
    pub texte: String,
    pub debut_s: f64,
    pub fin_s: f64,
    /// Confiance du mot d'origine s'il n'a pas changé ; absente = 1.
    #[serde(default)]
    #[ts(optional)]
    pub proba: Option<f32>,
}

/// Chemin relatif sous `sources/`, sans `..`, sans chemin absolu, sans segment vide.
fn rel_de(chemin: &str) -> Result<String, String> {
    let c = chemin.replace('\\', "/");
    let rel = c.strip_prefix("sources/").unwrap_or(&c);
    let sain = !rel.is_empty()
        && rel
            .split('/')
            .all(|s| !s.is_empty() && s != "." && s != ".." && !s.contains(':'));
    if sain && !Path::new(rel).is_absolute() {
        Ok(rel.to_string())
    } else {
        Err(format!(
            "« {chemin} » n'est pas un chemin de source valide."
        ))
    }
}

fn chemin_courant(dossier: &Path, rel: &str) -> PathBuf {
    dossier.join("transcriptions").join(format!("{rel}.json"))
}

fn chemin_brut(dossier: &Path, rel: &str) -> PathBuf {
    dossier
        .join("transcriptions")
        .join(".brut")
        .join(format!("{rel}.json"))
}

fn lire(fichier: &Path, rel: &str) -> Result<Transcription, String> {
    let texte = std::fs::read_to_string(fichier)
        .map_err(|_| format!("« sources/{rel} » n'a pas encore de transcription."))?;
    serde_json::from_str(&texte)
        .map_err(|e| format!("La transcription de « sources/{rel} » est illisible : {e}"))
}

/// Écrit `contenu` dans un fichier temporaire voisin, puis le renomme sur `cible`.
fn ecrire_atomique(cible: &Path, contenu: &[u8]) -> Result<(), String> {
    let parent = cible.parent().ok_or("Chemin d'écriture invalide.")?;
    std::fs::create_dir_all(parent)
        .map_err(|e| format!("Impossible de créer « {} » : {e}", parent.display()))?;
    let nom = cible
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let temporaire = parent.join(format!(".{nom}.tmp"));
    std::fs::write(&temporaire, contenu)
        .map_err(|e| format!("Impossible d'écrire « {} » : {e}", temporaire.display()))?;
    std::fs::rename(&temporaire, cible).map_err(|e| {
        let _ = std::fs::remove_file(&temporaire);
        format!("Impossible d'enregistrer « {} » : {e}", cible.display())
    })
}

fn valider(mots: &[MotCorrige]) -> Result<(), String> {
    for (i, m) in mots.iter().enumerate() {
        if !m.debut_s.is_finite() || !m.fin_s.is_finite() || m.debut_s < 0.0 || m.fin_s < m.debut_s
        {
            return Err(format!("Le mot n° {} a des temps invalides.", i + 1));
        }
        if m.texte.trim().is_empty() {
            return Err(format!("Le mot n° {} est vide.", i + 1));
        }
    }
    Ok(())
}

/// Remplace les mots de la transcription ; sauvegarde l'original à la première écriture.
pub fn ecrire(dossier: &Path, source: &str, mots: Vec<MotCorrige>) -> Result<(), String> {
    let rel = rel_de(source)?;
    valider(&mots)?;
    let courant = chemin_courant(dossier, &rel);
    let actuelle = lire(&courant, &rel)?;
    let brut = chemin_brut(dossier, &rel);
    if !brut.exists() {
        let original = std::fs::read(&courant)
            .map_err(|e| format!("Impossible de lire « {} » : {e}", courant.display()))?;
        ecrire_atomique(&brut, &original)?;
    }
    let nouvelle = Transcription {
        mots: mots
            .into_iter()
            .map(|m| Mot {
                texte: m.texte.trim().to_string(),
                debut_s: m.debut_s,
                fin_s: m.fin_s,
                proba: m.proba.unwrap_or(1.0),
            })
            .collect(),
        ..actuelle
    };
    let json = serde_json::to_vec_pretty(&nouvelle).map_err(|e| e.to_string())?;
    ecrire_atomique(&courant, &json)
}

/// Remet la version d'origine et supprime la copie.
pub fn revenir(dossier: &Path, source: &str) -> Result<Transcription, String> {
    let rel = rel_de(source)?;
    let brut = chemin_brut(dossier, &rel);
    if !brut.is_file() {
        return Err(format!(
            "« sources/{rel} » n'a pas de version d'origine à retrouver."
        ));
    }
    let original = lire(&brut, &rel)?;
    let octets = std::fs::read(&brut).map_err(|e| e.to_string())?;
    ecrire_atomique(&chemin_courant(dossier, &rel), &octets)?;
    let _ = std::fs::remove_file(&brut);
    Ok(original)
}

pub fn originale_existe(dossier: &Path, source: &str) -> Result<bool, String> {
    let rel = rel_de(source)?;
    Ok(chemin_brut(dossier, &rel).is_file())
}

#[tauri::command]
pub async fn transcription_ecrire(
    projet: String,
    source: String,
    mots: Vec<MotCorrige>,
    espace: State<'_, EtatEspace>,
    sources: State<'_, MoteurSources>,
) -> Result<(), String> {
    let (cle, dossier) = espace.dossier_projet(&projet)?;
    ecrire(&dossier, &source, mots)?;
    // La recherche doit trouver le texte corrigé.
    sources.reindexer(&cle, &dossier, &source);
    Ok(())
}

#[tauri::command]
pub async fn transcription_revenir(
    projet: String,
    source: String,
    espace: State<'_, EtatEspace>,
    sources: State<'_, MoteurSources>,
) -> Result<Transcription, String> {
    let (cle, dossier) = espace.dossier_projet(&projet)?;
    let resultat = revenir(&dossier, &source)?;
    // La recherche doit trouver le texte corrigé.
    sources.reindexer(&cle, &dossier, &source);
    Ok(resultat)
}

#[tauri::command]
pub async fn transcription_originale_existe(
    projet: String,
    source: String,
    espace: State<'_, EtatEspace>,
) -> Result<bool, String> {
    let (_, dossier) = espace.dossier_projet(&projet)?;
    originale_existe(&dossier, &source)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    fn mot(t: &str, d: f64, f: f64) -> Mot {
        Mot {
            texte: t.into(),
            debut_s: d,
            fin_s: f,
            proba: 0.4,
        }
    }

    fn corrige(t: &str, d: f64, f: f64) -> MotCorrige {
        MotCorrige {
            texte: t.into(),
            debut_s: d,
            fin_s: f,
            proba: None,
        }
    }

    fn preparer(dossier: &Path) -> Transcription {
        let t = Transcription {
            langue: "fr".into(),
            modele: "small-q5_1".into(),
            duree_s: 3.0,
            mots: vec![mot("Bonjour", 0.0, 1.0), mot("monde.", 1.0, 2.0)],
        };
        let f = chemin_courant(dossier, "a/b.mp4");
        std::fs::create_dir_all(f.parent().unwrap()).unwrap();
        std::fs::write(&f, serde_json::to_string(&t).unwrap()).unwrap();
        t
    }

    #[test]
    fn ecrire_garde_les_metadonnees_et_sauvegarde_l_original_une_fois() {
        let d = TempDir::new().unwrap();
        let origine = preparer(d.path());
        ecrire(
            d.path(),
            "sources/a/b.mp4",
            vec![corrige("Salut", 0.0, 1.0), corrige("monde.", 1.0, 2.0)],
        )
        .unwrap();
        let apres = lire(&chemin_courant(d.path(), "a/b.mp4"), "a/b.mp4").unwrap();
        assert_eq!(apres.langue, "fr");
        assert_eq!(apres.modele, "small-q5_1");
        assert_eq!(apres.duree_s, 3.0);
        assert_eq!(apres.mots[0].texte, "Salut");
        assert_eq!(apres.mots[0].proba, 1.0);
        let brut = lire(&chemin_brut(d.path(), "a/b.mp4"), "a/b.mp4").unwrap();
        assert_eq!(brut, origine);
        // une seconde écriture ne touche pas à l'original
        ecrire(d.path(), "a/b.mp4", vec![corrige("Hello", 0.0, 2.0)]).unwrap();
        let brut = lire(&chemin_brut(d.path(), "a/b.mp4"), "a/b.mp4").unwrap();
        assert_eq!(brut, origine);
        assert!(originale_existe(d.path(), "sources/a/b.mp4").unwrap());
        // pas de fichier temporaire oublié
        let restes: Vec<_> = std::fs::read_dir(d.path().join("transcriptions/a"))
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(restes, vec!["b.mp4.json"]);
    }

    #[test]
    fn revenir_remet_l_original_et_supprime_la_copie() {
        let d = TempDir::new().unwrap();
        let origine = preparer(d.path());
        assert!(!originale_existe(d.path(), "a/b.mp4").unwrap());
        assert!(revenir(d.path(), "a/b.mp4").is_err());
        ecrire(d.path(), "a/b.mp4", vec![corrige("Autre", 0.0, 1.0)]).unwrap();
        let rendu = revenir(d.path(), "sources/a/b.mp4").unwrap();
        assert_eq!(rendu, origine);
        assert_eq!(
            lire(&chemin_courant(d.path(), "a/b.mp4"), "a/b.mp4").unwrap(),
            origine
        );
        assert!(!originale_existe(d.path(), "a/b.mp4").unwrap());
    }

    #[test]
    fn la_copie_est_dans_un_dossier_cache() {
        let b = chemin_brut(Path::new("/p"), "a/b.mp4");
        assert!(b.ends_with("transcriptions/.brut/a/b.mp4.json"));
    }

    #[test]
    fn chemins_dangereux_refuses() {
        let d = TempDir::new().unwrap();
        preparer(d.path());
        for s in [
            "../x.mp4",
            "sources/../x.mp4",
            "sources/a/../../x",
            "/etc/passwd",
            "sources/",
            "",
            "sources//a",
            "C:/x",
        ] {
            assert!(
                ecrire(d.path(), s, vec![corrige("a", 0.0, 1.0)]).is_err(),
                "{s}"
            );
            assert!(revenir(d.path(), s).is_err(), "{s}");
            assert!(originale_existe(d.path(), s).is_err(), "{s}");
        }
    }

    #[test]
    fn mots_invalides_et_transcription_absente() {
        let d = TempDir::new().unwrap();
        assert!(ecrire(d.path(), "a.mp4", vec![corrige("a", 0.0, 1.0)])
            .unwrap_err()
            .contains("pas encore de transcription"));
        preparer(d.path());
        assert!(ecrire(d.path(), "a/b.mp4", vec![corrige("a", 2.0, 1.0)]).is_err());
        assert!(ecrire(d.path(), "a/b.mp4", vec![corrige("  ", 0.0, 1.0)]).is_err());
        assert!(ecrire(d.path(), "a/b.mp4", vec![corrige("a", f64::NAN, 1.0)]).is_err());
        assert!(!chemin_brut(d.path(), "a/b.mp4").exists());
    }

    #[test]
    fn l_index_ne_voit_pas_l_original() {
        let d = TempDir::new().unwrap();
        preparer(d.path());
        ecrire(d.path(), "a/b.mp4", vec![corrige("Autre", 0.0, 1.0)]).unwrap();
        let visibles: Vec<String> = std::fs::read_dir(d.path().join("transcriptions"))
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|n| !n.starts_with('.'))
            .collect();
        assert_eq!(visibles, vec!["a"]);
    }
}
