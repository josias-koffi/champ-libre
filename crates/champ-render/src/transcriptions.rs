//! Transcriptions livrées avec un rendu : copie du `.json` et d'un `.txt` lisible (lot L4.13).
//!
//! Pour chaque source entendue dans le film : `rendus/vN/transcriptions/<chemin sous sources>.json`
//! (copie de la transcription corrigée, telle quelle) et `….txt` : des paragraphes d'environ 15 s, chacun
//! précédé de son timecode `[mm:ss]`.

use std::fs;
use std::path::Path;

use champ_core::sous_titres::MotHorodate;

use crate::sous_titres::{fichier_transcription, lire_transcription, Lecture};

/// Durée visée d'un paragraphe, en secondes.
const PARAGRAPHE_S: f64 = 15.0;
/// Au-delà, on coupe même sans fin de phrase.
const PARAGRAPHE_MAX_S: f64 = 25.0;

fn timecode(s: f64) -> String {
    let t = s.max(0.0) as u64;
    format!("[{:02}:{:02}]", t / 60, t % 60)
}

/// Le texte lisible d'une transcription : un paragraphe d'environ 15 s par bloc, précédé de son timecode.
/// On coupe de préférence à la fin d'une phrase ; un blanc sépare deux paragraphes.
pub fn texte_lisible(mots: &[MotHorodate]) -> String {
    let mut sortie = String::new();
    let mut courant: Vec<&str> = Vec::new();
    let mut debut = 0.0;
    let fermer = |courant: &mut Vec<&str>, debut: f64, sortie: &mut String| {
        if courant.is_empty() {
            return;
        }
        if !sortie.is_empty() {
            sortie.push('\n');
        }
        sortie.push_str(&format!("{} {}\n", timecode(debut), courant.join(" ")));
        courant.clear();
    };
    for m in mots {
        let t = m.texte.trim();
        if t.is_empty() {
            continue;
        }
        if courant.is_empty() {
            debut = m.debut_s;
        }
        courant.push(t);
        let ecoule = m.fin_s - debut;
        let fin_de_phrase = t.ends_with(['.', '?', '!', '…']);
        if (ecoule >= PARAGRAPHE_S && fin_de_phrase) || ecoule >= PARAGRAPHE_MAX_S {
            fermer(&mut courant, debut, &mut sortie);
        }
    }
    fermer(&mut courant, debut, &mut sortie);
    sortie
}

/// Copie les transcriptions des `sources` dans `version/transcriptions/` et y écrit les `.txt`.
/// Renvoie les fichiers écrits (relatifs à `version`) et les avertissements.
pub fn copier(projet: &Path, version: &Path, sources: &[String]) -> (Vec<String>, Vec<String>) {
    let (mut fichiers, mut avertissements) = (Vec::new(), Vec::new());
    for source in sources {
        let rel = source.strip_prefix("sources/").unwrap_or(source);
        let mots = match lire_transcription(projet, source) {
            Lecture::Ok(mots, _) => mots,
            Lecture::Absente => {
                avertissements.push(format!(
                    "Pas de transcription à joindre : {source} n'est pas transcrite."
                ));
                continue;
            }
            Lecture::Illisible(e) => {
                avertissements.push(format!(
                    "Pas de transcription à joindre : celle de {source} est illisible ({e})."
                ));
                continue;
            }
        };
        let json = version.join("transcriptions").join(format!("{rel}.json"));
        let txt = version.join("transcriptions").join(format!("{rel}.txt"));
        let resultat = json
            .parent()
            .map_or(Ok(()), fs::create_dir_all)
            .and_then(|()| fs::copy(fichier_transcription(projet, source), &json).map(|_| ()))
            .and_then(|()| fs::write(&txt, texte_lisible(&mots)));
        match resultat {
            Ok(()) => {
                fichiers.push(format!("transcriptions/{rel}.json"));
                fichiers.push(format!("transcriptions/{rel}.txt"));
            }
            Err(e) => avertissements.push(format!(
                "Impossible de joindre la transcription de {source} : {e}."
            )),
        }
    }
    (fichiers, avertissements)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mots(texte: &str, pas: f64) -> Vec<MotHorodate> {
        texte
            .split_whitespace()
            .enumerate()
            .map(|(i, t)| MotHorodate::new(t, i as f64 * pas, (i + 1) as f64 * pas))
            .collect()
    }

    #[test]
    fn paragraphes_de_quinze_secondes_avec_timecode() {
        // 1 mot par seconde : phrases de 10 mots.
        let texte: Vec<String> = (0..40)
            .map(|i| {
                if i % 10 == 9 {
                    format!("m{i}.")
                } else {
                    format!("m{i}")
                }
            })
            .collect();
        let txt = texte_lisible(&mots(&texte.join(" "), 1.0));
        let paragraphes: Vec<&str> = txt.split("\n\n").collect();
        // Fin de phrase à 20 s (≥ 15 s), puis 20 s encore : deux paragraphes.
        assert_eq!(paragraphes.len(), 2, "{txt}");
        assert!(paragraphes[0].starts_with("[00:00] m0 m1"));
        assert!(paragraphes[1].starts_with("[00:20] m20"));
        assert!(txt.ends_with("m39.\n"));
    }

    #[test]
    fn coupe_sans_ponctuation_apres_vingt_cinq_secondes() {
        let t: String = (0..30).map(|i| format!("a{i} ")).collect();
        let txt = texte_lisible(&mots(&t, 1.0));
        assert!(txt.contains("\n\n[00:25] a25"), "{txt}");
    }

    #[test]
    fn minutes_au_dela_de_soixante() {
        assert_eq!(timecode(75.0 * 60.0 + 3.0), "[75:03]");
        assert_eq!(texte_lisible(&[]), "");
    }

    #[test]
    fn copie_json_et_txt() {
        let projet = tempfile::tempdir().unwrap();
        let version = tempfile::tempdir().unwrap();
        let dossier = projet.path().join("transcriptions/a");
        fs::create_dir_all(&dossier).unwrap();
        fs::write(
            dossier.join("b.mp4.json"),
            r#"{"langue":"fr","modele":"x","duree_s":3.0,"mots":[{"texte":"Salut","debut_s":0.0,"fin_s":1.0,"proba":1.0},{"texte":"monde.","debut_s":1.0,"fin_s":2.0,"proba":1.0}]}"#,
        )
        .unwrap();
        let (f, w) = copier(
            projet.path(),
            version.path(),
            &["sources/a/b.mp4".into(), "sources/c.mp4".into()],
        );
        assert_eq!(
            f,
            ["transcriptions/a/b.mp4.json", "transcriptions/a/b.mp4.txt"]
        );
        assert_eq!(w.len(), 1);
        assert!(w[0].contains("sources/c.mp4"));
        let txt = fs::read_to_string(version.path().join("transcriptions/a/b.mp4.txt")).unwrap();
        assert_eq!(txt, "[00:00] Salut monde.\n");
        assert!(version.path().join("transcriptions/a/b.mp4.json").is_file());
    }
}
