//! Sous-titres d'une composition, tirés de la transcription corrigée (lot L4.13).
//!
//! Source unique : `transcriptions/<chemin sous sources>.json` (celle que la personne corrige dans
//! l'éditeur). On lit l'`index.html` d'un format (ou d'un clip), on suit ses sous-compositions
//! (`data-composition-src`, avec le `data-start` de l'hôte comme décalage), on remet les mots de
//! chaque clip `<video>`/`<audio>` de `sources/` dans le temps du film, puis on les regroupe en lignes
//! (règles de `champ_core::sous_titres`, adaptées à la largeur du format).
//!
//! - `base` : le dossier où lire les HTML. Pour un rendu, la **copie de `scenes/` de la version**
//!   (`rendus/vN`) ; pour l'aperçu, le projet. Les chemins de médias sont résolus logiquement
//!   (`sources/x.mp4`), la copie n'a donc pas besoin de `sources/` à côté.
//! - Les durées des sources viennent de ffprobe (`data-duration` peut manquer) et, à défaut, de la
//!   `duree_s` de la transcription.
//! - Un défaut ne bloque rien : il devient un avertissement (« sous-titres partiels : … »).

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use champ_core::projet::Format;
use champ_core::sous_titres::{
    clips_medias, recaler_mots, regrouper, sous_compositions, ClipMedia, MotHorodate,
    ReglesSousTitres, SousTitre,
};
use serde::Deserialize;

use crate::rendu::{composition_du_format, ErreurRendu};
use crate::sonde;

/// Profondeur maximale de sous-compositions suivies (protège des boucles).
const PROFONDEUR_MAX: usize = 8;

/// Ce que donne le calcul des sous-titres d'une composition.
#[derive(Debug, Clone, PartialEq)]
pub struct SousTitresCalcules {
    pub sous_titres: Vec<SousTitre>,
    /// Sources entendues dans la composition (`sources/x.mp4`), sans doublon, dans l'ordre d'apparition.
    pub sources: Vec<String>,
    /// Ce qui est partiel ou absent, en phrases pour la personne.
    pub avertissements: Vec<String>,
}

/// Une transcription lue sur le disque (seulement ce qui sert ici).
#[derive(Debug, Deserialize)]
struct TranscriptionLue {
    #[serde(default)]
    duree_s: f64,
    #[serde(default)]
    mots: Vec<MotLu>,
}

#[derive(Debug, Deserialize)]
struct MotLu {
    texte: String,
    debut_s: f64,
    fin_s: f64,
}

/// Règles de regroupement selon le format : une ligne plus courte quand l'image est étroite.
pub fn regles_pour(format: Format) -> ReglesSousTitres {
    let caracteres_par_ligne = match format {
        Format::Paysage => 42,
        Format::Vertical => 24,
        Format::Carre | Format::Portrait => 30,
    };
    ReglesSousTitres {
        caracteres_par_ligne,
        ..ReglesSousTitres::default()
    }
}

/// Fichier de transcription d'une source : `transcriptions/<chemin sous sources>.json`.
pub fn fichier_transcription(projet: &Path, source: &str) -> PathBuf {
    let rel = source.strip_prefix("sources/").unwrap_or(source);
    projet.join("transcriptions").join(format!("{rel}.json"))
}

pub(crate) enum Lecture {
    Absente,
    Illisible(String),
    Ok(Vec<MotHorodate>, f64),
}

pub(crate) fn lire_transcription(projet: &Path, source: &str) -> Lecture {
    let chemin = fichier_transcription(projet, source);
    let brut = match fs::read_to_string(&chemin) {
        Ok(b) => b,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Lecture::Absente,
        Err(e) => return Lecture::Illisible(e.to_string()),
    };
    match serde_json::from_str::<TranscriptionLue>(&brut) {
        Ok(t) => Lecture::Ok(
            t.mots
                .into_iter()
                .map(|m| MotHorodate::new(m.texte, m.debut_s, m.fin_s))
                .collect(),
            t.duree_s,
        ),
        Err(e) => Lecture::Illisible(e.to_string()),
    }
}

/// Les clips de source d'une composition et de ses sous-compositions.
fn collecter(
    base: &Path,
    composition: &str,
    decalage_s: f64,
    durees: &BTreeMap<String, f64>,
    pile: &mut Vec<String>,
    avertissements: &mut Vec<String>,
) -> Vec<ClipMedia> {
    if pile.len() >= PROFONDEUR_MAX || pile.iter().any(|c| c == composition) {
        return Vec::new();
    }
    let html = match fs::read_to_string(base.join(composition)) {
        Ok(h) => h,
        Err(e) => {
            avertissements.push(format!(
                "sous-titres partiels : la composition {composition} est illisible ({e})."
            ));
            return Vec::new();
        }
    };
    let dossier = composition.rsplit_once('/').map_or("", |(d, _)| d);
    let mut clips = clips_medias(&html, dossier, decalage_s, durees);
    pile.push(composition.to_string());
    for (chemin, debut) in sous_compositions(&html, dossier) {
        if chemin.ends_with(".html") || chemin.ends_with(".htm") {
            clips.extend(collecter(
                base,
                &chemin,
                decalage_s + debut,
                durees,
                pile,
                avertissements,
            ));
        }
    }
    pile.pop();
    clips
}

/// Calcule les sous-titres de `composition` (chemin relatif au projet, ex. `scenes/16x9/index.html`),
/// lue sous `base`. `ffprobe` : pour les durées des sources ; `None` : on se rabat sur la transcription.
pub fn calculer(
    base: &Path,
    projet: &Path,
    composition: &str,
    regles: &ReglesSousTitres,
    ffprobe: Option<&Path>,
) -> SousTitresCalcules {
    let mut avertissements = Vec::new();
    let mut pile = Vec::new();
    let vide = BTreeMap::new();
    let premiers = collecter(
        base,
        composition,
        0.0,
        &vide,
        &mut pile,
        &mut avertissements,
    );

    // Transcriptions des sources entendues.
    let mut sources: Vec<String> = Vec::new();
    for c in &premiers {
        if !sources.contains(&c.source) {
            sources.push(c.source.clone());
        }
    }
    let mut transcriptions: BTreeMap<String, Vec<MotHorodate>> = BTreeMap::new();
    let mut durees_transcription: BTreeMap<String, f64> = BTreeMap::new();
    let mut illisibles: Vec<String> = Vec::new();
    for s in &sources {
        match lire_transcription(projet, s) {
            Lecture::Ok(mots, duree) => {
                transcriptions.insert(s.clone(), mots);
                durees_transcription.insert(s.clone(), duree);
            }
            Lecture::Absente => {}
            Lecture::Illisible(e) => illisibles.push(format!(
                "sous-titres partiels : la transcription de {s} est illisible ({e})."
            )),
        }
    }

    // Les clips sans `data-duration` courent jusqu'à la fin de leur source : on en cherche la durée.
    let mut durees: BTreeMap<String, f64> = BTreeMap::new();
    let a_sonder: BTreeSet<&String> = premiers
        .iter()
        .filter(|c| c.duree_s.is_none())
        .map(|c| &c.source)
        .collect();
    for s in a_sonder {
        let sondee = ffprobe
            .and_then(|f| sonde::sonder(f, &projet.join(s)).ok())
            .map(|i| i.duree)
            .filter(|d| *d > 0.0);
        if let Some(d) =
            sondee.or_else(|| durees_transcription.get(s).copied().filter(|d| *d > 0.0))
        {
            durees.insert(s.clone(), d);
        }
    }
    let clips = if durees.is_empty() {
        premiers
    } else {
        let mut ignores = Vec::new();
        let mut pile = Vec::new();
        collecter(base, composition, 0.0, &durees, &mut pile, &mut ignores)
    };

    if clips.is_empty() {
        avertissements.push(format!(
            "Aucun clip de source dans {composition} : pas de sous-titres."
        ));
        return SousTitresCalcules {
            sous_titres: Vec::new(),
            sources,
            avertissements,
        };
    }
    let (mots, manquantes) = recaler_mots(&clips, &transcriptions);
    for s in manquantes {
        if !illisibles.iter().any(|i| i.contains(&format!(" {s} "))) {
            avertissements.push(format!("sous-titres partiels : {s} n'est pas transcrite."));
        }
    }
    avertissements.extend(illisibles);
    SousTitresCalcules {
        sous_titres: regrouper(&mots, regles),
        sources,
        avertissements,
    }
}

/// Sous-titres du format, calculés depuis le `scenes/` actuel du projet (pour l'aperçu).
/// Sans ffprobe : les durées de sources viennent de la transcription.
///
/// # Erreurs
///
/// Le projet est illisible ou la composition du format n'existe pas.
pub fn sous_titres_apercu(projet: &Path, format: Format) -> Result<Vec<SousTitre>, ErreurRendu> {
    Ok(sous_titres_apercu_avec(projet, format, None)?.sous_titres)
}

/// Comme [`sous_titres_apercu`], avec ffprobe et le détail (sources, avertissements).
///
/// # Erreurs
///
/// Les mêmes que [`sous_titres_apercu`].
pub fn sous_titres_apercu_avec(
    projet: &Path,
    format: Format,
    ffprobe: Option<&Path>,
) -> Result<SousTitresCalcules, ErreurRendu> {
    let composition = composition_du_format(projet, format)?;
    Ok(calculer(
        projet,
        projet,
        &composition,
        &regles_pour(format),
        ffprobe,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ecrire(racine: &Path, rel: &str, contenu: &str) {
        let p = racine.join(rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, contenu).unwrap();
    }

    fn transcription(racine: &Path, source: &str, texte: &str) {
        let mots: Vec<String> = texte
            .split_whitespace()
            .enumerate()
            .map(|(i, t)| {
                format!(
                    r#"{{"texte":"{t}","debut_s":{},"fin_s":{},"proba":0.9}}"#,
                    i as f64 * 0.4,
                    i as f64 * 0.4 + 0.4
                )
            })
            .collect();
        ecrire(
            racine,
            &format!("transcriptions/{source}.json"),
            &format!(
                r#"{{"langue":"fr","modele":"x","duree_s":30.0,"mots":[{}]}}"#,
                mots.join(",")
            ),
        );
    }

    const HOTE: &str = r#"<div data-composition-id="main" data-width="1920" data-height="1080">
        <div data-composition-src="scene-a.html" data-start="0" data-duration="5"></div>
        <div data-composition-src="scene-b.html" data-start="5" data-duration="5"></div>
    </div>"#;

    #[test]
    fn suit_les_sous_compositions_avec_le_decalage_de_l_hote() {
        let t = tempfile::tempdir().unwrap();
        ecrire(t.path(), "scenes/16x9/index.html", HOTE);
        ecrire(
            t.path(),
            "scenes/16x9/scene-a.html",
            r#"<video src="../../sources/a.mp4" data-start="0" data-duration="5"></video>"#,
        );
        ecrire(
            t.path(),
            "scenes/16x9/scene-b.html",
            r#"<video src="../../sources/b.mp4" data-start="0" data-media-start="2" data-duration="3"></video>"#,
        );
        transcription(t.path(), "a.mp4", "Bonjour tout le monde");
        // b : mots de 0 à 4 s ; la fenêtre [2 ; 5] garde ceux qui commencent à 2 s ou après.
        transcription(t.path(), "b.mp4", "un deux trois quatre cinq six");
        let r = calculer(
            t.path(),
            t.path(),
            "scenes/16x9/index.html",
            &regles_pour(Format::Paysage),
            None,
        );
        assert_eq!(r.sources, ["sources/a.mp4", "sources/b.mp4"]);
        assert!(r.avertissements.is_empty(), "{:?}", r.avertissements);
        assert_eq!(r.sous_titres[0].lignes, ["Bonjour tout le monde"]);
        assert!(r.sous_titres[0].debut_s.abs() < 1e-6);
        // Le second sous-titre démarre dans le temps de l'hôte : 5 s + (2 s - 2 s) = 5 s.
        let b = &r.sous_titres[1];
        assert!((b.debut_s - 5.0).abs() < 1e-6, "{b:?}");
        assert!(b.lignes.join(" ").starts_with("six"), "{b:?}");
    }

    #[test]
    fn source_sans_transcription_est_signalee_sans_arreter() {
        let t = tempfile::tempdir().unwrap();
        ecrire(t.path(), "scenes/16x9/index.html", HOTE);
        ecrire(
            t.path(),
            "scenes/16x9/scene-a.html",
            r#"<video src="../../sources/a.mp4" data-start="0" data-duration="5"></video>"#,
        );
        ecrire(
            t.path(),
            "scenes/16x9/scene-b.html",
            r#"<video src="../../sources/x.mp4" data-start="0" data-duration="3"></video>"#,
        );
        transcription(t.path(), "a.mp4", "Salut les amis");
        let r = calculer(
            t.path(),
            t.path(),
            "scenes/16x9/index.html",
            &regles_pour(Format::Paysage),
            None,
        );
        assert_eq!(r.sous_titres.len(), 1);
        assert_eq!(
            r.avertissements,
            ["sous-titres partiels : sources/x.mp4 n'est pas transcrite."]
        );
    }

    #[test]
    fn duree_manquante_prise_dans_la_transcription() {
        let t = tempfile::tempdir().unwrap();
        ecrire(
            t.path(),
            "scenes/index.html",
            r#"<video src="../sources/a.mp4" data-start="1"></video>"#,
        );
        transcription(t.path(), "a.mp4", "Un deux trois");
        let r = calculer(
            t.path(),
            t.path(),
            "scenes/index.html",
            &ReglesSousTitres::default(),
            None,
        );
        assert_eq!(r.sous_titres.len(), 1);
        assert!((r.sous_titres[0].debut_s - 1.0).abs() < 1e-6);
    }

    #[test]
    fn composition_sans_clip_de_source_donne_rien_et_un_message() {
        let t = tempfile::tempdir().unwrap();
        ecrire(t.path(), "scenes/index.html", "<div>rien</div>");
        let r = calculer(
            t.path(),
            t.path(),
            "scenes/index.html",
            &ReglesSousTitres::default(),
            None,
        );
        assert!(r.sous_titres.is_empty() && r.sources.is_empty());
        assert!(r.avertissements[0].contains("Aucun clip de source"));
    }

    #[test]
    fn boucle_de_sous_compositions_sans_blocage() {
        let t = tempfile::tempdir().unwrap();
        ecrire(
            t.path(),
            "scenes/index.html",
            r#"<div data-composition-src="a.html" data-start="0"></div>"#,
        );
        ecrire(
            t.path(),
            "scenes/a.html",
            r#"<div data-composition-src="index.html" data-start="0"></div>"#,
        );
        let r = calculer(
            t.path(),
            t.path(),
            "scenes/index.html",
            &ReglesSousTitres::default(),
            None,
        );
        assert!(r.sous_titres.is_empty());
    }

    #[test]
    fn apercu_lit_le_scenes_actuel() {
        let t = tempfile::tempdir().unwrap();
        ecrire(
            t.path(),
            "projet.json",
            r#"{"version":1,"nom":"x","formats":["16:9"]}"#,
        );
        ecrire(
            t.path(),
            "scenes/index.html",
            r#"<video src="../sources/a.mp4" data-start="0" data-duration="4"></video>"#,
        );
        transcription(t.path(), "a.mp4", "Bonjour à toutes et à tous");
        let s = sous_titres_apercu(t.path(), Format::Paysage);
        match s {
            Ok(s) => assert_eq!(s.len(), 1),
            Err(e) => panic!("{e}"),
        }
    }
}
