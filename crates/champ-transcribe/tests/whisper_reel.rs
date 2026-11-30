//! Test réel du moteur whisper.cpp avec le petit modèle `tiny` (77 Mo, téléchargé une fois).
//!
//! Lancer : `cargo test -p champ-transcribe --features whisper --test whisper_reel -- --ignored --nocapture`
//!
//! - `CHAMP_CACHE_MODELES` : dossier où garder le modèle (défaut : un dossier du dossier temporaire).
//! - L'audio vient de `espeak-ng` (Linux) ou `say` (Mac) s'ils existent ; sinon c'est une sinusoïde, et le
//!   test vérifie seulement que tout s'exécute et que les temps sont cohérents.
//! - FFmpeg doit être dans le `PATH`.
#![cfg(feature = "whisper")]

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::AtomicBool;

use champ_transcribe::modeles::{self, Modele};
use champ_transcribe::{s16le_vers_f32, transcrire_audio, Empreinte, Moteur, MoteurWhisper};

const TEXTE: &str =
    "Bonjour, ceci est un essai de transcription. Nous allons parler de montage vidéo.";

/// Convertit un fichier audio quelconque en PCM f32, 16 kHz, mono.
fn charger_pcm(fichier: &Path) -> Vec<f32> {
    let sortie = Command::new("ffmpeg")
        .args(["-v", "error", "-i"])
        .arg(fichier)
        .args(["-ac", "1", "-ar", "16000", "-f", "s16le", "-"])
        .output()
        .expect("ffmpeg introuvable dans le PATH");
    assert!(sortie.status.success(), "ffmpeg a échoué");
    s16le_vers_f32(&sortie.stdout)
}

/// Une voix de synthèse si on en trouve une. `None` sinon.
fn parole(dossier: &Path) -> Option<Vec<f32>> {
    let wav = dossier.join("parole.wav");
    let ok = Command::new("espeak-ng")
        .args(["-v", "fr", "-w"])
        .arg(&wav)
        .arg(TEXTE)
        .status()
        .map(|s| s.success())
        .unwrap_or(false);
    let ok = ok || {
        let aiff = dossier.join("parole.aiff");
        Command::new("say")
            .args(["-v", "Thomas", "-o"])
            .arg(&aiff)
            .arg(TEXTE)
            .status()
            .map(|s| s.success())
            .unwrap_or(false)
            && std::fs::rename(&aiff, &wav).is_ok()
    };
    ok.then(|| charger_pcm(&wav))
}

fn sinusoide(dossier: &Path) -> Vec<f32> {
    let wav = dossier.join("sinus.wav");
    let s = Command::new("ffmpeg")
        .args([
            "-v",
            "error",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=440:duration=6",
        ])
        .arg(&wav)
        .status()
        .expect("ffmpeg introuvable dans le PATH");
    assert!(s.success());
    charger_pcm(&wav)
}

fn dossier_cache() -> PathBuf {
    std::env::var_os("CHAMP_CACHE_MODELES")
        .map(PathBuf::from)
        .unwrap_or_else(|| std::env::temp_dir().join("champ-cache-modeles"))
}

#[test]
#[ignore = "télécharge le modèle tiny (77 Mo) et compile whisper.cpp : à lancer à la demande"]
fn whisper_reel_avec_tiny() {
    let cache = dossier_cache();
    let chemin = modeles::telecharger(&cache, Modele::Tiny, &|_, _| {}, &AtomicBool::new(false))
        .expect("téléchargement du modèle tiny");
    assert!(modeles::est_installe(&cache, Modele::Tiny));

    let moteur = MoteurWhisper::charger(&chemin, 2).expect("chargement du modèle");
    assert_eq!(moteur.modele(), "tiny");

    let temp = tempfile::tempdir().unwrap();
    let (audio, voix) = match parole(temp.path()) {
        Some(a) => (a, true),
        None => {
            eprintln!("pas de voix de synthèse (espeak-ng, say) : sinusoïde, contrôles de cohérence seulement");
            (sinusoide(temp.path()), false)
        }
    };
    let duree = audio.len() as f64 / 16000.0;
    assert!(duree > 2.0, "audio trop court : {duree} s");

    let langue = voix.then_some("fr");
    let sortie = moteur.transcrire(&audio, langue).expect("transcription");
    eprintln!("langue {:?}, {} mots", sortie.langue, sortie.mots.len());
    for m in &sortie.mots {
        eprintln!(
            "  {:6.2} - {:6.2}  {:.2}  {}",
            m.debut_s, m.fin_s, m.proba, m.texte
        );
    }

    // Cohérence des temps et des probabilités, avec ou sans parole.
    assert!(sortie.langue.is_some());
    let mut precedent = 0.0;
    for m in &sortie.mots {
        assert!(!m.texte.trim().is_empty());
        assert!(
            !m.texte.starts_with("[_"),
            "jeton spécial gardé : {}",
            m.texte
        );
        assert!(
            m.debut_s >= 0.0 && m.fin_s >= m.debut_s,
            "temps incohérents : {m:?}"
        );
        assert!(
            m.fin_s <= duree + 1.0,
            "mot après la fin de l'audio : {m:?}"
        );
        assert!(m.debut_s >= precedent - 0.5, "ordre cassé : {m:?}");
        assert!((0.0..=1.0).contains(&m.proba), "proba hors bornes : {m:?}");
        precedent = m.debut_s;
    }
    if voix {
        assert!(
            !sortie.mots.is_empty(),
            "aucun mot reconnu sur de la parole"
        );
        assert_eq!(sortie.langue.as_deref(), Some("fr"));
    }

    // Audio trop court : pas d'erreur, pas de mot.
    let court = moteur.transcrire(&audio[..800], None).unwrap();
    assert!(court.mots.is_empty());

    // Et par l'orchestration complète (morceaux, reprise).
    let travail = temp.path().join("transcriptions");
    let t = transcrire_audio(
        &audio,
        Path::new("essai.wav"),
        &Empreinte {
            taille: 1,
            modif_ms: 1,
        },
        &travail,
        &moteur,
        langue,
        &AtomicBool::new(false),
        &|_| {},
    )
    .expect("transcrire_audio");
    assert_eq!(t.modele, "tiny");
    assert!((t.duree_s - duree).abs() < 0.1);
}
