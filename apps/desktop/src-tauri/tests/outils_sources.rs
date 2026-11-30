//! Les outils `transcrire`, `transcription_lire` et `projet_lire` de l'agent, branchés sur les sources
//! (lot L4.9). Faux moteur de transcription (`CHAMP_FAUX_TRANSCRIPTION=1`) ; les tests qui ont besoin de
//! vidéos utilisent le vrai FFmpeg et retournent sans échec s'il n'est pas dans le PATH.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::time::Duration;

use champ_agent::{CommandeAgent, EvenementAgent, FinDeTour};
use champ_core::projet;
use champ_libre_lib::moteur::FauxFournisseur;
use champ_libre_lib::sessions::{ConfigAgents, EtatAgents, Sortie};
use champ_libre_lib::sources::MoteurSources;
use champ_render::hyperframes::CommandeHyperframes;
use tempfile::TempDir;
use tokio::sync::mpsc::unbounded_channel;

const DELAI: Duration = Duration::from_secs(90);
const CLE: &str = "p";

fn racine() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..")
}

fn ffmpeg_present() -> bool {
    ["ffmpeg", "ffprobe"].iter().all(|p| {
        Command::new(p)
            .arg("-version")
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|s| s.success())
    })
}

fn moteur_sources(tmp: &Path) -> MoteurSources {
    std::env::set_var("CHAMP_FAUX_TRANSCRIPTION", "1");
    let fournisseur = FauxFournisseur::pret(
        CommandeHyperframes {
            programme: PathBuf::from("node"),
            args: vec![],
            env: vec![],
        },
        tmp,
        tmp,
    );
    MoteurSources::nouveau(
        Arc::new(fournisseur),
        Arc::new(|_| {}),
        tmp.join("donnees"),
        tmp.join("cache/index.sqlite"),
    )
}

fn faire_video(sortie: &Path) {
    let ok = Command::new("ffmpeg")
        .args(["-v", "error", "-y", "-f", "lavfi", "-i"])
        .arg("testsrc=size=640x360:rate=25:duration=3")
        .args(["-f", "lavfi", "-i", "sine=frequency=440:duration=3"])
        .args(["-c:v", "libx264", "-pix_fmt", "yuv420p", "-c:a", "aac"])
        .args(["-shortest"])
        .arg(sortie)
        .status()
        .unwrap()
        .success();
    assert!(ok, "ffmpeg n'a pas fabriqué la vidéo de test");
}

/// Sans FFmpeg : les refus clairs et le cas « déjà transcrite ».
#[tokio::test(flavor = "multi_thread")]
async fn transcrire_refuse_ce_qui_n_a_rien_a_transcrire() {
    let tmp = TempDir::new().unwrap();
    let (projet, _) = projet::creer_projet(tmp.path(), "Film").unwrap();
    fs::create_dir_all(projet.join("sources")).unwrap();
    fs::write(projet.join("sources/notes.txt"), "bonjour").unwrap();
    let m = moteur_sources(tmp.path());

    let e = m
        .transcrire_et_attendre(CLE, &projet, "sources/absente.mp4")
        .await
        .unwrap_err();
    assert!(e.contains("n'existe pas"), "{e}");

    let e = tokio::time::timeout(
        DELAI,
        m.transcrire_et_attendre(CLE, &projet, "sources/notes.txt"),
    )
    .await
    .expect("l'attente ne finit pas")
    .unwrap_err();
    assert!(e.contains("n'est pas un fichier audio ou vidéo"), "{e}");

    // Une transcription déjà à jour : rien à attendre, même sans FFmpeg.
    fs::write(projet.join("sources/a.mp4"), "x").unwrap();
    fs::create_dir_all(projet.join("transcriptions")).unwrap();
    fs::write(
        projet.join("transcriptions/a.mp4.json"),
        r#"{"langue":"fr","modele":"faux","duree_s":1.0,"mots":[]}"#,
    )
    .unwrap();
    m.transcrire_et_attendre(CLE, &projet, "a.mp4")
        .await
        .unwrap();
}

/// Un tour de l'agent : transcrire (attend la fin), lire, projet_lire.
#[tokio::test(flavor = "multi_thread")]
async fn l_agent_transcrit_lit_et_voit_les_sources() {
    if !ffmpeg_present() {
        return;
    }
    let tmp = TempDir::new().unwrap();
    let (projet, _) = projet::creer_projet(tmp.path(), "Film").unwrap();
    fs::create_dir_all(projet.join("sources")).unwrap();
    faire_video(&projet.join("sources/clip.mp4"));
    let sources = moteur_sources(tmp.path());

    let scenario = tmp.path().join("sources.json");
    fs::write(
        &scenario,
        r#"{ "mode_initial": "default",
  "tours": [ [
    { "mcp": { "serveur": "champ", "outil": "transcrire", "arguments": { "source": "sources/absente.mp4" } } },
    { "dire": "ABSENTE=[{{mcp}}] " },
    { "mcp": { "serveur": "champ", "outil": "transcrire", "arguments": { "source": "sources/clip.mp4" } } },
    { "dire": "TRANSCRIRE=[{{mcp}}] " },
    { "mcp": { "serveur": "champ", "outil": "transcription_lire", "arguments": { "source": "sources/clip.mp4" } } },
    { "dire": "LIRE=[{{mcp}}] " },
    { "mcp": { "serveur": "champ", "outil": "projet_lire", "arguments": {} } },
    { "dire": "PROJET=[{{mcp}}]" }
  ] ] }"#,
    )
    .unwrap();

    let (tx, mut rx) = unbounded_channel();
    let agents = EtatAgents::nouveau(
        ConfigAgents {
            programme_mcp: PathBuf::from(env!("CARGO_BIN_EXE_champ-libre")),
            dossier_adaptateurs: tmp.path().join("adaptateurs"),
        },
        Arc::new(move |s| {
            let _ = tx.send(s);
        }),
    );
    agents.fixer_sources(sources.clone());
    agents.fixer_commande(Some(CommandeAgent {
        programme: PathBuf::from("node"),
        args: vec![
            racine()
                .join("crates/champ-agent/tests/faux-agent/faux-agent.mjs")
                .display()
                .to_string(),
            "--scenario".into(),
            scenario.display().to_string(),
        ],
        env: vec![],
    }));
    agents
        .envoyer(CLE, &projet, "Transcris le clip", &[])
        .unwrap();

    let texte = tokio::time::timeout(DELAI, async {
        let mut texte = String::new();
        loop {
            match rx.recv().await.expect("canal fermé") {
                Sortie::Evenement(e) => {
                    if let EvenementAgent::Texte { morceau } = e.evenement {
                        texte.push_str(&morceau);
                    }
                }
                Sortie::Fin(f) => {
                    assert_eq!(f.fin, FinDeTour::Termine);
                    return texte;
                }
                Sortie::Erreur(e) => panic!("erreur du tour : {}", e.message),
                _ => {}
            }
        }
    })
    .await
    .expect("délai dépassé");
    agents.fermer_tout().await;

    assert!(texte.contains("ABSENTE=["), "{texte}");
    assert!(texte.contains("n'existe pas"), "{texte}");
    assert!(
        texte.contains("Transcription de sources/clip.mp4 prête"),
        "{texte}"
    );
    assert!(texte.contains("\n[00:00] m0 m1 m2"), "{texte}");
    let projet_lu = &texte[texte.find("PROJET=[").unwrap()..];
    assert!(projet_lu.contains("sources/clip.mp4, 00:03, 640x360, audio, transcription faite"));
}
