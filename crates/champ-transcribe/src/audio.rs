//! Extraction de l'audio d'une vidéo par FFmpeg : PCM 16 bits, 16 kHz, mono, converti en f32.

use std::ffi::OsString;
use std::io::Read;
use std::path::Path;
use std::process::{Command, Stdio};

/// Fréquence d'échantillonnage attendue par whisper.
pub const FREQUENCE: usize = 16_000;

#[derive(Debug, thiserror::Error)]
pub enum ErreurAudio {
    #[error("impossible de lancer FFmpeg ({programme}) : {source}")]
    Lancement {
        programme: String,
        source: std::io::Error,
    },
    #[error("lecture de la sortie de FFmpeg : {0}")]
    Lecture(std::io::Error),
    #[error("FFmpeg a échoué ({code}) : {message}")]
    Echec { code: String, message: String },
}

/// Arguments FFmpeg : audio seul, mono, 16 kHz, s16le sur la sortie standard.
pub fn arguments_ffmpeg(video: &Path) -> Vec<OsString> {
    let mut args: Vec<OsString> = ["-nostdin", "-v", "error", "-i"]
        .iter()
        .map(OsString::from)
        .collect();
    args.push(video.as_os_str().to_owned());
    args.extend(
        ["-vn", "-ac", "1", "-ar", "16000", "-f", "s16le", "-"]
            .iter()
            .map(OsString::from),
    );
    args
}

/// Convertit des octets s16le (petit boutiste) en échantillons f32 entre -1 et 1.
/// Un éventuel octet isolé en fin de flux est ignoré.
pub fn s16le_vers_f32(octets: &[u8]) -> Vec<f32> {
    let (paires, _reste) = octets.as_chunks::<2>();
    paires
        .iter()
        .map(|p| f32::from(i16::from_le_bytes(*p)) / 32768.0)
        .collect()
}

/// Extrait l'audio de `video` avec le FFmpeg donné.
pub fn extraire_audio(ffmpeg: &Path, video: &Path) -> Result<Vec<f32>, ErreurAudio> {
    let mut commande = Command::new(ffmpeg);
    commande
        .args(arguments_ffmpeg(video))
        .env("NO_COLOR", "1")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        commande.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    let mut enfant = commande.spawn().map_err(|source| ErreurAudio::Lancement {
        programme: ffmpeg.display().to_string(),
        source,
    })?;
    let mut stderr = enfant.stderr.take().expect("stderr demandé");
    let fil = std::thread::spawn(move || {
        let mut texte = String::new();
        let _ = stderr.read_to_string(&mut texte);
        texte
    });
    let mut octets = Vec::new();
    let lecture = enfant
        .stdout
        .take()
        .expect("stdout demandé")
        .read_to_end(&mut octets);
    let statut = enfant.wait().map_err(ErreurAudio::Lecture)?;
    let message = fil.join().unwrap_or_default();
    lecture.map_err(ErreurAudio::Lecture)?;
    if !statut.success() {
        return Err(ErreurAudio::Echec {
            code: statut
                .code()
                .map_or_else(|| "signal".into(), |c| c.to_string()),
            message: message.trim().to_string(),
        });
    }
    Ok(s16le_vers_f32(&octets))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn conversion_s16le() {
        let octets = [0x00, 0x00, 0x00, 0x40, 0x00, 0xC0, 0xFF, 0x7F, 0x99];
        let v = s16le_vers_f32(&octets);
        assert_eq!(v.len(), 4); // l'octet isolé est ignoré
        assert_eq!(v[0], 0.0);
        assert_eq!(v[1], 0.5);
        assert_eq!(v[2], -0.5);
        assert!((v[3] - 0.999_97).abs() < 1e-4);
    }

    #[test]
    fn arguments_attendus() {
        let args = arguments_ffmpeg(Path::new("a b.mp4"));
        let texte: Vec<_> = args
            .iter()
            .map(|a| a.to_string_lossy().into_owned())
            .collect();
        let i = texte.iter().position(|a| a == "-i").unwrap();
        assert_eq!(texte[i + 1], "a b.mp4");
        assert_eq!(
            &texte[i + 2..],
            ["-vn", "-ac", "1", "-ar", "16000", "-f", "s16le", "-"]
        );
    }

    #[test]
    fn ffmpeg_introuvable() {
        let r = extraire_audio(Path::new("/nulle/part/ffmpeg"), Path::new("x.mp4"));
        assert!(matches!(r, Err(ErreurAudio::Lancement { .. })));
    }

    #[test]
    fn extraction_avec_le_vrai_ffmpeg_si_present() {
        let ffmpeg = Path::new("ffmpeg");
        if Command::new(ffmpeg)
            .arg("-version")
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .map_or(true, |s| !s.success())
        {
            eprintln!("ffmpeg absent du PATH : test ignoré");
            return;
        }
        let dossier = tempfile::tempdir().unwrap();
        let wav = dossier.path().join("son.wav");
        let ok = Command::new(ffmpeg)
            .args([
                "-v",
                "error",
                "-f",
                "lavfi",
                "-i",
                "sine=frequency=440:duration=2",
            ])
            .arg(&wav)
            .status()
            .unwrap()
            .success();
        assert!(ok);
        let audio = extraire_audio(ffmpeg, &wav).unwrap();
        let attendu = 2 * FREQUENCE;
        assert!(
            audio.len().abs_diff(attendu) < FREQUENCE / 10,
            "{}",
            audio.len()
        );
        assert!(audio.iter().any(|x| x.abs() > 0.1));
        // fichier inexistant : échec propre
        let r = extraire_audio(ffmpeg, &dossier.path().join("absent.mp4"));
        assert!(matches!(r, Err(ErreurAudio::Echec { .. })));
    }
}
