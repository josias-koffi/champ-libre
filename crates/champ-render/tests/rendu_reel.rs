//! Rendu réel de bout en bout : vrai pack (Node, FFmpeg, Chrome), vraie CLI HyperFrames, vrai réseau.
//!
//! Ignoré par défaut (télécharge environ 300 Mo la première fois). Pour le lancer :
//!
//! ```text
//! CHAMP_DONNEES_TEST=/chemin/donnees-test \
//!   cargo test -p champ-render --test rendu_reel -- --ignored --nocapture
//! ```
//!
//! `CHAMP_DONNEES_TEST` : dossier de données réutilisé d'une fois sur l'autre (pack et HyperFrames
//! y restent installés). Sans elle, un dossier temporaire est téléchargé puis jeté.
//! Le projet de départ est `tests/exemple/` (deux formats, 2 secondes).

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Mutex};

use champ_core::projet::Format;
use champ_core::versions;
use champ_render::hyperframes;
use champ_render::pack::{self, Annulation, Composant, RechercheSysteme};
use champ_render::rendu::{
    rendre, DemandeRendu, EtapeRendu, GenreRendu, ProgressionRendu, Qualite, ResultatRendu,
};

/// Durée de la composition d'exemple, en secondes.
const DUREE_EXEMPLE: f64 = 2.0;

fn copier(src: &Path, dst: &Path) {
    fs::create_dir_all(dst).unwrap();
    for e in fs::read_dir(src).unwrap().flatten() {
        let cible = dst.join(e.file_name());
        if e.path().is_dir() {
            copier(&e.path(), &cible);
        } else {
            fs::copy(e.path(), cible).unwrap();
        }
    }
}

/// Largeur, hauteur et durée d'un mp4, lues avec le `ffprobe` du pack.
fn sonder(ffprobe: &Path, fichier: &Path) -> (u64, u64, f64) {
    let sortie = Command::new(ffprobe)
        .args([
            "-v",
            "error",
            "-select_streams",
            "v:0",
            "-show_entries",
            "stream=width,height:format=duration",
            "-of",
            "json",
        ])
        .arg(fichier)
        .output()
        .expect("ffprobe se lance");
    assert!(sortie.status.success(), "ffprobe a échoué sur {fichier:?}");
    let v: serde_json::Value = serde_json::from_slice(&sortie.stdout).unwrap();
    let flux = &v["streams"][0];
    let duree: f64 = v["format"]["duration"].as_str().unwrap().parse().unwrap();
    (
        flux["width"].as_u64().unwrap(),
        flux["height"].as_u64().unwrap(),
        duree,
    )
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "télécharge le pack (~300 Mo) et HyperFrames, puis fait de vrais rendus"]
async fn rendu_reel_de_l_exemple() {
    // Dossier de données : celui qu'on nous donne, sinon un dossier jetable.
    let jetable;
    let donnees: PathBuf = match std::env::var_os("CHAMP_DONNEES_TEST") {
        Some(d) if !d.is_empty() => {
            let d = PathBuf::from(d);
            fs::create_dir_all(&d).unwrap();
            d
        }
        _ => {
            jetable = tempfile::tempdir().unwrap();
            jetable.path().to_path_buf()
        }
    };

    // Rien de l'ordinateur : seuls les exécutables du pack comptent.
    let aucun = RechercheSysteme {
        path: vec![],
        supplementaires: vec![],
        chrome_complets: vec![],
    };
    for c in Composant::TOUS {
        pack::installer(c, &donnees, |_| {}, Annulation::new())
            .await
            .unwrap_or_else(|e| panic!("pack {c:?} : {e}"));
    }
    let chemins = pack::chemins(&donnees, &aucun);
    let ffprobe = chemins.ffprobe.clone().expect("ffprobe du pack");
    for (nom, c) in [
        ("node", &chemins.node),
        ("npm", &chemins.npm),
        ("ffmpeg", &chemins.ffmpeg),
        ("chrome", &chemins.chrome),
    ] {
        assert!(
            c.as_ref().is_some_and(|p| p.starts_with(&donnees)),
            "{nom} doit venir du pack"
        );
    }

    if !hyperframes::installe(&donnees) {
        let (d, c) = (donnees.clone(), chemins.clone());
        tokio::task::spawn_blocking(move || hyperframes::installer(&d, &c))
            .await
            .unwrap()
            .expect("installation de HyperFrames");
    }
    let cmd = hyperframes::commande(&donnees, &chemins).unwrap();

    // Projet de travail : copie de l'exemple.
    let projet = tempfile::tempdir().unwrap();
    copier(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/exemple"),
        projet.path(),
    );

    let events: Arc<Mutex<Vec<ProgressionRendu>>> = Arc::default();
    let rapport = |e: Arc<Mutex<Vec<ProgressionRendu>>>| move |p| e.lock().unwrap().push(p);

    // 1. Essai de 1 s en 16:9.
    let r = rendre(
        &cmd,
        projet.path(),
        DemandeRendu {
            genre: GenreRendu::Essai { secondes: 1 },
            formats: vec![Format::Paysage],
            qualite: Qualite::Brouillon,
            note: None,
        },
        rapport(events.clone()),
        Annulation::new(),
    )
    .await
    .expect("essai");
    let ResultatRendu::Essai { fichiers } = r else {
        panic!("un essai attendu");
    };
    assert_eq!(fichiers.len(), 1);
    let essai = projet.path().join(&fichiers[0]);
    let (l, h, d) = sonder(&ffprobe, &essai);
    println!("essai {} : {l}x{h}, {d:.3} s", fichiers[0]);
    assert_eq!((l, h), (1920, 1080));
    assert!((0.8..=1.3).contains(&d), "essai de 1 s, durée {d}");
    assert!(events
        .lock()
        .unwrap()
        .iter()
        .any(|p| p.etape == EtapeRendu::Fini));

    // 2. Rendu complet des deux formats (brouillon : plus rapide, même taille d'image).
    let r = rendre(
        &cmd,
        projet.path(),
        DemandeRendu {
            genre: GenreRendu::Complet,
            formats: vec![Format::Paysage, Format::Vertical],
            qualite: Qualite::Brouillon,
            note: Some("test réel".into()),
        },
        rapport(events.clone()),
        Annulation::new(),
    )
    .await
    .expect("rendu complet");
    let ResultatRendu::Version(v) = r else {
        panic!("une version attendue");
    };
    assert_eq!(v.numero, 1);
    for (fichier, attendu) in [("16x9.mp4", (1920, 1080)), ("9x16.mp4", (1080, 1920))] {
        let chemin = projet.path().join("rendus/v1").join(fichier);
        assert!(chemin.is_file(), "{fichier} manquant");
        let (l, h, d) = sonder(&ffprobe, &chemin);
        println!("v1/{fichier} : {l}x{h}, {d:.3} s");
        assert_eq!((l, h), attendu, "taille de {fichier}");
        assert!(
            (DUREE_EXEMPLE - 0.3..=DUREE_EXEMPLE + 0.3).contains(&d),
            "{fichier} : durée {d}, attendu ≈ {DUREE_EXEMPLE}"
        );
    }

    // 3. `version.json` liste les deux fichiers, et la copie de `scenes/` est là.
    let lues = versions::lister(projet.path()).unwrap();
    assert_eq!(lues.len(), 1);
    let noms: Vec<&str> = lues[0]
        .fichiers
        .iter()
        .map(|f| f.fichier.as_str())
        .collect();
    assert_eq!(noms, ["16x9.mp4", "9x16.mp4"]);
    assert!(lues[0].fichiers.iter().all(|f| f.taille.unwrap_or(0) > 0));
    let brut = fs::read_to_string(projet.path().join("rendus/v1/version.json")).unwrap();
    assert!(
        brut.contains("16x9.mp4") && brut.contains("9x16.mp4"),
        "{brut}"
    );
    assert!(projet
        .path()
        .join("rendus/v1/scenes/16x9/index.html")
        .is_file());

    // Aucun fichier provisoire ne traîne.
    assert!(!projet.path().join("rendus/v1/.16x9.partiel.mp4").exists());
    println!("progression : {} événements", events.lock().unwrap().len());
}
