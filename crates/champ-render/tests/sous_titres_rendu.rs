//! Rendu complet avec sous-titres, clips et transcription : faux `hyperframes` (il copie un vrai mp4
//! généré ici), mais vrai FFmpeg pour la gravure. Les tests sortent sans rien vérifier si l'ordinateur n'a
//! pas de FFmpeg avec libass (la CI Linux et le pack en ont un).

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use champ_core::projet::{self, Format, Projet};
use champ_render::gravure::verifier_libass;
use champ_render::hyperframes::CommandeHyperframes;
use champ_render::rendu::{
    estimer, lister_clips, rendre, Annulation, DemandeRendu, ErreurRendu, GenreRendu,
    ModeSousTitres, Qualite, ResultatRendu,
};

fn faux(video: &Path) -> CommandeHyperframes {
    CommandeHyperframes {
        programme: PathBuf::from("node"),
        args: vec![concat!(env!("CARGO_MANIFEST_DIR"), "/tests/faux-hyperframes.mjs").to_string()],
        env: vec![("FAUX_HF_VIDEO".into(), video.display().to_string())],
    }
}

/// Un mp4 de 4 s (640x360, avec un son), ou `None` sans FFmpeg complet.
async fn video_de_test(dossier: &Path) -> Option<PathBuf> {
    verifier_libass(Path::new("ffmpeg")).await.ok()?;
    let f = dossier.join("source.mp4");
    let ok = Command::new("ffmpeg")
        .args([
            "-v",
            "error",
            "-y",
            "-f",
            "lavfi",
            "-i",
            "testsrc2=size=640x360:rate=25",
        ])
        .args(["-f", "lavfi", "-i", "sine=frequency=440", "-t", "4"])
        .args([
            "-c:v",
            "libx264",
            "-pix_fmt",
            "yuv420p",
            "-c:a",
            "aac",
            "-shortest",
        ])
        .arg(&f)
        .status()
        .ok()?
        .success();
    ok.then_some(f)
}

fn ecrire(racine: &Path, rel: &str, contenu: &str) {
    let p = racine.join(rel);
    fs::create_dir_all(p.parent().unwrap()).unwrap();
    fs::write(p, contenu).unwrap();
}

const TRANSCRIPTION: &str = r#"{"langue":"fr","modele":"x","duree_s":4.0,"mots":[
 {"texte":"Bonjour","debut_s":0.2,"fin_s":0.6,"proba":1},
 {"texte":"tout","debut_s":0.6,"fin_s":0.9,"proba":1},
 {"texte":"le","debut_s":0.9,"fin_s":1.1,"proba":1},
 {"texte":"monde.","debut_s":1.1,"fin_s":1.6,"proba":1},
 {"texte":"Merci","debut_s":2.0,"fin_s":2.4,"proba":1},
 {"texte":"d'être","debut_s":2.4,"fin_s":2.8,"proba":1},
 {"texte":"là.","debut_s":2.8,"fin_s":3.4,"proba":1}]}"#;

/// Projet avec une source transcrite, une composition 16:9 et un clip vertical.
fn projet_de_test(source_mp4: &Path) -> tempfile::TempDir {
    let t = tempfile::tempdir().unwrap();
    let mut p = Projet::nouveau("sous-titres");
    p.formats = vec![Format::Paysage];
    projet::ecrire(t.path(), &p).unwrap();
    fs::create_dir_all(t.path().join("sources")).unwrap();
    fs::copy(source_mp4, t.path().join("sources/entretien.mp4")).unwrap();
    ecrire(t.path(), "transcriptions/entretien.mp4.json", TRANSCRIPTION);
    ecrire(
        t.path(),
        "scenes/16x9/index.html",
        r#"<div id="root" data-width="1920" data-height="1080" data-duration="4">
  <video src="../../sources/entretien.mp4" data-start="0" data-duration="4"></video></div>"#,
    );
    ecrire(
        t.path(),
        "scenes/clips/teaser/index.html",
        r#"<div id="root" data-width="1080" data-height="1920" data-duration="2">
  <video src="../../../sources/entretien.mp4" data-start="0" data-media-start="2" data-duration="2"></video></div>"#,
    );
    t
}

fn demande(mode: Option<ModeSousTitres>, clips: &[&str], transcription: bool) -> DemandeRendu {
    DemandeRendu {
        genre: GenreRendu::Complet,
        formats: vec![Format::Paysage],
        qualite: Qualite::Brouillon,
        note: None,
        sous_titres: mode,
        clips: clips.iter().map(|c| (*c).to_string()).collect(),
        transcription,
        image: false,
        carrousel: false,
    }
}

fn image_a(fichier: &Path, t: &str) -> String {
    let s = Command::new("ffmpeg")
        .args(["-v", "error", "-ss", t, "-i"])
        .arg(fichier)
        .args(["-frames:v", "1", "-f", "md5", "-"])
        .output()
        .unwrap();
    String::from_utf8_lossy(&s.stdout).into_owned()
}

fn duree(fichier: &Path) -> f64 {
    let s = Command::new("ffprobe")
        .args([
            "-v",
            "error",
            "-show_entries",
            "format=duration",
            "-of",
            "csv=p=0",
        ])
        .arg(fichier)
        .output()
        .unwrap();
    String::from_utf8_lossy(&s.stdout).trim().parse().unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn les_deux_avec_un_clip_et_la_transcription() {
    let hors = tempfile::tempdir().unwrap();
    let Some(video) = video_de_test(hors.path()).await else {
        eprintln!("FFmpeg avec libass absent : test ignoré");
        return;
    };
    let t = projet_de_test(&video);
    let r = rendre(
        &faux(&video),
        t.path(),
        demande(Some(ModeSousTitres::LesDeux), &["teaser"], true),
        |_| {},
        Annulation::new(),
    )
    .await
    .unwrap();
    let ResultatRendu::Version(v) = r else {
        panic!()
    };
    let dv = t.path().join("rendus/v1");
    assert!(v.avertissements.is_empty(), "{:?}", v.avertissements);

    // Fichiers : un format et un clip.
    let noms: Vec<&str> = v.fichiers.iter().map(|f| f.fichier.as_str()).collect();
    assert_eq!(noms, ["16x9.mp4", "clips/teaser.mp4"]);
    assert_eq!(
        v.fichiers[1].format,
        Format::Vertical,
        "format lu dans la composition"
    );
    // Annexes : .srt à côté des mp4, transcription jointe.
    for a in [
        "16x9.srt",
        "clips/teaser.srt",
        "transcriptions/entretien.mp4.json",
        "transcriptions/entretien.mp4.txt",
    ] {
        assert!(
            v.annexes.iter().any(|x| x == a),
            "annexe {a} : {:?}",
            v.annexes
        );
        assert!(dv.join(a).is_file(), "{a} manquant");
    }
    let srt = fs::read_to_string(dv.join("16x9.srt")).unwrap();
    assert!(srt.contains("Bonjour tout le monde."), "{srt}");
    // Le clip reprend la source à partir de 2 s : « Merci d'être là. » démarre à 0 s.
    let srt_clip = fs::read_to_string(dv.join("clips/teaser.srt")).unwrap();
    assert!(srt_clip.starts_with("1\n00:00:00,000 --> "), "{srt_clip}");
    assert!(srt_clip.contains("Merci d'être là."), "{srt_clip}");
    assert!(!srt_clip.contains("Bonjour"), "{srt_clip}");
    let txt = fs::read_to_string(dv.join("transcriptions/entretien.mp4.txt")).unwrap();
    assert!(txt.starts_with("[00:00] Bonjour tout le monde."), "{txt}");

    // Gravure : lisible, même durée, image différente de la source là où un sous-titre s'affiche, audio gardé.
    for f in ["16x9.mp4", "clips/teaser.mp4"] {
        let mp4 = dv.join(f);
        assert!((duree(&mp4) - duree(&video)).abs() < 0.2, "{f}");
        let flux = Command::new("ffprobe")
            .args([
                "-v",
                "error",
                "-show_entries",
                "stream=codec_name",
                "-of",
                "csv=p=0",
            ])
            .arg(&mp4)
            .output()
            .unwrap();
        let flux = String::from_utf8_lossy(&flux.stdout).into_owned();
        assert!(
            flux.contains("h264") && flux.contains("aac"),
            "{f} : {flux}"
        );
    }
    assert_ne!(
        image_a(&dv.join("16x9.mp4"), "1"),
        image_a(&video, "1"),
        "sous-titre gravé"
    );
    // Rien de provisoire ne traîne.
    let cache: Vec<_> = walk(&dv)
        .into_iter()
        .filter(|p| {
            p.to_string_lossy().contains(".grave") || p.to_string_lossy().contains(".partiel")
        })
        .collect();
    assert!(cache.is_empty(), "{cache:?}");
    // version.json garde tout, lisible par l'ancien format.
    let brut: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(dv.join("version.json")).unwrap()).unwrap();
    assert_eq!(brut["fichiers"].as_array().unwrap().len(), 2);
    assert!(brut["annexes"].as_array().unwrap().len() == 4);
}

fn walk(d: &Path) -> Vec<PathBuf> {
    let mut v = Vec::new();
    for e in fs::read_dir(d).unwrap().flatten() {
        if e.path().is_dir() {
            v.extend(walk(&e.path()));
        } else {
            v.push(e.path());
        }
    }
    v
}

#[tokio::test(flavor = "multi_thread")]
async fn fichier_seul_ne_touche_pas_au_mp4() {
    let hors = tempfile::tempdir().unwrap();
    let Some(video) = video_de_test(hors.path()).await else {
        return;
    };
    let t = projet_de_test(&video);
    let r = rendre(
        &faux(&video),
        t.path(),
        demande(Some(ModeSousTitres::Fichier), &[], false),
        |_| {},
        Annulation::new(),
    )
    .await
    .unwrap();
    let ResultatRendu::Version(v) = r else {
        panic!()
    };
    assert_eq!(v.annexes, ["16x9.srt"]);
    assert_eq!(
        fs::read(t.path().join("rendus/v1/16x9.mp4")).unwrap(),
        fs::read(&video).unwrap(),
        "pas de second passage"
    );
    assert!(!t.path().join("rendus/v1/clips").exists());
}

#[tokio::test(flavor = "multi_thread")]
async fn source_non_transcrite_signalee_sans_arreter() {
    let hors = tempfile::tempdir().unwrap();
    let Some(video) = video_de_test(hors.path()).await else {
        return;
    };
    let t = projet_de_test(&video);
    fs::remove_file(t.path().join("transcriptions/entretien.mp4.json")).unwrap();
    let r = rendre(
        &faux(&video),
        t.path(),
        demande(Some(ModeSousTitres::LesDeux), &[], true),
        |_| {},
        Annulation::new(),
    )
    .await
    .unwrap();
    let ResultatRendu::Version(v) = r else {
        panic!()
    };
    assert!(v.annexes.is_empty(), "ni .srt ni gravure : {:?}", v.annexes);
    assert!(v.avertissements.contains(
        &"sous-titres partiels : sources/entretien.mp4 n'est pas transcrite.".to_string()
    ));
    assert!(v
        .avertissements
        .iter()
        .any(|a| a.contains("Pas de transcription à joindre")));
    assert_eq!(
        fs::read(t.path().join("rendus/v1/16x9.mp4")).unwrap(),
        fs::read(&video).unwrap(),
        "rien à graver"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn clip_inconnu_refuse_avant_de_creer_la_version() {
    let t = tempfile::tempdir().unwrap();
    let mut p = Projet::nouveau("x");
    p.formats = vec![Format::Paysage];
    projet::ecrire(t.path(), &p).unwrap();
    ecrire(t.path(), "scenes/16x9/index.html", "<html></html>");
    for nom in ["absent", "../16x9", ".cache"] {
        let e = rendre(
            &faux(Path::new("/nulle/part.mp4")),
            t.path(),
            demande(None, &[nom], false),
            |_| {},
            Annulation::new(),
        )
        .await
        .unwrap_err();
        assert!(matches!(e, ErreurRendu::ClipAbsent { .. }), "{nom} : {e}");
    }
    assert!(!t.path().join("rendus").exists());
}

#[test]
fn liste_des_clips() {
    let t = tempfile::tempdir().unwrap();
    assert!(lister_clips(t.path()).is_empty());
    for c in ["zebre", "alpha", ".cache"] {
        ecrire(
            t.path(),
            &format!("scenes/clips/{c}/index.html"),
            "<html></html>",
        );
    }
    ecrire(t.path(), "scenes/clips/sans-index/notes.txt", "x");
    ecrire(t.path(), "scenes/clips/fichier.html", "x");
    assert_eq!(lister_clips(t.path()), ["alpha", "zebre"]);
}

#[test]
fn estimation_avec_gravure_et_clips() {
    let base = demande(None, &[], false);
    let s = |d: &DemandeRendu| estimer(d, 100.0).as_secs_f64();
    // 15 s + 100 s × 0,5.
    assert!((s(&base) - 65.0).abs() < 1e-9);
    let avec = |mode, clips: &[&str]| demande(mode, clips, false);
    // Gravure : + 0,25 × 100 s. Fichier seul : rien.
    assert!((s(&avec(Some(ModeSousTitres::Incrustes), &[])) - 90.0).abs() < 1e-9);
    assert!((s(&avec(Some(ModeSousTitres::Fichier), &[])) - 65.0).abs() < 1e-9);
    // Un clip : 15 s + 30 % de 65 s - 15 s… = 15 + 0,3 × 50.
    assert!((s(&avec(None, &["a"])) - (65.0 + 15.0 + 15.0)).abs() < 1e-9);
    // L'essai ignore tout cela.
    let mut essai = avec(Some(ModeSousTitres::LesDeux), &["a"]);
    essai.genre = GenreRendu::Essai { secondes: 10 };
    assert!((s(&essai) - 20.0).abs() < 1e-9);
}

/// Pour regarder le rendu à l'œil : `CHAMP_TEST_SORTIE=/dossier cargo test … -- --ignored grave_pour_voir`.
/// Écrit `paysage.mp4` et `vertical.mp4` gravés d'un sous-titre de deux lignes.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "sert à regarder le résultat, écrit dans CHAMP_TEST_SORTIE"]
async fn grave_pour_voir() {
    use champ_core::sous_titres::SousTitre;
    let Some(sortie) = std::env::var_os("CHAMP_TEST_SORTIE").map(PathBuf::from) else {
        return;
    };
    fs::create_dir_all(&sortie).unwrap();
    let st = [SousTitre {
        debut_s: 0.0,
        fin_s: 2.0,
        lignes: vec![
            "Ceci est une première ligne assez longue".into(),
            "et la seconde, pour voir les accents : é à ç.".into(),
        ],
    }];
    for (nom, taille) in [("paysage", "1920x1080"), ("vertical", "1080x1920")] {
        let f = sortie.join(format!("{nom}.mp4"));
        let ok = Command::new("ffmpeg")
            .args(["-v", "error", "-y", "-f", "lavfi", "-i"])
            .arg(format!("testsrc2=size={taille}:rate=25"))
            .args(["-t", "2", "-pix_fmt", "yuv420p"])
            .arg(&f)
            .status()
            .unwrap()
            .success();
        assert!(ok);
        champ_render::gravure::graver(
            Path::new("ffmpeg"),
            Path::new("ffprobe"),
            &f,
            &st,
            Qualite::Hd1080,
            |_| {},
            &Annulation::new(),
        )
        .await
        .unwrap();
    }
}

/// libass doit trouver la police embarquée (sinon il en prend une autre sans rien dire).
#[tokio::test(flavor = "multi_thread")]
async fn libass_trouve_la_police_embarquee() {
    use champ_core::sous_titres::SousTitre;
    if verifier_libass(Path::new("ffmpeg")).await.is_err() {
        return;
    }
    let t = tempfile::tempdir().unwrap();
    fs::create_dir(t.path().join("polices")).unwrap();
    fs::write(
        t.path().join("polices/p.ttf"),
        include_bytes!("../polices/IBMPlexSans-SemiBold.ttf"),
    )
    .unwrap();
    let st = [SousTitre {
        debut_s: 0.0,
        fin_s: 1.0,
        lignes: vec!["Salut".into()],
    }];
    fs::write(
        t.path().join("s.ass"),
        champ_render::gravure::ecrire_ass(&st, 640, 360),
    )
    .unwrap();
    let s = Command::new("ffmpeg")
        .current_dir(t.path())
        .args([
            "-v",
            "verbose",
            "-f",
            "lavfi",
            "-i",
            "color=size=640x360:duration=1",
        ])
        .args(["-vf", "ass=s.ass:fontsdir=polices", "-f", "null", "-"])
        .output()
        .unwrap();
    let log = String::from_utf8_lossy(&s.stderr);
    let choix = log.lines().find(|l| l.contains("fontselect")).unwrap_or("");
    assert!(
        choix.contains("IBMPlexSans-SmBld"),
        "police choisie : {choix}"
    );
}
