//! Lecture des caractéristiques d’un média par ffprobe (lot L4).

use std::path::Path;
use std::process::{Command, Stdio};

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Ce qu'on sait d'un fichier audio ou vidéo.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct InfosMedia {
    /// Durée en secondes.
    pub duree: f64,
    /// Largeur affichée (rotation prise en compte), `None` sans flux vidéo.
    pub largeur: Option<u32>,
    /// Hauteur affichée (rotation prise en compte), `None` sans flux vidéo.
    pub hauteur: Option<u32>,
    /// Images par seconde, `None` sans flux vidéo ou si inconnu.
    pub images_par_seconde: Option<f64>,
    /// Le fichier contient au moins un flux audio.
    pub a_audio: bool,
    /// Codec du premier flux vidéo (`h264`, …).
    pub codec_video: Option<String>,
    /// Rotation d'affichage en degrés (0, 90, 180 ou 270).
    pub rotation: i32,
}

/// Ce qui peut empêcher de lire un média.
#[derive(Debug, thiserror::Error)]
pub enum ErreurSonde {
    #[error("Impossible de lancer ffprobe (« {programme} ») : {detail}")]
    Lancement { programme: String, detail: String },

    #[error("ffprobe n'a pas pu lire « {fichier} » : {detail}")]
    Echec { fichier: String, detail: String },

    #[error("La réponse de ffprobe est illisible : {0}")]
    Reponse(String),

    #[error("Ce fichier ne contient ni vidéo ni audio.")]
    SansMedia,
}

/// Lance ffprobe sur `fichier` et en tire les caractéristiques.
pub fn sonder(ffprobe: &Path, fichier: &Path) -> Result<InfosMedia, ErreurSonde> {
    let mut commande = Command::new(ffprobe);
    commande
        .args([
            "-v",
            "error",
            "-print_format",
            "json",
            "-show_format",
            "-show_streams",
        ])
        .arg(fichier)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        commande.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    let sortie = commande.output().map_err(|e| ErreurSonde::Lancement {
        programme: ffprobe.display().to_string(),
        detail: e.to_string(),
    })?;
    if !sortie.status.success() {
        return Err(ErreurSonde::Echec {
            fichier: fichier.display().to_string(),
            detail: String::from_utf8_lossy(&sortie.stderr).trim().to_string(),
        });
    }
    analyser(&String::from_utf8_lossy(&sortie.stdout))
}

/// Tire les caractéristiques de la sortie JSON de ffprobe.
pub fn analyser(json: &str) -> Result<InfosMedia, ErreurSonde> {
    let v: Value = serde_json::from_str(json).map_err(|e| ErreurSonde::Reponse(e.to_string()))?;
    let vide = Vec::new();
    let flux: &[Value] = v.get("streams").and_then(Value::as_array).unwrap_or(&vide);
    let video = flux.iter().find(|f| {
        type_de(f) == "video"
            // Une pochette (image jointe à un mp3) n'est pas une vidéo.
            && f.pointer("/disposition/attached_pic").and_then(Value::as_i64) != Some(1)
    });
    let a_audio = flux.iter().any(|f| type_de(f) == "audio");
    if video.is_none() && !a_audio {
        return Err(ErreurSonde::SansMedia);
    }

    let nombre = |val: Option<&Value>| -> Option<f64> {
        match val? {
            Value::String(s) => s.trim().parse().ok(),
            Value::Number(n) => n.as_f64(),
            _ => None,
        }
    };
    let duree = nombre(v.pointer("/format/duration"))
        .or_else(|| video.and_then(|f| nombre(f.get("duration"))))
        .or_else(|| {
            flux.iter()
                .filter_map(|f| nombre(f.get("duration")))
                .reduce(f64::max)
        })
        .filter(|d| d.is_finite() && *d >= 0.0)
        .unwrap_or(0.0);

    let dimension = |cle: &str| {
        video
            .and_then(|f| f.get(cle))
            .and_then(Value::as_u64)
            .and_then(|n| u32::try_from(n).ok())
            .filter(|n| *n > 0)
    };
    let (mut largeur, mut hauteur) = (dimension("width"), dimension("height"));

    let rotation = video.map_or(0, rotation_de);
    if rotation == 90 || rotation == 270 {
        std::mem::swap(&mut largeur, &mut hauteur);
    }

    let images_par_seconde = video.and_then(|f| {
        fraction(f.get("avg_frame_rate")?.as_str()?)
            .or_else(|| fraction(f.get("r_frame_rate")?.as_str()?))
    });

    Ok(InfosMedia {
        duree,
        largeur,
        hauteur,
        images_par_seconde,
        a_audio,
        codec_video: video
            .and_then(|f| f.get("codec_name"))
            .and_then(Value::as_str)
            .map(str::to_owned),
        rotation,
    })
}

fn type_de(flux: &Value) -> &str {
    flux.get("codec_type").and_then(Value::as_str).unwrap_or("")
}

/// « 30000/1001 » devient 29,97. `0/0` (inconnu) donne `None`.
fn fraction(texte: &str) -> Option<f64> {
    let (num, den) = match texte.split_once('/') {
        Some((n, d)) => (n.trim().parse::<f64>().ok()?, d.trim().parse::<f64>().ok()?),
        None => (texte.trim().parse::<f64>().ok()?, 1.0),
    };
    let valeur = num / den;
    (den != 0.0 && valeur.is_finite() && valeur > 0.0).then_some(valeur)
}

/// Rotation d'affichage, ramenée à 0, 90, 180 ou 270.
fn rotation_de(flux: &Value) -> i32 {
    let brute = flux
        .get("side_data_list")
        .and_then(Value::as_array)
        .and_then(|l| l.iter().find_map(|d| d.get("rotation")))
        .or_else(|| flux.pointer("/tags/rotate"))
        .and_then(|r| match r {
            Value::String(s) => s.trim().parse::<f64>().ok(),
            Value::Number(n) => n.as_f64(),
            _ => None,
        })
        .unwrap_or(0.0);
    // Arrondi au quart de tour : seuls 0, 90, 180 et 270 ont un sens pour l'affichage.
    let quarts = (brute / 90.0).round() as i64;
    (quarts.rem_euclid(4) * 90) as i32
}

#[cfg(test)]
mod tests {
    use super::*;

    const VIDEO_AUDIO: &str = r#"{
      "streams": [
        {"codec_type":"video","codec_name":"h264","width":1920,"height":1080,
         "avg_frame_rate":"30000/1001","r_frame_rate":"30000/1001","duration":"12.5"},
        {"codec_type":"audio","codec_name":"aac","duration":"12.5"}
      ],
      "format": {"duration":"12.512000"}
    }"#;

    #[test]
    fn video_avec_audio_et_fps_fractionnaire() {
        let i = analyser(VIDEO_AUDIO).unwrap();
        assert!((i.duree - 12.512).abs() < 1e-9);
        assert_eq!((i.largeur, i.hauteur), (Some(1920), Some(1080)));
        assert!((i.images_par_seconde.unwrap() - 29.97).abs() < 0.001);
        assert!(i.a_audio);
        assert_eq!(i.codec_video.as_deref(), Some("h264"));
        assert_eq!(i.rotation, 0);
    }

    #[test]
    fn audio_seul() {
        let i = analyser(
            r#"{"streams":[{"codec_type":"audio","codec_name":"mp3"}],"format":{"duration":"61.0"}}"#,
        )
        .unwrap();
        assert_eq!(i.duree, 61.0);
        assert!(i.a_audio);
        assert_eq!(
            (i.largeur, i.hauteur, i.images_par_seconde),
            (None, None, None)
        );
        assert_eq!(i.codec_video, None);
    }

    #[test]
    fn pochette_n_est_pas_une_video() {
        let i = analyser(
            r#"{"streams":[
              {"codec_type":"audio","codec_name":"mp3"},
              {"codec_type":"video","codec_name":"mjpeg","width":500,"height":500,
               "avg_frame_rate":"0/0","disposition":{"attached_pic":1}}],
              "format":{"duration":"3"}}"#,
        )
        .unwrap();
        assert_eq!(i.largeur, None);
        assert_eq!(i.codec_video, None);
    }

    #[test]
    fn rotation_par_side_data_echange_les_dimensions() {
        let i = analyser(
            r#"{"streams":[{"codec_type":"video","codec_name":"hevc","width":1920,"height":1080,
              "avg_frame_rate":"30/1","side_data_list":[{"side_data_type":"Display Matrix","rotation":-90}]}],
              "format":{"duration":"2"}}"#,
        )
        .unwrap();
        assert_eq!(i.rotation, 270);
        assert_eq!((i.largeur, i.hauteur), (Some(1080), Some(1920)));
        assert_eq!(i.images_par_seconde, Some(30.0));
    }

    #[test]
    fn rotation_par_tag_rotate() {
        let i = analyser(
            r#"{"streams":[{"codec_type":"video","codec_name":"h264","width":640,"height":360,
              "avg_frame_rate":"25/1","tags":{"rotate":"90"}}],"format":{"duration":"1"}}"#,
        )
        .unwrap();
        assert_eq!(i.rotation, 90);
        assert_eq!((i.largeur, i.hauteur), (Some(360), Some(640)));
    }

    #[test]
    fn rotation_180_garde_les_dimensions() {
        let i = analyser(
            r#"{"streams":[{"codec_type":"video","codec_name":"h264","width":640,"height":360,
              "tags":{"rotate":"180"}}],"format":{"duration":"1"}}"#,
        )
        .unwrap();
        assert_eq!(i.rotation, 180);
        assert_eq!((i.largeur, i.hauteur), (Some(640), Some(360)));
    }

    #[test]
    fn fps_inconnu_et_duree_du_flux() {
        let i = analyser(
            r#"{"streams":[{"codec_type":"video","codec_name":"vp9","width":10,"height":10,
              "avg_frame_rate":"0/0","r_frame_rate":"24/1","duration":"4.0"}],"format":{}}"#,
        )
        .unwrap();
        assert_eq!(i.images_par_seconde, Some(24.0));
        assert_eq!(i.duree, 4.0);
    }

    #[test]
    fn refuse_json_invalide_et_fichier_sans_media() {
        assert!(matches!(
            analyser("pas du json"),
            Err(ErreurSonde::Reponse(_))
        ));
        assert!(matches!(
            analyser(r#"{"streams":[],"format":{}}"#),
            Err(ErreurSonde::SansMedia)
        ));
    }

    #[test]
    fn vrai_ffprobe_si_present() {
        let (Ok(ffprobe), Ok(ffmpeg)) = (which::which("ffprobe"), which::which("ffmpeg")) else {
            return;
        };
        let dossier = tempfile::tempdir().unwrap();
        let video = dossier.path().join("essai.mp4");
        let ok = Command::new(ffmpeg)
            .args(["-v", "error", "-f", "lavfi", "-i"])
            .arg("testsrc=duration=1:size=320x240:rate=25")
            .args([
                "-f",
                "lavfi",
                "-i",
                "sine=duration=1",
                "-shortest",
                "-pix_fmt",
                "yuv420p",
                "-y",
            ])
            .arg(&video)
            .status()
            .map(|s| s.success())
            .unwrap_or(false);
        if !ok {
            return; // ffmpeg sans encodeur adapté : on ne juge pas ici.
        }
        let i = sonder(&ffprobe, &video).unwrap();
        assert_eq!((i.largeur, i.hauteur), (Some(320), Some(240)));
        assert_eq!(i.images_par_seconde, Some(25.0));
        assert!(i.a_audio);
        assert!((i.duree - 1.0).abs() < 0.2);
        assert!(sonder(&ffprobe, &dossier.path().join("absent.mp4")).is_err());
    }
}
