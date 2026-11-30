//! Orchestration : extraction, découpe, transcription morceau par morceau avec reprise, garde-fous,
//! écriture atomique du résultat.
//!
//! Disposition sur le disque, dans le dossier `transcriptions/` du projet :
//! `<relatif>` est le chemin de la source sous `sources/` (`clip.mov`, `a/b.mp4`), extension comprise :
//! - `<relatif>.json` : le résultat final (`a/b.mp4.json`) ;
//! - `.travail/<relatif>/reprise.json` : empreinte de la source, du modèle et de la langue demandée ;
//! - `.travail/<relatif>/morceau-0007.json` : un fichier par morceau terminé.
//!
//! Le dossier de travail est supprimé quand le résultat est écrit. Si l'empreinte ne correspond plus
//! (source modifiée, autre modèle, autre langue), il est vidé et tout est refait.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use serde::{Deserialize, Serialize};

use crate::audio::{extraire_audio, ErreurAudio, FREQUENCE};
use crate::decoupe::decouper;
use crate::garde_fous;
use crate::moteur::{ErreurMoteur, Moteur};
use crate::{Mot, Transcription};

#[derive(Debug, thiserror::Error)]
pub enum Erreur {
    #[error("transcription annulée")]
    Annule,
    #[error(transparent)]
    Audio(#[from] ErreurAudio),
    #[error("moteur de transcription (morceau {morceau}) : {source}")]
    Moteur {
        morceau: usize,
        source: ErreurMoteur,
    },
    #[error("{chemin} : {source}")]
    Io {
        chemin: PathBuf,
        source: std::io::Error,
    },
    #[error("JSON ({chemin}) : {source}")]
    Json {
        chemin: PathBuf,
        source: serde_json::Error,
    },
}

fn io(chemin: &Path) -> impl FnOnce(std::io::Error) -> Erreur + '_ {
    move |source| Erreur::Io {
        chemin: chemin.to_path_buf(),
        source,
    }
}

/// Morceaux faits sur le total.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Progression {
    pub faits: usize,
    pub total: usize,
}

/// Taille et date de modification de la source : suffit à voir qu'elle a changé.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Empreinte {
    pub taille: u64,
    pub modif_ms: u128,
}

pub fn empreinte_source(source: &Path) -> Result<Empreinte, Erreur> {
    let meta = fs::metadata(source).map_err(io(source))?;
    let modif_ms = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_millis());
    Ok(Empreinte {
        taille: meta.len(),
        modif_ms,
    })
}

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Reprise {
    source: Empreinte,
    modele: String,
    langue: Option<String>,
}

#[derive(Debug, Serialize, Deserialize)]
struct MorceauFait {
    langue: Option<String>,
    /// Mots déjà décalés : temps depuis le début de la source.
    mots: Vec<Mot>,
}

/// Écrit `contenu` dans un fichier temporaire voisin, puis le renomme.
fn ecrire_atomique(chemin: &Path, contenu: &[u8]) -> Result<(), Erreur> {
    let mut tmp = chemin.as_os_str().to_owned();
    tmp.push(".tmp");
    let tmp = PathBuf::from(tmp);
    fs::write(&tmp, contenu).map_err(io(&tmp))?;
    fs::rename(&tmp, chemin).map_err(io(chemin))
}

fn ecrire_json<T: Serialize>(chemin: &Path, valeur: &T) -> Result<(), Erreur> {
    let octets = serde_json::to_vec_pretty(valeur).map_err(|source| Erreur::Json {
        chemin: chemin.to_path_buf(),
        source,
    })?;
    ecrire_atomique(chemin, &octets)
}

fn lire_json<T: for<'de> Deserialize<'de>>(chemin: &Path) -> Option<T> {
    serde_json::from_slice(&fs::read(chemin).ok()?).ok()
}

/// Ajoute `.json` au nom complet du chemin relatif (`a/b.mp4` donne `a/b.mp4.json`).
fn avec_json(relatif: &Path) -> PathBuf {
    let mut s = relatif.as_os_str().to_owned();
    s.push(".json");
    PathBuf::from(s)
}

/// Transcrit une vidéo : extrait l'audio avec `ffmpeg`, puis appelle [`transcrire_audio`].
/// `relatif` est le chemin de la source sous `sources/` ; le résultat est écrit dans
/// `<dossier_transcriptions>/<relatif>.json`.
#[allow(clippy::too_many_arguments)]
pub fn transcrire(
    source: &Path,
    relatif: &Path,
    ffmpeg: &Path,
    dossier_transcriptions: &Path,
    moteur: &dyn Moteur,
    langue: Option<&str>,
    annulation: &AtomicBool,
    progression: &dyn Fn(Progression),
) -> Result<Transcription, Erreur> {
    let empreinte = empreinte_source(source)?;
    if annulation.load(Ordering::SeqCst) {
        return Err(Erreur::Annule);
    }
    let audio = extraire_audio(ffmpeg, source)?;
    transcrire_audio(
        &audio,
        relatif,
        &empreinte,
        dossier_transcriptions,
        moteur,
        langue,
        annulation,
        progression,
    )
}

/// Cœur de [`transcrire`], sur de l'audio déjà extrait (PCM f32, 16 kHz, mono).
///
/// Chaque morceau est transcrit avec un contexte vierge ; ses mots sont décalés du début du morceau.
/// Annulation : le drapeau est regardé avant chaque morceau ; le travail fait est conservé pour la
/// reprise et l'erreur [`Erreur::Annule`] est rendue.
#[allow(clippy::too_many_arguments)]
pub fn transcrire_audio(
    audio: &[f32],
    relatif: &Path,
    empreinte: &Empreinte,
    dossier_transcriptions: &Path,
    moteur: &dyn Moteur,
    langue: Option<&str>,
    annulation: &AtomicBool,
    progression: &dyn Fn(Progression),
) -> Result<Transcription, Erreur> {
    let modele = moteur.modele();
    fs::create_dir_all(dossier_transcriptions).map_err(io(dossier_transcriptions))?;
    let travail = dossier_transcriptions.join(".travail").join(relatif);

    // Reprise valable seulement si source, modèle et langue sont les mêmes.
    let attendu = Reprise {
        source: empreinte.clone(),
        modele: modele.clone(),
        langue: langue.map(str::to_string),
    };
    let fichier_reprise = travail.join("reprise.json");
    if lire_json::<Reprise>(&fichier_reprise).as_ref() != Some(&attendu) {
        if travail.exists() {
            fs::remove_dir_all(&travail).map_err(io(&travail))?;
        }
        fs::create_dir_all(&travail).map_err(io(&travail))?;
        ecrire_json(&fichier_reprise, &attendu)?;
    }

    let plages = decouper(audio);
    let total = plages.len();
    let mut mots: Vec<Mot> = Vec::new();
    let mut langue_trouvee: Option<String> = None;

    for (i, plage) in plages.iter().enumerate() {
        let fichier = travail.join(format!("morceau-{i:04}.json"));
        let fait = match lire_json::<MorceauFait>(&fichier) {
            Some(fait) => fait,
            None => {
                if annulation.load(Ordering::SeqCst) {
                    return Err(Erreur::Annule);
                }
                let sortie = moteur
                    .transcrire(&audio[plage.clone()], langue)
                    .map_err(|source| Erreur::Moteur { morceau: i, source })?;
                let decalage = plage.start as f64 / FREQUENCE as f64;
                let fait = MorceauFait {
                    langue: sortie.langue,
                    mots: sortie
                        .mots
                        .into_iter()
                        .map(|m| Mot {
                            debut_s: m.debut_s + decalage,
                            fin_s: m.fin_s + decalage,
                            ..m
                        })
                        .collect(),
                };
                ecrire_json(&fichier, &fait)?;
                fait
            }
        };
        if langue_trouvee.is_none() {
            langue_trouvee = fait.langue;
        }
        mots.extend(fait.mots);
        progression(Progression {
            faits: i + 1,
            total,
        });
    }

    let transcription = Transcription {
        langue: langue_trouvee
            .or_else(|| langue.map(str::to_string))
            .unwrap_or_else(|| "und".into()),
        modele,
        duree_s: audio.len() as f64 / FREQUENCE as f64,
        mots: garde_fous::appliquer(mots),
    };
    let final_json = dossier_transcriptions.join(avec_json(relatif));
    if let Some(parent) = final_json.parent() {
        fs::create_dir_all(parent).map_err(io(parent))?;
    }
    ecrire_json(&final_json, &transcription)?;
    // Le résultat est en place : le dossier de travail ne sert plus. Un échec ici n'est pas grave.
    let _ = fs::remove_dir_all(&travail);
    // puis les dossiers parents devenus vides, jusqu'à `.travail` compris
    let racine = dossier_transcriptions.join(".travail");
    let mut courant = travail.parent();
    while let Some(d) = courant {
        if !d.starts_with(&racine) || fs::remove_dir(d).is_err() {
            break;
        }
        courant = d.parent();
    }
    Ok(transcription)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::moteur::{FauxMoteur, ModeFaux};
    use std::sync::Mutex;

    fn audio(secondes: usize) -> Vec<f32> {
        (0..secondes * FREQUENCE)
            .map(|i| 0.3 * (i as f32 * 0.05).sin())
            .collect()
    }

    fn empreinte(n: u64) -> Empreinte {
        Empreinte {
            taille: n,
            modif_ms: 1,
        }
    }

    fn lancer(
        dossier: &Path,
        a: &[f32],
        moteur: &dyn Moteur,
        emp: &Empreinte,
        drapeau: &AtomicBool,
    ) -> Result<Transcription, Erreur> {
        transcrire_audio(
            a,
            Path::new("video.mp4"),
            emp,
            dossier,
            moteur,
            None,
            drapeau,
            &|_| {},
        )
    }

    #[test]
    fn transcription_complete_et_nettoyage() {
        let d = tempfile::tempdir().unwrap();
        let a = audio(100); // 2 morceaux
        let moteur = FauxMoteur::default();
        let progres = Mutex::new(Vec::new());
        let t = transcrire_audio(
            &a,
            Path::new("video.mp4"),
            &empreinte(1),
            d.path(),
            &moteur,
            Some("en"),
            &AtomicBool::new(false),
            &|p| progres.lock().unwrap().push(p),
        )
        .unwrap();
        assert_eq!(moteur.appels(), 2);
        assert_eq!(t.langue, "en");
        assert_eq!(t.modele, "faux");
        assert!((t.duree_s - 100.0).abs() < 1e-9);
        assert_eq!(
            *progres.lock().unwrap(),
            vec![
                Progression { faits: 1, total: 2 },
                Progression { faits: 2, total: 2 }
            ]
        );
        // mots du 2e morceau décalés de son début
        assert!(t.mots.windows(2).all(|p| p[0].debut_s <= p[1].debut_s));
        assert!(t.mots.last().unwrap().debut_s > 90.0);
        // résultat sur disque, dossier de travail disparu
        let relu: Transcription =
            serde_json::from_slice(&fs::read(d.path().join("video.mp4.json")).unwrap()).unwrap();
        assert_eq!(relu, t);
        assert!(!d.path().join(".travail").exists());
        assert!(!d.path().join("video.mp4.json.tmp").exists());
    }

    #[test]
    fn reprise_apres_erreur_ne_refait_pas_les_morceaux_finis() {
        let d = tempfile::tempdir().unwrap();
        let a = audio(100);
        let emp = empreinte(1);
        let drapeau = AtomicBool::new(false);
        let en_panne = FauxMoteur::new(ModeFaux::ErreurAuMorceau(1));
        let r = lancer(d.path(), &a, &en_panne, &emp, &drapeau);
        assert!(matches!(r, Err(Erreur::Moteur { morceau: 1, .. })));
        assert!(d
            .path()
            .join(".travail/video.mp4/morceau-0000.json")
            .exists());
        assert!(!d.path().join("video.mp4.json").exists());

        let bon = FauxMoteur::default();
        // « faux » dans les deux cas : le nom du modèle est le même, la reprise s'applique
        let t = lancer(d.path(), &a, &bon, &emp, &drapeau).unwrap();
        assert_eq!(bon.appels(), 1, "seul le morceau 1 est refait");
        assert!(t.mots.len() > 90);
    }

    #[test]
    fn annulation_garde_le_travail() {
        let d = tempfile::tempdir().unwrap();
        let a = audio(100);
        let drapeau = AtomicBool::new(false);
        let moteur = FauxMoteur::default();
        // annule dès le premier rappel de progression
        let r = transcrire_audio(
            &a,
            Path::new("video.mp4"),
            &empreinte(1),
            d.path(),
            &moteur,
            None,
            &drapeau,
            &|_| drapeau.store(true, Ordering::SeqCst),
        );
        assert!(matches!(r, Err(Erreur::Annule)));
        assert_eq!(moteur.appels(), 1);
        assert!(d
            .path()
            .join(".travail/video.mp4/morceau-0000.json")
            .exists());
        assert!(!d.path().join("video.mp4.json").exists());

        drapeau.store(false, Ordering::SeqCst);
        let suite = FauxMoteur::default();
        lancer(d.path(), &a, &suite, &empreinte(1), &drapeau).unwrap();
        assert_eq!(suite.appels(), 1);
    }

    #[test]
    fn chemin_relatif_garde_son_dossier() {
        let d = tempfile::tempdir().unwrap();
        let moteur = FauxMoteur::default();
        transcrire_audio(
            &audio(5),
            Path::new("a/b.mp4"),
            &empreinte(1),
            d.path(),
            &moteur,
            None,
            &AtomicBool::new(false),
            &|_| {},
        )
        .unwrap();
        assert!(d.path().join("a/b.mp4.json").exists());
        assert!(!d.path().join(".travail").exists());
    }

    #[test]
    fn annule_avant_le_depart() {
        let d = tempfile::tempdir().unwrap();
        let moteur = FauxMoteur::default();
        let r = lancer(
            d.path(),
            &audio(10),
            &moteur,
            &empreinte(1),
            &AtomicBool::new(true),
        );
        assert!(matches!(r, Err(Erreur::Annule)));
        assert_eq!(moteur.appels(), 0);
    }

    #[test]
    fn source_modifiee_invalide_la_reprise() {
        let d = tempfile::tempdir().unwrap();
        let a = audio(100);
        let drapeau = AtomicBool::new(false);
        let _ = lancer(
            d.path(),
            &a,
            &FauxMoteur::new(ModeFaux::ErreurAuMorceau(1)),
            &empreinte(1),
            &drapeau,
        );
        let moteur = FauxMoteur::default();
        lancer(d.path(), &a, &moteur, &empreinte(2), &drapeau).unwrap();
        assert_eq!(moteur.appels(), 2, "tout est refait");
    }

    #[test]
    fn langue_differente_invalide_la_reprise() {
        let d = tempfile::tempdir().unwrap();
        let a = audio(100);
        let drapeau = AtomicBool::new(false);
        let _ = lancer(
            d.path(),
            &a,
            &FauxMoteur::new(ModeFaux::ErreurAuMorceau(1)),
            &empreinte(1),
            &drapeau,
        );
        let moteur = FauxMoteur::default();
        transcrire_audio(
            &a,
            Path::new("video.mp4"),
            &empreinte(1),
            d.path(),
            &moteur,
            Some("de"),
            &drapeau,
            &|_| {},
        )
        .unwrap();
        assert_eq!(moteur.appels(), 2);
    }

    #[test]
    fn morceau_corrompu_est_refait() {
        let d = tempfile::tempdir().unwrap();
        let a = audio(100);
        let drapeau = AtomicBool::new(false);
        let _ = lancer(
            d.path(),
            &a,
            &FauxMoteur::new(ModeFaux::ErreurAuMorceau(1)),
            &empreinte(1),
            &drapeau,
        );
        fs::write(
            d.path().join(".travail/video.mp4/morceau-0000.json"),
            b"{ coupe",
        )
        .unwrap();
        let moteur = FauxMoteur::default();
        lancer(d.path(), &a, &moteur, &empreinte(1), &drapeau).unwrap();
        assert_eq!(moteur.appels(), 2);
    }

    #[test]
    fn boucle_d_hallucination_retiree() {
        let d = tempfile::tempdir().unwrap();
        let t = lancer(
            d.path(),
            &audio(50),
            &FauxMoteur::new(ModeFaux::Boucle),
            &empreinte(1),
            &AtomicBool::new(false),
        )
        .unwrap();
        let texte: Vec<_> = t.mots.iter().map(|m| m.texte.as_str()).collect();
        assert_eq!(
            texte,
            ["Je", "suis", "en", "train", "de", "vous", "déranger."]
        );
    }

    #[test]
    fn durees_nulles_corrigees_dans_le_resultat() {
        let d = tempfile::tempdir().unwrap();
        let t = lancer(
            d.path(),
            &audio(20),
            &FauxMoteur::new(ModeFaux::DureesNulles),
            &empreinte(1),
            &AtomicBool::new(false),
        )
        .unwrap();
        assert_eq!(t.mots.len(), 20);
        assert!(t.mots.iter().all(|m| m.fin_s > m.debut_s));
    }

    #[test]
    fn audio_vide() {
        let d = tempfile::tempdir().unwrap();
        let moteur = FauxMoteur::default();
        let t = lancer(
            d.path(),
            &[],
            &moteur,
            &empreinte(1),
            &AtomicBool::new(false),
        )
        .unwrap();
        assert!(t.mots.is_empty());
        assert_eq!(moteur.appels(), 0);
        assert!(d.path().join("video.mp4.json").exists());
    }

    #[test]
    fn empreinte_suit_taille_et_date() {
        let d = tempfile::tempdir().unwrap();
        let f = d.path().join("v.mp4");
        fs::write(&f, b"abc").unwrap();
        let e1 = empreinte_source(&f).unwrap();
        assert_eq!(e1.taille, 3);
        fs::write(&f, b"abcd").unwrap();
        assert_ne!(empreinte_source(&f).unwrap(), e1);
        assert!(empreinte_source(&d.path().join("absent")).is_err());
    }
}
