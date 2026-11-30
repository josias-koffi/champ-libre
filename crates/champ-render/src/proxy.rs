//! Proxys légers des vidéos sources (lot L4) : une copie 720p en H.264, une image clé par seconde, pour
//! que l'aperçu reste fluide. Le rendu final repart toujours des originaux.
//!
//! Convention (d'autres briques en dépendent, dont le serveur d'aperçu) : la source `sources/<chemin>` a
//! pour proxy `proxys/<chemin>.mp4` (nom complet gardé, sous-dossiers conservés), et
//! `proxys/<chemin>.json` note l'empreinte de la source (taille + date de modification en ms). Un proxy est
//! « à jour » si le `.mp4` et le `.json` existent et que l'empreinte correspond à la source actuelle.

use std::ffi::OsString;
use std::path::{Component, Path, PathBuf};
use std::process::Stdio;
use std::time::{Duration, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncReadExt, BufReader};
use tokio::process::Command;

use crate::pack::Annulation;
use crate::sonde::InfosMedia;

/// Hauteur maximale d'un proxy.
pub const HAUTEUR_MAX: u32 = 720;

/// Empreinte d'une source, écrite dans `proxys/<chemin>.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Empreinte {
    /// Taille de la source en octets.
    pub taille: u64,
    /// Date de modification de la source, en millisecondes depuis 1970.
    pub modifie_ms: u128,
}

/// Ce qui peut empêcher de fabriquer un proxy.
#[derive(Debug, thiserror::Error)]
pub enum ErreurProxy {
    #[error("Chemin de source invalide : « {0} ».")]
    CheminInvalide(String),

    #[error("Cette source n'a pas de vidéo : pas de proxy à fabriquer.")]
    SansVideo,

    #[error("Impossible de lancer FFmpeg (« {programme} ») : {detail}")]
    Lancement { programme: String, detail: String },

    #[error("FFmpeg n'a pas pu fabriquer le proxy : {detail}")]
    Echec { detail: String },

    #[error("Fabrication du proxy annulée.")]
    Annulee,

    #[error("Erreur d'écriture du proxy : {0}")]
    Io(#[from] std::io::Error),
}

/// Un chemin relatif sûr : ni absolu, ni `..`, ni vide.
fn relatif_sur(rel: &Path) -> bool {
    rel.components().next().is_some() && rel.components().all(|c| matches!(c, Component::Normal(_)))
}

fn avec_suffixe(chemin: &Path, suffixe: &str) -> PathBuf {
    let mut s: OsString = chemin.as_os_str().to_owned();
    s.push(suffixe);
    PathBuf::from(s)
}

/// `proxys/<rel_source>.mp4` dans `projet`. `None` si `rel_source` (relatif à `sources/`) n'est pas un
/// chemin relatif sûr.
pub fn chemin_proxy(projet: &Path, rel_source: impl AsRef<Path>) -> Option<PathBuf> {
    let rel = rel_source.as_ref();
    relatif_sur(rel).then(|| avec_suffixe(&projet.join("proxys").join(rel), ".mp4"))
}

/// `proxys/<rel_source>.json` : l'empreinte de la source au moment de la fabrication.
pub fn chemin_empreinte(projet: &Path, rel_source: impl AsRef<Path>) -> Option<PathBuf> {
    let rel = rel_source.as_ref();
    relatif_sur(rel).then(|| avec_suffixe(&projet.join("proxys").join(rel), ".json"))
}

/// Empreinte actuelle d'un fichier.
pub fn empreinte_de(fichier: &Path) -> std::io::Result<Empreinte> {
    let m = std::fs::metadata(fichier)?;
    let modifie_ms = m
        .modified()?
        .duration_since(UNIX_EPOCH)
        .unwrap_or(Duration::ZERO)
        .as_millis();
    Ok(Empreinte {
        taille: m.len(),
        modifie_ms,
    })
}

/// Le proxy existe et correspond à la source actuelle. Rapide : pas de ffprobe, seulement des métadonnées
/// de fichiers et la lecture d'un petit JSON.
pub fn est_a_jour(projet: &Path, rel_source: impl AsRef<Path>) -> bool {
    let rel = rel_source.as_ref();
    let (Some(mp4), Some(json)) = (chemin_proxy(projet, rel), chemin_empreinte(projet, rel)) else {
        return false;
    };
    if !mp4.is_file() {
        return false;
    }
    let Ok(source) = empreinte_de(&projet.join("sources").join(rel)) else {
        return false;
    };
    let Ok(texte) = std::fs::read_to_string(json) else {
        return false;
    };
    serde_json::from_str::<Empreinte>(&texte).is_ok_and(|e| e == source)
}

/// Un proxy vaut-il la peine ? Non pour l'audio seul, ni pour une vidéo déjà ≤ 720p en H.264.
pub fn a_besoin_de_proxy(infos: &InfosMedia) -> bool {
    let Some(hauteur) = infos.hauteur else {
        return false;
    };
    let leger = hauteur <= HAUTEUR_MAX
        && infos
            .codec_video
            .as_deref()
            .is_some_and(|c| c.eq_ignore_ascii_case("h264"));
    !leger
}

/// Arguments de FFmpeg (sans le programme). `entree` est la source, `sortie` le fichier provisoire.
pub fn arguments(entree: &Path, sortie: &Path, infos: &InfosMedia) -> Vec<OsString> {
    let fps = infos
        .images_par_seconde
        .filter(|f| f.is_finite() && *f > 0.0)
        .unwrap_or(30.0);
    let images_cles = (fps.round() as u32).clamp(1, 120);
    // FFmpeg applique la rotation par défaut : `ih` est donc la hauteur affichée. Largeur et hauteur
    // paires, jamais d'agrandissement.
    let filtre = format!("scale=-2:'min({HAUTEUR_MAX},trunc(ih/2)*2)'");
    let mut a: Vec<OsString> = [
        "-hide_banner",
        "-nostdin",
        "-nostats",
        "-y",
        "-v",
        "error",
        "-i",
    ]
    .iter()
    .map(OsString::from)
    .collect();
    a.push(entree.into());
    let suite = [
        "-map",
        "0:v:0",
        "-vf",
        &filtre,
        "-pix_fmt",
        "yuv420p",
        "-c:v",
        "libx264",
        "-preset",
        "veryfast",
        "-crf",
        "28",
        "-g",
        &images_cles.to_string(),
    ];
    a.extend(suite.iter().map(OsString::from));
    if infos.a_audio {
        a.extend(
            ["-map", "0:a:0", "-c:a", "aac", "-b:a", "128k", "-ac", "2"]
                .iter()
                .map(OsString::from),
        );
    } else {
        a.push("-an".into());
    }
    a.extend(
        [
            "-threads",
            "2",
            "-movflags",
            "+faststart",
            "-f",
            "mp4",
            "-progress",
            "pipe:1",
        ]
        .iter()
        .map(OsString::from),
    );
    a.push(sortie.into());
    a
}

/// Fabrique (ou refabrique) le proxy de `sources/<rel_source>` et rend son chemin.
///
/// `progression` reçoit une fraction entre 0 et 1. Le proxy est écrit dans un fichier provisoire puis
/// renommé ; l'empreinte n'est écrite qu'à la fin. Une annulation tue FFmpeg et supprime le partiel.
pub async fn fabriquer(
    ffmpeg: &Path,
    projet: &Path,
    rel_source: impl AsRef<Path>,
    infos: &InfosMedia,
    progression: impl Fn(f64) + Send + Sync + 'static,
    annulation: &Annulation,
) -> Result<PathBuf, ErreurProxy> {
    let rel = rel_source.as_ref();
    let (Some(mp4), Some(json)) = (chemin_proxy(projet, rel), chemin_empreinte(projet, rel)) else {
        return Err(ErreurProxy::CheminInvalide(rel.display().to_string()));
    };
    if infos.hauteur.is_none() {
        return Err(ErreurProxy::SansVideo);
    }
    let source = projet.join("sources").join(rel);
    let empreinte = empreinte_de(&source)?;
    if let Some(dossier) = mp4.parent() {
        std::fs::create_dir_all(dossier)?;
    }
    // Pendant la fabrication, l'ancien proxy ne doit plus passer pour à jour.
    let _ = std::fs::remove_file(&json);
    let partiel = avec_suffixe(&mp4, ".partiel");
    let _ = std::fs::remove_file(&partiel);

    let mut commande = Command::new(ffmpeg);
    commande
        .args(arguments(&source, &partiel, infos))
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    #[cfg(windows)]
    commande.creation_flags(0x0800_0000); // CREATE_NO_WINDOW

    let mut enfant = commande.spawn().map_err(|e| ErreurProxy::Lancement {
        programme: ffmpeg.display().to_string(),
        detail: e.to_string(),
    })?;
    let stdout = enfant.stdout.take().expect("stdout demandé");
    let stderr = enfant.stderr.take().expect("stderr demandé");
    let duree_us = (infos.duree.max(0.0) * 1_000_000.0).max(1.0);
    let lecture_out = tokio::spawn(lire_progression(stdout, duree_us, progression));
    let lecture_err = tokio::spawn(lire_erreurs(stderr));

    let fin = loop {
        tokio::select! {
            r = enfant.wait() => break Some(r),
            () = tokio::time::sleep(Duration::from_millis(100)) => {
                if annulation.est_annulee() { break None; }
            }
        }
    };
    let statut = match fin {
        Some(r) => r,
        None => {
            let _ = enfant.kill().await;
            lecture_out.abort();
            lecture_err.abort();
            let _ = std::fs::remove_file(&partiel);
            return Err(ErreurProxy::Annulee);
        }
    };
    let _ = lecture_out.await;
    let erreurs = lecture_err.await.unwrap_or_default();
    let statut = statut?;
    if !statut.success() {
        let _ = std::fs::remove_file(&partiel);
        let detail = if erreurs.trim().is_empty() {
            format!("code de sortie {statut}")
        } else {
            erreurs.trim().to_owned()
        };
        return Err(ErreurProxy::Echec { detail });
    }
    if annulation.est_annulee() {
        let _ = std::fs::remove_file(&partiel);
        return Err(ErreurProxy::Annulee);
    }
    if mp4.exists() {
        let _ = std::fs::remove_file(&mp4);
    }
    std::fs::rename(&partiel, &mp4)?;
    let json_partiel = avec_suffixe(&json, ".partiel");
    std::fs::write(
        &json_partiel,
        serde_json::to_vec(&empreinte).expect("empreinte"),
    )?;
    std::fs::rename(&json_partiel, &json)?;
    Ok(mp4)
}

/// Lit `-progress pipe:1` : `out_time_us=` (microsecondes ; `out_time_ms` l'est aussi, malgré son nom).
async fn lire_progression(flux: impl AsyncRead + Unpin, duree_us: f64, progression: impl Fn(f64)) {
    let mut lignes = BufReader::new(flux).lines();
    while let Ok(Some(ligne)) = lignes.next_line().await {
        if let Some(fraction) = fraction_de_ligne(&ligne, duree_us) {
            progression(fraction);
        }
    }
}

/// Fraction (0 à 1) lue sur une ligne de progression de FFmpeg, ou `None`.
pub fn fraction_de_ligne(ligne: &str, duree_us: f64) -> Option<f64> {
    let (cle, valeur) = ligne.trim().split_once('=')?;
    if cle != "out_time_us" && cle != "out_time_ms" {
        return None;
    }
    let us: f64 = valeur.trim().parse().ok()?;
    (us >= 0.0).then(|| (us / duree_us).clamp(0.0, 1.0))
}

async fn lire_erreurs(flux: impl AsyncRead + Unpin) -> String {
    let mut texte = String::new();
    let _ = flux.take(64 * 1024).read_to_string(&mut texte).await;
    texte
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command as Std;

    fn infos(h: Option<u32>, codec: Option<&str>, audio: bool) -> InfosMedia {
        InfosMedia {
            duree: 2.0,
            largeur: h.map(|h| h * 16 / 9),
            hauteur: h,
            images_par_seconde: h.map(|_| 25.0),
            a_audio: audio,
            codec_video: codec.map(str::to_owned),
            rotation: 0,
        }
    }

    #[test]
    fn chemins_de_proxy() {
        let p = Path::new("/p");
        assert_eq!(
            chemin_proxy(p, "clip.mov").unwrap(),
            Path::new("/p/proxys/clip.mov.mp4")
        );
        assert_eq!(
            chemin_proxy(p, "a/b/x.mp4").unwrap(),
            Path::new("/p/proxys/a/b/x.mp4.mp4")
        );
        assert_eq!(
            chemin_empreinte(p, "a/x.mp4").unwrap(),
            Path::new("/p/proxys/a/x.mp4.json")
        );
        assert!(chemin_proxy(p, "../x.mp4").is_none());
        assert!(chemin_proxy(p, "/etc/x").is_none());
        assert!(chemin_proxy(p, "").is_none());
    }

    #[test]
    fn besoin_de_proxy() {
        assert!(!a_besoin_de_proxy(&infos(None, None, true)));
        assert!(!a_besoin_de_proxy(&infos(Some(720), Some("h264"), true)));
        assert!(!a_besoin_de_proxy(&infos(Some(480), Some("h264"), false)));
        assert!(a_besoin_de_proxy(&infos(Some(1080), Some("h264"), true)));
        assert!(a_besoin_de_proxy(&infos(Some(720), Some("hevc"), true)));
        assert!(a_besoin_de_proxy(&infos(Some(720), None, true)));
    }

    #[test]
    fn arguments_ffmpeg() {
        let a: Vec<String> = arguments(
            Path::new("in.mov"),
            Path::new("out.partiel"),
            &infos(Some(1080), Some("hevc"), true),
        )
        .iter()
        .map(|s| s.to_string_lossy().into_owned())
        .collect();
        let a = a.join(" ");
        assert!(a.contains("-i in.mov"));
        assert!(a.contains("scale=-2:'min(720,trunc(ih/2)*2)'"));
        assert!(a.contains("-preset veryfast -crf 28 -g 25"));
        assert!(a.contains("-c:a aac -b:a 128k -ac 2"));
        assert!(a.contains("-movflags +faststart"));
        assert!(a.contains("-threads 2"));
        assert!(a.ends_with("-progress pipe:1 out.partiel"));
        let sans = arguments(
            Path::new("i"),
            Path::new("o"),
            &infos(Some(1080), Some("hevc"), false),
        );
        assert!(sans.iter().any(|s| s == "-an"));
    }

    #[test]
    fn lecture_de_la_progression() {
        assert_eq!(
            fraction_de_ligne("out_time_us=1000000", 2_000_000.0),
            Some(0.5)
        );
        assert_eq!(
            fraction_de_ligne("out_time_ms=4000000", 2_000_000.0),
            Some(1.0)
        );
        assert_eq!(fraction_de_ligne("out_time_us=N/A", 2e6), None);
        assert_eq!(fraction_de_ligne("progress=continue", 2e6), None);
    }

    #[test]
    fn empreinte_et_etat_a_jour() {
        let t = tempfile::tempdir().unwrap();
        let p = t.path();
        std::fs::create_dir_all(p.join("sources/sous")).unwrap();
        std::fs::write(p.join("sources/sous/a.mov"), b"video").unwrap();
        assert!(!est_a_jour(p, "sous/a.mov"));

        let mp4 = chemin_proxy(p, "sous/a.mov").unwrap();
        std::fs::create_dir_all(mp4.parent().unwrap()).unwrap();
        std::fs::write(&mp4, b"proxy").unwrap();
        assert!(!est_a_jour(p, "sous/a.mov"), "sans json");

        let e = empreinte_de(&p.join("sources/sous/a.mov")).unwrap();
        let json = chemin_empreinte(p, "sous/a.mov").unwrap();
        std::fs::write(&json, serde_json::to_vec(&e).unwrap()).unwrap();
        assert!(est_a_jour(p, "sous/a.mov"));

        // La source change de taille : périmé.
        std::fs::write(p.join("sources/sous/a.mov"), b"video plus longue").unwrap();
        assert!(!est_a_jour(p, "sous/a.mov"));
        // JSON illisible, ou mp4 absent : périmé.
        std::fs::write(&json, b"{").unwrap();
        assert!(!est_a_jour(p, "sous/a.mov"));
        assert!(!est_a_jour(p, "../a.mov"));
    }

    fn ffmpeg_dispo() -> Option<(PathBuf, PathBuf)> {
        Some((which::which("ffmpeg").ok()?, which::which("ffprobe").ok()?))
    }

    #[tokio::test]
    async fn proxy_reel_avec_ffmpeg() {
        let Some((ffmpeg, ffprobe)) = ffmpeg_dispo() else {
            eprintln!("ffmpeg/ffprobe absents : test ignoré");
            return;
        };
        let t = tempfile::tempdir().unwrap();
        let p = t.path();
        std::fs::create_dir_all(p.join("sources")).unwrap();
        let source = p.join("sources/mire.mp4");
        let ok = Std::new(&ffmpeg)
            .args([
                "-v",
                "error",
                "-y",
                "-f",
                "lavfi",
                "-i",
                "testsrc=size=1280x720:rate=25:duration=2",
            ])
            .args(["-f", "lavfi", "-i", "sine=frequency=440:duration=2"])
            .args(["-c:v", "libx264", "-crf", "10", "-c:a", "aac", "-shortest"])
            .arg(&source)
            .status()
            .unwrap()
            .success();
        assert!(ok, "génération de la source");
        let infos = crate::sonde::sonder(&ffprobe, &source).unwrap();
        assert!(!est_a_jour(p, "mire.mp4"));

        let derniere = std::sync::Arc::new(std::sync::Mutex::new(0.0f64));
        let d = derniere.clone();
        let sortie = fabriquer(
            &ffmpeg,
            p,
            "mire.mp4",
            &infos,
            move |f| *d.lock().unwrap() = f,
            &Annulation::new(),
        )
        .await
        .unwrap();
        assert_eq!(sortie, p.join("proxys/mire.mp4.mp4"));
        assert!(!p.join("proxys/mire.mp4.mp4.partiel").exists());
        assert!(
            std::fs::metadata(&sortie).unwrap().len() < std::fs::metadata(&source).unwrap().len()
        );
        let lu = crate::sonde::sonder(&ffprobe, &sortie).unwrap();
        assert_eq!(lu.hauteur, Some(720));
        assert!(lu.a_audio);
        assert!(*derniere.lock().unwrap() > 0.5);
        assert!(est_a_jour(p, "mire.mp4"));

        // La source change : le proxy est périmé.
        std::fs::write(&source, b"autre contenu").unwrap();
        assert!(!est_a_jour(p, "mire.mp4"));
    }

    #[tokio::test]
    async fn annulation_supprime_le_partiel() {
        let Some((ffmpeg, ffprobe)) = ffmpeg_dispo() else {
            return;
        };
        let t = tempfile::tempdir().unwrap();
        let p = t.path();
        std::fs::create_dir_all(p.join("sources")).unwrap();
        let source = p.join("sources/m.mp4");
        assert!(Std::new(&ffmpeg)
            .args([
                "-v",
                "error",
                "-y",
                "-f",
                "lavfi",
                "-i",
                "testsrc=size=1920x1080:rate=25:duration=60"
            ])
            .args(["-c:v", "libx264", "-preset", "ultrafast"])
            .arg(&source)
            .status()
            .unwrap()
            .success());
        let infos = crate::sonde::sonder(&ffprobe, &source).unwrap();
        let annulation = Annulation::new();
        let a = annulation.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(300)).await;
            a.annuler();
        });
        let r = fabriquer(&ffmpeg, p, "m.mp4", &infos, |_| {}, &annulation).await;
        assert!(matches!(r, Err(ErreurProxy::Annulee)), "{r:?}");
        assert!(!p.join("proxys/m.mp4.mp4.partiel").exists());
        assert!(!p.join("proxys/m.mp4.mp4").exists());
    }
}
