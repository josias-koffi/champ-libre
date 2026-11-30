//! Tests du rendu avec un faux `hyperframes` (Node) : aucun vrai rendu, aucun réseau.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use champ_core::projet::{self, Format, Projet};
use champ_core::versions;
use champ_render::hyperframes::CommandeHyperframes;
use champ_render::rendu::{
    estimer, rendre, Annulation, DemandeRendu, ErreurRendu, EtapeRendu, GenreRendu,
    ProgressionRendu, Qualite, ResultatRendu,
};

const DELAI: Duration = Duration::from_secs(60);

fn faux(env: &[(&str, &str)]) -> CommandeHyperframes {
    CommandeHyperframes {
        programme: PathBuf::from("node"),
        args: vec![concat!(env!("CARGO_MANIFEST_DIR"), "/tests/faux-hyperframes.mjs").to_string()],
        env: env
            .iter()
            .map(|(k, v)| ((*k).to_string(), (*v).to_string()))
            .collect(),
    }
}

/// Projet avec `projet.json` et une composition par fichier donné (chemins relatifs à `scenes/`).
fn projet_avec(formats: Vec<Format>, scenes: &[&str]) -> tempfile::TempDir {
    let t = tempfile::tempdir().unwrap();
    let mut p = Projet::nouveau("essai");
    p.formats = formats;
    projet::ecrire(t.path(), &p).unwrap();
    for s in scenes {
        let chemin = t.path().join("scenes").join(s);
        fs::create_dir_all(chemin.parent().unwrap()).unwrap();
        fs::write(chemin, "<html></html>").unwrap();
    }
    t
}

fn demande(genre: GenreRendu, formats: Vec<Format>) -> DemandeRendu {
    DemandeRendu {
        genre,
        formats,
        qualite: Qualite::Hd1080,
        note: None,
        sous_titres: None,
        clips: Vec::new(),
        transcription: false,
        image: false,
        carrousel: false,
    }
}

fn collecteur() -> (
    Arc<Mutex<Vec<ProgressionRendu>>>,
    impl Fn(ProgressionRendu) + Send + Sync + 'static,
) {
    let v = Arc::new(Mutex::new(Vec::new()));
    let v2 = v.clone();
    (v, move |p| v2.lock().unwrap().push(p))
}

fn journal(chemin: &Path) -> Vec<serde_json::Value> {
    fs::read_to_string(chemin)
        .unwrap_or_default()
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect()
}

fn fichiers_partiels(racine: &Path) -> Vec<PathBuf> {
    let mut trouves = Vec::new();
    let mut pile = vec![racine.to_path_buf()];
    while let Some(d) = pile.pop() {
        for e in fs::read_dir(&d).into_iter().flatten().flatten() {
            let c = e.path();
            if c.is_dir() {
                pile.push(c);
            } else if c.to_string_lossy().contains(".partiel") {
                trouves.push(c);
            }
        }
    }
    trouves
}

#[cfg(unix)]
fn vivant(pid: u32) -> bool {
    std::process::Command::new("kill")
        .args(["-0", &pid.to_string()])
        .stderr(std::process::Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

#[tokio::test(flavor = "multi_thread")]
async fn essai_d_un_format() {
    let t = projet_avec(vec![Format::Paysage], &["index.html"]);
    let jr = t.path().join("journal.jsonl");
    let cmd = faux(&[("FAUX_HF_JOURNAL", jr.to_str().unwrap())]);
    let (_, prog) = collecteur();
    let r = tokio::time::timeout(
        DELAI,
        rendre(
            &cmd,
            t.path(),
            demande(GenreRendu::Essai { secondes: 10 }, vec![Format::Paysage]),
            prog,
            Annulation::new(),
        ),
    )
    .await
    .unwrap()
    .unwrap();
    let ResultatRendu::Essai { fichiers } = r else {
        panic!("un essai était attendu")
    };
    assert_eq!(fichiers.len(), 1);
    assert!(
        fichiers[0].starts_with("rendus/essais/") && fichiers[0].ends_with("-16x9.mp4"),
        "{fichiers:?}"
    );
    assert!(t.path().join(&fichiers[0]).is_file());
    let j = journal(&jr);
    assert_eq!(j.len(), 1);
    assert_eq!(j[0]["--start"], "0");
    assert_eq!(j[0]["--end"], "10");
    assert_eq!(j[0]["--quality"], "draft");
    assert_eq!(
        j[0]["--composition"], "scenes/index.html",
        "format principal : scenes/index.html"
    );
    // Ce n'est pas une version.
    assert!(versions::lister(t.path()).unwrap().is_empty());
    assert!(fichiers_partiels(t.path()).is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn rendu_complet_de_deux_formats() {
    let t = projet_avec(
        vec![Format::Paysage, Format::Vertical],
        &["16x9/index.html", "9x16/index.html"],
    );
    let (vus, prog) = collecteur();
    let mut d = demande(GenreRendu::Complet, vec![Format::Paysage, Format::Vertical]);
    d.note = Some("première".into());
    let r = tokio::time::timeout(
        DELAI,
        rendre(&faux(&[]), t.path(), d, prog, Annulation::new()),
    )
    .await
    .unwrap()
    .unwrap();
    let ResultatRendu::Version(v) = r else {
        panic!("une version était attendue")
    };
    assert_eq!(v.numero, 1);
    assert_eq!(v.note.as_deref(), Some("première"));
    assert_eq!(v.fichiers.len(), 2);
    for (f, nom) in [
        (Format::Paysage, "16x9.mp4"),
        (Format::Vertical, "9x16.mp4"),
    ] {
        assert!(v
            .fichiers
            .iter()
            .any(|x| x.format == f && x.fichier == nom && x.taille.unwrap_or(0) > 0));
        assert!(t.path().join("rendus/v1").join(nom).is_file());
    }
    assert!(
        t.path().join("rendus/v1/scenes/16x9/index.html").is_file(),
        "scenes/ copié"
    );
    assert_eq!(versions::lister(t.path()).unwrap()[0].fichiers.len(), 2);
    assert!(fichiers_partiels(t.path()).is_empty());

    // Progression : croissante par format, terminée par Fini.
    let vus = vus.lock().unwrap();
    for f in [Format::Paysage, Format::Vertical] {
        let du_format: Vec<_> = vus.iter().filter(|p| p.format == f).collect();
        assert_eq!(du_format.first().unwrap().etape, EtapeRendu::Preparation);
        assert_eq!(du_format.last().unwrap().etape, EtapeRendu::Fini);
        assert_eq!(du_format.last().unwrap().fraction, Some(1.0));
        let fractions: Vec<f32> = du_format.iter().filter_map(|p| p.fraction).collect();
        assert!(fractions.windows(2).all(|w| w[0] <= w[1]), "{fractions:?}");
        assert!(du_format.iter().any(|p| p.etape == EtapeRendu::Capture));
        assert!(du_format.iter().any(|p| p.etape == EtapeRendu::Encodage));
    }
    // L'un après l'autre : tout le 16:9 avant le 9:16.
    let dernier_paysage = vus
        .iter()
        .rposition(|p| p.format == Format::Paysage)
        .unwrap();
    let premier_vertical = vus
        .iter()
        .position(|p| p.format == Format::Vertical)
        .unwrap();
    assert!(dernier_paysage < premier_vertical);
}

#[tokio::test(flavor = "multi_thread")]
async fn composition_manquante_avant_tout_lancement() {
    let t = projet_avec(
        vec![Format::Paysage, Format::Vertical],
        &["16x9/index.html"],
    );
    let jr = t.path().join("journal.jsonl");
    let cmd = faux(&[("FAUX_HF_JOURNAL", jr.to_str().unwrap())]);
    let (_, prog) = collecteur();
    let d = demande(GenreRendu::Complet, vec![Format::Paysage, Format::Vertical]);
    let e = rendre(&cmd, t.path(), d, prog, Annulation::new())
        .await
        .unwrap_err();
    match &e {
        ErreurRendu::CompositionAbsente { format, cherche } => {
            assert_eq!(*format, Format::Vertical);
            assert!(cherche[0].contains("scenes/9x16/index.html"));
        }
        autre => panic!("{autre:?}"),
    }
    assert!(e.to_string().contains("9:16"), "{e}");
    assert!(!jr.exists(), "rien n'a été lancé");
    assert!(!t.path().join("rendus").exists(), "aucune version réservée");
}

#[tokio::test(flavor = "multi_thread")]
async fn echec_de_la_cli() {
    let t = projet_avec(vec![Format::Paysage], &["index.html"]);
    let (vus, prog) = collecteur();
    let d = demande(GenreRendu::Complet, vec![Format::Paysage]);
    let e = tokio::time::timeout(
        DELAI,
        rendre(
            &faux(&[("FAUX_HF", "echec")]),
            t.path(),
            d,
            prog,
            Annulation::new(),
        ),
    )
    .await
    .unwrap()
    .unwrap_err();
    let ErreurRendu::Echec {
        format,
        code,
        sortie,
        version,
    } = e
    else {
        panic!("{e:?}")
    };
    assert_eq!(format, Format::Paysage);
    assert_eq!(code, Some(1));
    assert!(sortie.contains("Chrome crashed"), "{sortie}");
    assert!(version.is_none());
    assert!(!t.path().join("rendus/v1").exists(), "pas de version vide");
    assert!(fichiers_partiels(t.path()).is_empty());
    assert_eq!(vus.lock().unwrap().last().unwrap().etape, EtapeRendu::Echec);
}

#[tokio::test(flavor = "multi_thread")]
async fn programme_introuvable() {
    let t = projet_avec(vec![Format::Paysage], &["index.html"]);
    let cmd = CommandeHyperframes {
        programme: PathBuf::from("programme-qui-n-existe-pas"),
        args: vec![],
        env: vec![],
    };
    let (_, prog) = collecteur();
    let d = demande(GenreRendu::Essai { secondes: 10 }, vec![Format::Paysage]);
    let e = rendre(&cmd, t.path(), d, prog, Annulation::new())
        .await
        .unwrap_err();
    assert!(matches!(e, ErreurRendu::Lancement { .. }), "{e:?}");
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn annulation_au_milieu_du_second_format() {
    let t = projet_avec(
        vec![Format::Paysage, Format::Vertical],
        &["16x9/index.html", "9x16/index.html"],
    );
    let pid = t.path().join("pid.txt");
    let cmd = faux(&[
        ("FAUX_HF", "lent"),
        ("FAUX_HF_LENT_SUR", "9x16"),
        ("FAUX_HF_PID", pid.to_str().unwrap()),
    ]);
    let annulation = Annulation::new();
    let (_, prog) = collecteur();
    let d = demande(GenreRendu::Complet, vec![Format::Paysage, Format::Vertical]);
    let racine = t.path().to_path_buf();
    let a2 = annulation.clone();
    let tache = tokio::spawn(async move { rendre(&cmd, &racine, d, prog, a2).await });

    tokio::time::timeout(DELAI, async {
        while !pid.exists() || fs::read_to_string(&pid).unwrap_or_default().is_empty() {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .unwrap();
    let petit: u32 = fs::read_to_string(&pid).unwrap().trim().parse().unwrap();
    assert!(vivant(petit));
    tokio::time::sleep(Duration::from_millis(300)).await; // le partiel du 9:16 est écrit
    annulation.annuler();

    let e = tokio::time::timeout(DELAI, tache)
        .await
        .unwrap()
        .unwrap()
        .unwrap_err();
    let ErreurRendu::Annule { version } = e else {
        panic!("{e:?}")
    };
    let v = version.expect("le 16:9 fini est gardé");
    assert_eq!(v.numero, 1);
    assert_eq!(v.fichiers.len(), 1);
    assert_eq!(v.fichiers[0].fichier, "16x9.mp4");
    assert!(t.path().join("rendus/v1/16x9.mp4").is_file());
    assert!(!t.path().join("rendus/v1/9x16.mp4").exists());
    assert!(fichiers_partiels(t.path()).is_empty(), "partiel supprimé");
    assert_eq!(versions::lister(t.path()).unwrap()[0].fichiers.len(), 1);
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(!vivant(petit), "le petit-enfant (Chrome) est mort");
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn annulation_du_premier_format_retire_la_version() {
    let t = projet_avec(vec![Format::Paysage], &["index.html"]);
    let pid = t.path().join("pid.txt");
    let cmd = faux(&[("FAUX_HF", "lent"), ("FAUX_HF_PID", pid.to_str().unwrap())]);
    let annulation = Annulation::new();
    let (_, prog) = collecteur();
    let d = demande(GenreRendu::Complet, vec![Format::Paysage]);
    let racine = t.path().to_path_buf();
    let a2 = annulation.clone();
    let tache = tokio::spawn(async move { rendre(&cmd, &racine, d, prog, a2).await });
    tokio::time::timeout(DELAI, async {
        while fs::read_to_string(&pid).unwrap_or_default().is_empty() {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .unwrap();
    let petit: u32 = fs::read_to_string(&pid).unwrap().trim().parse().unwrap();
    tokio::time::sleep(Duration::from_millis(300)).await;
    annulation.annuler();
    let e = tokio::time::timeout(DELAI, tache)
        .await
        .unwrap()
        .unwrap()
        .unwrap_err();
    assert!(matches!(e, ErreurRendu::Annule { version: None }), "{e:?}");
    assert!(!t.path().join("rendus/v1").exists(), "pas de version vide");
    assert!(fichiers_partiels(t.path()).is_empty());
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(!vivant(petit));
}

#[tokio::test(flavor = "multi_thread")]
async fn deux_rendus_complets_font_v1_puis_v2() {
    let t = projet_avec(vec![Format::Paysage], &["index.html"]);
    for attendu in [1, 2] {
        let (_, prog) = collecteur();
        let d = demande(GenreRendu::Complet, vec![Format::Paysage]);
        let r = tokio::time::timeout(
            DELAI,
            rendre(&faux(&[]), t.path(), d, prog, Annulation::new()),
        )
        .await
        .unwrap()
        .unwrap();
        let ResultatRendu::Version(v) = r else {
            panic!()
        };
        assert_eq!(v.numero, attendu);
    }
    assert!(t.path().join("rendus/v1/16x9.mp4").is_file());
    assert!(t.path().join("rendus/v2/16x9.mp4").is_file());
    assert_eq!(versions::lister(t.path()).unwrap().len(), 2);
}

#[tokio::test(flavor = "multi_thread")]
async fn quatre_k_refuse_pour_le_4_5_et_aucun_format() {
    let t = projet_avec(vec![Format::Portrait], &["index.html"]);
    let (_, prog) = collecteur();
    let mut d = demande(GenreRendu::Complet, vec![Format::Portrait]);
    d.qualite = Qualite::Uhd4k;
    let e = rendre(&faux(&[]), t.path(), d, prog, Annulation::new())
        .await
        .unwrap_err();
    assert!(matches!(
        e,
        ErreurRendu::QualiteIndisponible {
            format: Format::Portrait
        }
    ));
    let (_, prog) = collecteur();
    let d = demande(GenreRendu::Complet, vec![]);
    let e = rendre(&faux(&[]), t.path(), d, prog, Annulation::new())
        .await
        .unwrap_err();
    assert!(matches!(e, ErreurRendu::AucunFormat));
}

#[test]
fn estimation() {
    let d = |genre, qualite, n| DemandeRendu {
        genre,
        formats: vec![Format::Paysage; n],
        qualite,
        note: None,
        sous_titres: None,
        clips: Vec::new(),
        transcription: false,
        image: false,
        carrousel: false,
    };
    // Essai : 15 s de mise en route + 10 s × 0,5.
    assert_eq!(
        estimer(
            &d(GenreRendu::Essai { secondes: 10 }, Qualite::Uhd4k, 1),
            120.0
        ),
        Duration::from_secs(20)
    );
    // Film plus court que l'essai.
    assert_eq!(
        estimer(
            &d(GenreRendu::Essai { secondes: 10 }, Qualite::Brouillon, 1),
            4.0
        ),
        Duration::from_secs(17)
    );
    // Complet : (15 + 60 × 1,5) × 2 formats.
    assert_eq!(
        estimer(&d(GenreRendu::Complet, Qualite::Hd1080, 2), 60.0),
        Duration::from_secs(210)
    );
}
