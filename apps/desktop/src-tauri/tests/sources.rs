//! Tests du dépôt, du proxy et de la transcription en arrière-plan, avec le faux moteur de transcription
//! (`CHAMP_FAUX_TRANSCRIPTION=1`) et le vrai FFmpeg, seulement s'il est dans le PATH (sinon le test
//! retourne sans échec). Rien n'est téléchargé.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc::{channel, Receiver};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use champ_core::projet;
use champ_index::Index;
use champ_libre_lib::moteur::FauxFournisseur;
use champ_libre_lib::sources::{Emetteur, Etape, EtatSources, MoteurSources};
use champ_render::hyperframes::CommandeHyperframes;
use champ_render::proxy;
use tempfile::TempDir;

const DELAI: Duration = Duration::from_secs(90);
const CLE: &str = "client/film";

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

struct Cadre {
    tmp: TempDir,
    projet: PathBuf,
    moteur: MoteurSources,
    rx: Receiver<EtatSources>,
}

fn cadre() -> Cadre {
    std::env::set_var("CHAMP_FAUX_TRANSCRIPTION", "1");
    let tmp = TempDir::new().unwrap();
    fs::create_dir_all(tmp.path().join("client")).unwrap();
    let (projet, _) = projet::creer_projet(tmp.path().join("client"), "film").unwrap();
    let fichier_index = tmp.path().join("cache/index.sqlite");
    fs::create_dir_all(fichier_index.parent().unwrap()).unwrap();
    // le projet doit être connu de l'index pour que ses passages y entrent
    Index::ouvrir(&fichier_index)
        .unwrap()
        .indexer_projet(tmp.path(), CLE)
        .unwrap();
    let fournisseur = FauxFournisseur::pret(
        CommandeHyperframes {
            programme: PathBuf::from("node"),
            args: vec![],
            env: vec![],
        },
        tmp.path(),
        tmp.path(),
    );
    let (tx, rx) = channel();
    let tx = Mutex::new(tx);
    let emettre: Emetteur = Arc::new(move |e| {
        let _ = tx.lock().unwrap().send(e);
    });
    let moteur = MoteurSources::nouveau(
        Arc::new(fournisseur),
        emettre,
        tmp.path().join("donnees"),
        fichier_index,
    );
    Cadre {
        tmp,
        projet,
        moteur,
        rx,
    }
}

fn faire_video(sortie: &Path, codec: &str) {
    let ok = Command::new("ffmpeg")
        .args(["-v", "error", "-y", "-f", "lavfi", "-i"])
        .arg("testsrc=size=1280x720:rate=25:duration=3")
        .args(["-f", "lavfi", "-i", "sine=frequency=440:duration=3"])
        .args([
            "-c:v",
            codec,
            "-pix_fmt",
            "yuv420p",
            "-c:a",
            "aac",
            "-shortest",
        ])
        .arg(sortie)
        .status()
        .unwrap()
        .success();
    assert!(ok, "ffmpeg n'a pas fabriqué la vidéo de test");
}

fn fini(e: &Etape) -> bool {
    !matches!(e, Etape::Attente | Etape::EnCours { .. })
}

/// Attend un état où `ok` est vrai, et le rend.
fn attendre(rx: &Receiver<EtatSources>, ok: impl Fn(&EtatSources) -> bool) -> EtatSources {
    let fin = Instant::now() + DELAI;
    let mut dernier = None;
    while let Some(reste) = fin.checked_duration_since(Instant::now()) {
        match rx.recv_timeout(reste) {
            Ok(e) => {
                if ok(&e) {
                    return e;
                }
                dernier = Some(e);
            }
            Err(_) => break,
        }
    }
    panic!("délai dépassé, dernier état : {dernier:#?}");
}

#[test]
fn depot_proxy_transcription_et_index() {
    if !ffmpeg_present() {
        return;
    }
    let c = cadre();
    let depot = c.tmp.path().join("depot");
    fs::create_dir_all(&depot).unwrap();
    // mpeg4 : pas du H.264, donc un proxy est nécessaire.
    faire_video(&depot.join("clip.mp4"), "mpeg4");
    c.moteur
        .importer(
            CLE,
            &c.projet,
            &[depot.join("clip.mp4").to_string_lossy().into_owned()],
        )
        .unwrap();

    let etat = attendre(&c.rx, |e| {
        e.sources.len() == 1
            && e.sources[0].chemin == "sources/clip.mp4"
            && e.sources[0].infos.is_some()
            && fini(&e.sources[0].proxy)
            && fini(&e.sources[0].transcription)
    });
    assert_eq!(etat.projet, CLE);
    let s = &etat.sources[0];
    assert_eq!(s.import, Etape::Fait);
    assert_eq!(s.proxy, Etape::Fait, "{s:#?}");
    assert_eq!(s.transcription, Etape::Fait, "{s:#?}");
    assert_eq!(s.infos.as_ref().unwrap().hauteur, Some(720));

    // le disque est cohérent
    assert!(c.projet.join("sources/clip.mp4").is_file());
    assert!(proxy::est_a_jour(&c.projet, "clip.mp4"));
    let t = MoteurSources::transcription_lire(&c.projet, "sources/clip.mp4").unwrap();
    assert!(!t.mots.is_empty());

    // l'état relu depuis le disque est le même, et l'index trouve les mots du faux moteur
    let relu = c.moteur.etat(CLE, &c.projet);
    assert_eq!(relu.sources.len(), 1);
    assert_eq!(relu.sources[0].proxy, Etape::Fait);
    assert_eq!(relu.sources[0].transcription, Etape::Fait);
    let passages = c.moteur.chercher_passages("m1", 5).unwrap();
    assert_eq!(passages.len(), 1, "{passages:?}");
    assert_eq!(passages[0].source, "clip.mp4");
}

#[test]
fn video_legere_sans_proxy_et_fichier_depose_a_la_main() {
    if !ffmpeg_present() {
        return;
    }
    let c = cadre();
    // déposée directement dans sources/ (comme dans le Finder) : le premier état la prend en charge
    fs::create_dir_all(c.projet.join("sources")).unwrap();
    faire_video(&c.projet.join("sources/leger.mp4"), "libx264");
    fs::write(c.projet.join("sources/notes.txt"), "pas un média").unwrap();
    let premier = c.moteur.etat(CLE, &c.projet);
    assert_eq!(premier.sources.len(), 2);
    let etat = attendre(&c.rx, |e| {
        e.sources
            .iter()
            .all(|s| fini(&s.proxy) && fini(&s.transcription))
            && e.sources.iter().any(|s| s.infos.is_some())
    });
    let leger = etat
        .sources
        .iter()
        .find(|s| s.chemin == "sources/leger.mp4")
        .unwrap();
    assert_eq!(leger.proxy, Etape::Inutile);
    assert_eq!(leger.transcription, Etape::Fait);
    let notes = etat
        .sources
        .iter()
        .find(|s| s.chemin == "sources/notes.txt")
        .unwrap();
    assert_eq!(notes.proxy, Etape::Inutile);
    assert_eq!(notes.transcription, Etape::Inutile);
    assert!(!c.projet.join("proxys").exists());
}

#[test]
fn annulation_d_un_import() {
    let c = cadre();
    let gros = c.tmp.path().join("gros.bin");
    fs::write(&gros, vec![0u8; 120 * 1024 * 1024]).unwrap();
    c.moteur
        .importer(CLE, &c.projet, &[gros.to_string_lossy().into_owned()])
        .unwrap();
    c.moteur.annuler(CLE, "sources/.gros.bin.partiel").unwrap();
    // tout redevient vide : ni entrée, ni fichier, ni partiel
    attendre(&c.rx, |e| e.sources.is_empty());
    std::thread::sleep(Duration::from_millis(500));
    let restes: Vec<_> = fs::read_dir(c.projet.join("sources"))
        .map(|d| d.flatten().map(|e| e.file_name()).collect())
        .unwrap_or_default();
    assert!(restes.is_empty(), "restes : {restes:?}");
    assert!(c.moteur.etat(CLE, &c.projet).sources.is_empty());
    assert!(c.moteur.annuler(CLE, "sources/inconnu.mp4").is_err());
}

#[test]
fn chemins_refuses() {
    let c = cadre();
    assert!(c.moteur.annuler(CLE, "../x").is_err());
    assert!(c.moteur.importer(CLE, &c.projet, &[]).is_err());
    assert!(MoteurSources::transcription_lire(&c.projet, "sources/../projet.json").is_err());
    assert!(MoteurSources::transcription_lire(&c.projet, "sources/absent.mp4").is_err());
}
