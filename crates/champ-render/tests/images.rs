//! Images et carrousels (L7.2) avec un faux `hyperframes snapshot` : aucun navigateur, aucun réseau.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use champ_core::projet::{self, Format, Projet};
use champ_core::versions;
use champ_render::hyperframes::CommandeHyperframes;
use champ_render::rendu::{
    rendre, Annulation, DemandeRendu, ErreurRendu, EtapeRendu, GenreRendu, ProgressionRendu,
    Qualite, ResultatRendu,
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

fn composition(largeur: u32, hauteur: u32, duree: &str) -> String {
    format!(
        "<html><body><div id=\"root\" data-composition-id=\"x\" data-start=\"0\" \
         data-width=\"{largeur}\" data-height=\"{hauteur}\" data-duration=\"{duree}\"></div></body></html>"
    )
}

/// Projet de formats donnés, avec les fichiers donnés (chemin relatif au projet, contenu).
fn projet_avec(formats: Vec<Format>, fichiers: &[(&str, String)]) -> tempfile::TempDir {
    let t = tempfile::tempdir().unwrap();
    let mut p = Projet::nouveau("essai");
    p.formats = formats;
    projet::ecrire(t.path(), &p).unwrap();
    for (chemin, contenu) in fichiers {
        let c = t.path().join(chemin);
        fs::create_dir_all(c.parent().unwrap()).unwrap();
        fs::write(c, contenu).unwrap();
    }
    t
}

fn projet_image(duree: &str) -> tempfile::TempDir {
    projet_avec(
        vec![Format::Carre],
        &[
            ("scenes/image/index.html", composition(1080, 1080, duree)),
            ("sources/logo.png", "logo".into()),
        ],
    )
}

fn projet_carrousel(duree: &str) -> tempfile::TempDir {
    projet_avec(
        vec![Format::Portrait],
        &[
            (
                "scenes/carrousel/index.html",
                composition(1080, 1350, duree),
            ),
            ("sources/logo.png", "logo".into()),
        ],
    )
}

fn demande(formats: Vec<Format>, image: bool, carrousel: bool) -> DemandeRendu {
    DemandeRendu {
        genre: GenreRendu::Complet,
        formats,
        qualite: Qualite::Hd1080,
        note: None,
        sous_titres: None,
        clips: Vec::new(),
        transcription: false,
        image,
        carrousel,
    }
}

type Vus = Arc<Mutex<Vec<ProgressionRendu>>>;

fn collecteur() -> (Vus, impl Fn(ProgressionRendu) + Send + Sync + 'static) {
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

async fn lancer(
    t: &Path,
    env: &[(&str, &str)],
    d: DemandeRendu,
) -> Result<ResultatRendu, ErreurRendu> {
    let (_, prog) = collecteur();
    tokio::time::timeout(DELAI, rendre(&faux(env), t, d, prog, Annulation::new()))
        .await
        .unwrap()
}

fn version(r: Result<ResultatRendu, ErreurRendu>) -> versions::Version {
    match r.expect("le rendu devait réussir") {
        ResultatRendu::Version(v) => v,
        ResultatRendu::Essai { .. } => panic!("une version était attendue"),
    }
}

fn instantanes_vides(t: &Path) {
    let d = t.join(".champ").join("instantanes");
    let restes = fs::read_dir(&d).map_or(0, |l| l.flatten().count());
    assert_eq!(restes, 0, "dossier provisoire supprimé : {d:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn une_image_au_milieu_de_la_premiere_seconde() {
    let t = projet_image("2");
    let jr = t.path().join("journal.jsonl");
    let (vus, prog) = collecteur();
    let r = tokio::time::timeout(
        DELAI,
        rendre(
            &faux(&[("FAUX_HF_JOURNAL", jr.to_str().unwrap())]),
            t.path(),
            demande(vec![], true, false),
            prog,
            Annulation::new(),
        ),
    )
    .await
    .unwrap();
    let v = version(r);
    assert_eq!(v.numero, 1);
    assert_eq!(v.fichiers.len(), 1);
    assert_eq!(v.fichiers[0].fichier, "image.png");
    assert_eq!(v.fichiers[0].format, Format::Carre);
    assert!(v.fichiers[0].taille.unwrap_or(0) > 0);
    assert!(t.path().join("rendus/v1/image.png").is_file());
    assert!(t.path().join("rendus/v1/scenes/image/index.html").is_file());
    assert_eq!(versions::lister(t.path()).unwrap()[0].fichiers.len(), 1);
    instantanes_vides(t.path());

    let j = journal(&jr);
    assert_eq!(j.len(), 1);
    assert_eq!(j[0]["sous"], "snapshot");
    assert_eq!(j[0]["--at"], "0.5");
    assert_eq!(j[0]["--no-end"], true);
    assert_eq!(j[0]["--keep"], true);
    // Dossier provisoire : la composition à la racine, le reste du projet à côté, ni scenes/ ni rendus/.
    let dir = j[0]["dir"].as_str().unwrap();
    assert!(dir.contains(".champ"), "{dir}");
    let contenu: Vec<&str> = j[0]["contenu"]
        .as_array()
        .unwrap()
        .iter()
        .map(|x| x.as_str().unwrap())
        .collect();
    assert!(contenu.contains(&"index.html"), "{contenu:?}");
    assert!(contenu.contains(&"sources"), "{contenu:?}");
    assert!(
        !contenu.contains(&"scenes") && !contenu.contains(&"rendus"),
        "{contenu:?}"
    );
    assert!(j[0]["index"]
        .as_str()
        .unwrap()
        .contains("data-width=\"1080\""));

    let vus = vus.lock().unwrap();
    assert!(vus
        .iter()
        .all(|p| p.clip.as_deref() == Some("piece:image") && p.format == Format::Carre));
    assert_eq!(vus.first().unwrap().etape, EtapeRendu::Preparation);
    assert_eq!(vus.last().unwrap().etape, EtapeRendu::Fini);
    assert_eq!(vus.last().unwrap().fraction, Some(1.0));
}

#[tokio::test(flavor = "multi_thread")]
async fn une_image_plus_courte_qu_une_seconde_prend_son_milieu() {
    let t = projet_image("0.4");
    let jr = t.path().join("journal.jsonl");
    version(
        lancer(
            t.path(),
            &[("FAUX_HF_JOURNAL", jr.to_str().unwrap())],
            demande(vec![], true, false),
        )
        .await,
    );
    assert_eq!(journal(&jr)[0]["--at"], "0.2");
}

#[tokio::test(flavor = "multi_thread")]
async fn un_carrousel_a_une_diapositive_par_seconde() {
    let t = projet_carrousel("3");
    let jr = t.path().join("journal.jsonl");
    let v = version(
        lancer(
            t.path(),
            &[("FAUX_HF_JOURNAL", jr.to_str().unwrap())],
            demande(vec![], false, true),
        )
        .await,
    );
    let noms: Vec<&str> = v.fichiers.iter().map(|f| f.fichier.as_str()).collect();
    assert_eq!(
        noms,
        ["carrousel/01.png", "carrousel/02.png", "carrousel/03.png"]
    );
    assert!(v.fichiers.iter().all(|f| f.format == Format::Portrait));
    for n in ["01", "02", "03"] {
        let png = t.path().join(format!("rendus/v1/carrousel/{n}.png"));
        assert!(png.is_file(), "{png:?}");
    }
    // Chaque PNG vient de son instant : 0.5, 1.5, 2.5.
    let contenu = |n: &str| {
        fs::read_to_string(t.path().join(format!("rendus/v1/carrousel/{n}.png"))).unwrap()
    };
    assert_eq!(contenu("01"), "FAUX PNG 0.5");
    assert_eq!(contenu("02"), "FAUX PNG 1.5");
    assert_eq!(contenu("03"), "FAUX PNG 2.5");
    assert_eq!(journal(&jr)[0]["--at"], "0.5,1.5,2.5");
    assert_eq!(versions::lister(t.path()).unwrap()[0].fichiers.len(), 3);
    instantanes_vides(t.path());
}

#[tokio::test(flavor = "multi_thread")]
async fn la_duree_est_arrondie_en_diapositives() {
    for (duree, attendu) in [("2.6", "0.5,1.5,2.5"), ("2.4", "0.5,1.5"), ("0.2", "0.5")] {
        let t = projet_carrousel(duree);
        let jr = t.path().join("journal.jsonl");
        version(
            lancer(
                t.path(),
                &[("FAUX_HF_JOURNAL", jr.to_str().unwrap())],
                demande(vec![], false, true),
            )
            .await,
        );
        assert_eq!(journal(&jr)[0]["--at"], attendu, "durée {duree}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn au_dela_de_vingt_diapositives_rien_ne_commence() {
    let t = projet_carrousel("21");
    let jr = t.path().join("journal.jsonl");
    let e = lancer(
        t.path(),
        &[("FAUX_HF_JOURNAL", jr.to_str().unwrap())],
        demande(vec![], false, true),
    )
    .await
    .unwrap_err();
    assert!(
        e.to_string().contains("21 diapositives") && e.to_string().contains("20 au plus"),
        "{e}"
    );
    assert!(journal(&jr).is_empty());
    assert!(versions::lister(t.path()).unwrap().is_empty());
    // Vingt diapositives : permis.
    let t = projet_carrousel("20");
    assert_eq!(
        version(lancer(t.path(), &[], demande(vec![], false, true)).await)
            .fichiers
            .len(),
        20
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn un_carrousel_sans_duree_est_refuse() {
    let t = projet_avec(
        vec![Format::Portrait],
        &[(
            "scenes/carrousel/index.html",
            "<html><div data-composition-id=\"x\"></div></html>".into(),
        )],
    );
    let e = lancer(t.path(), &[], demande(vec![], false, true))
        .await
        .unwrap_err();
    assert!(e.to_string().contains("data-duration"), "{e}");
    assert!(versions::lister(t.path()).unwrap().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn composition_absente_message_clair_et_pas_de_version() {
    let t = projet_avec(
        vec![Format::Paysage],
        &[("scenes/index.html", "<html></html>".into())],
    );
    let e = lancer(t.path(), &[], demande(vec![Format::Paysage], true, false))
        .await
        .unwrap_err();
    assert_eq!(
        e.to_string(),
        "Il n'y a pas de composition dans scenes/image/."
    );
    let e = lancer(t.path(), &[], demande(vec![Format::Paysage], false, true))
        .await
        .unwrap_err();
    assert_eq!(
        e.to_string(),
        "Il n'y a pas de composition dans scenes/carrousel/."
    );
    assert!(versions::lister(t.path()).unwrap().is_empty());
    assert!(!t.path().join("rendus/v1").exists());
}

#[tokio::test(flavor = "multi_thread")]
async fn video_image_et_carrousel_dans_la_meme_version() {
    let t = projet_avec(
        vec![Format::Paysage],
        &[
            ("scenes/index.html", "<html></html>".into()),
            ("scenes/image/index.html", composition(1080, 1080, "1")),
            ("scenes/carrousel/index.html", composition(1080, 1350, "2")),
        ],
    );
    let v = version(lancer(t.path(), &[], demande(vec![Format::Paysage], true, true)).await);
    let noms: Vec<&str> = v.fichiers.iter().map(|f| f.fichier.as_str()).collect();
    assert_eq!(
        noms,
        [
            "16x9.mp4",
            "image.png",
            "carrousel/01.png",
            "carrousel/02.png"
        ]
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn sans_format_ni_piece_c_est_une_erreur_et_l_essai_ignore_les_pieces() {
    let t = projet_image("1");
    let e = lancer(t.path(), &[], demande(vec![], false, false))
        .await
        .unwrap_err();
    assert!(matches!(e, ErreurRendu::AucunFormat));
    let mut essai = demande(vec![], true, true);
    essai.genre = GenreRendu::Essai { secondes: 5 };
    let e = lancer(t.path(), &[], essai).await.unwrap_err();
    assert!(matches!(e, ErreurRendu::AucunFormat), "{e:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn echec_de_la_cli_sans_rien_de_fini_retire_la_version() {
    let t = projet_image("1");
    let e = lancer(
        t.path(),
        &[("FAUX_HF", "echec")],
        demande(vec![], true, false),
    )
    .await
    .unwrap_err();
    let ErreurRendu::Piece { message, version } = e else {
        panic!("{e:?}")
    };
    assert!(
        message.contains("Le rendu de l'image a échoué (code 1)"),
        "{message}"
    );
    assert!(message.contains("Chrome crashed"), "{message}");
    assert!(version.is_none());
    assert!(!t.path().join("rendus/v1").exists());
    instantanes_vides(t.path());
}

#[tokio::test(flavor = "multi_thread")]
async fn echec_apres_la_video_garde_la_version() {
    // Le rendu vidéo réussit, le snapshot ne produit rien (FAUX_HF_SNAPSHOT=vide).
    let t = projet_avec(
        vec![Format::Paysage],
        &[
            ("scenes/index.html", "<html></html>".into()),
            ("scenes/image/index.html", composition(1080, 1080, "1")),
        ],
    );
    let e = lancer(
        t.path(),
        &[("FAUX_HF_SNAPSHOT", "vide")],
        demande(vec![Format::Paysage], true, false),
    )
    .await
    .unwrap_err();
    let ErreurRendu::Piece { message, version } = e else {
        panic!("{e:?}")
    };
    assert!(message.contains("n'a produit aucune image"), "{message}");
    let v = version.expect("la vidéo finie est gardée");
    assert_eq!(v.fichiers.len(), 1);
    assert_eq!(v.fichiers[0].fichier, "16x9.mp4");
    assert!(t.path().join("rendus/v1/16x9.mp4").is_file());
    assert!(!t.path().join("rendus/v1/image.png").exists());
}

#[tokio::test(flavor = "multi_thread")]
async fn une_sortie_vide_est_une_erreur() {
    let t = projet_carrousel("2");
    let e = lancer(
        t.path(),
        &[("FAUX_HF_SNAPSHOT", "vide")],
        demande(vec![], false, true),
    )
    .await
    .unwrap_err();
    assert!(e.to_string().contains("n'a produit aucune image"), "{e}");
    assert!(!t.path().join("rendus/v1").exists());
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn annulation_pendant_la_capture() {
    let t = projet_carrousel("2");
    let pid = t.path().join("pid.txt");
    let cmd = faux(&[("FAUX_HF", "lent"), ("FAUX_HF_PID", pid.to_str().unwrap())]);
    let annulation = Annulation::new();
    let (_, prog) = collecteur();
    let racine = t.path().to_path_buf();
    let a2 = annulation.clone();
    let tache =
        tokio::spawn(
            async move { rendre(&cmd, &racine, demande(vec![], false, true), prog, a2).await },
        );
    tokio::time::timeout(DELAI, async {
        while fs::read_to_string(&pid).unwrap_or_default().is_empty() {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .unwrap();
    let petit: u32 = fs::read_to_string(&pid).unwrap().trim().parse().unwrap();
    annulation.annuler();
    let e = tokio::time::timeout(DELAI, tache)
        .await
        .unwrap()
        .unwrap()
        .unwrap_err();
    let ErreurRendu::Annule { version } = e else {
        panic!("{e:?}")
    };
    assert!(version.is_none());
    assert!(!t.path().join("rendus/v1").exists(), "pas de version vide");
    instantanes_vides(t.path());
    tokio::time::sleep(Duration::from_millis(300)).await;
    let vivant = std::process::Command::new("kill")
        .args(["-0", &petit.to_string()])
        .stderr(std::process::Stdio::null())
        .status()
        .is_ok_and(|s| s.success());
    assert!(!vivant, "le petit-enfant (Chrome) est mort");
}
