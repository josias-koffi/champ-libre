//! Génération contre le **vrai** Vercel AI SDK et le faux serveur local (`champ_providers::faux`) : image, voix et
//! vidéo des trois paquets, clé refusée, quota, contenu refusé, annulation, délai. Aucun appel à un vrai
//! fournisseur, aucune vraie clé.
//!
//! Les tests `#[ignore]` demandent `npm ci` (réseau, registre npm public, environ 30 Mo) avec le `node` et le
//! `npm` du PATH. S'ils manquent, le test s'arrête en le disant. Pour les lancer :
//!
//! ```text
//! CHAMP_DONNEES_TEST=/chemin/donnees-test \
//!   cargo test -p champ-providers --all-features --test sdk_faux -- --ignored --nocapture
//! ```
//!
//! `CHAMP_DONNEES_TEST` : dossier de données réutilisé d'une fois sur l'autre (le SDK y reste installé).
//! Sans elle, un dossier temporaire est installé puis jeté.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use champ_core::budget::Montant;
use champ_providers::faux::{FauxServeur, Options, CLE_FAUX, COUT_FAUX_OPENROUTER};
use champ_providers::{
    devis, dossier_sdk, etat_sdk, generer_dans, installer_sdk, Annulation, Avancement, Catalogue,
    DemandeDevis, DemandeGeneration, EnvironnementSdk, ErreurDevis, ErreurGeneration, Etape,
    Fournisseur, Reglages, Resultat, Usage,
};

// ---- Installation du SDK (une fois par processus) ----

struct Installation {
    env: Option<EnvironnementSdk>,
    _temporaire: Option<tempfile::TempDir>,
}

fn disponible(programme: &str) -> bool {
    Command::new(programme)
        .arg("--version")
        .output()
        .is_ok_and(|s| s.status.success())
}

fn environnement() -> Option<EnvironnementSdk> {
    static INSTALLATION: OnceLock<Mutex<Installation>> = OnceLock::new();
    let m = INSTALLATION.get_or_init(|| {
        if !disponible("node") || !disponible("npm") {
            eprintln!("node ou npm absent du PATH : test SDK ignoré");
            return Mutex::new(Installation {
                env: None,
                _temporaire: None,
            });
        }
        let (donnees, temporaire) = match std::env::var_os("CHAMP_DONNEES_TEST") {
            Some(d) => (PathBuf::from(d), None),
            None => {
                let t = tempfile::tempdir().unwrap();
                (t.path().to_path_buf(), Some(t))
            }
        };
        if !etat_sdk(&donnees) {
            installer_sdk(&donnees, Path::new("node"), Path::new("npm"))
                .unwrap_or_else(|e| panic!("installation du SDK : {e}"));
        }
        assert!(etat_sdk(&donnees));
        Mutex::new(Installation {
            env: Some(EnvironnementSdk::pour(&donnees, PathBuf::from("node"))),
            _temporaire: temporaire,
        })
    });
    m.lock().unwrap_or_else(|e| e.into_inner()).env.clone()
}

macro_rules! sdk_ou_arret {
    () => {
        match environnement() {
            Some(e) => e,
            None => return,
        }
    };
}

// ---- Aides ----

fn fournisseur(id: &str, adresse: &str) -> Fournisseur {
    let (catalogue, avertissements) = Catalogue::charger(None);
    assert!(avertissements.is_empty());
    let mut f = catalogue.fournisseur(id).unwrap().clone();
    f.adresse_base = adresse.to_string();
    f
}

fn vite() -> Reglages {
    Reglages {
        intervalle: Duration::from_millis(50),
        delai_max: Duration::from_secs(60),
        ..Reglages::pour(Usage::Video)
    }
}

struct Essai {
    dossier: tempfile::TempDir,
    evenements: Vec<Avancement>,
}

impl Essai {
    fn nouveau() -> Essai {
        Essai {
            dossier: tempfile::tempdir().unwrap(),
            evenements: Vec::new(),
        }
    }

    fn destination(&self) -> PathBuf {
        self.dossier.path().join("sortie").join("clip")
    }

    #[allow(clippy::too_many_arguments)]
    fn lancer(
        &mut self,
        env: &EnvironnementSdk,
        f: &Fournisseur,
        modele: &str,
        cle: &str,
        demande: &DemandeGeneration,
        annulation: &Annulation,
        reglages: &Reglages,
    ) -> Result<Resultat, ErreurGeneration> {
        let dest = self.destination();
        let evenements = &mut self.evenements;
        generer_dans(
            Some(env),
            f,
            f.modele(modele)
                .unwrap_or_else(|| panic!("modèle {modele}")),
            cle,
            demande,
            &dest,
            &mut |a| evenements.push(a),
            annulation,
            reglages,
        )
    }

    fn ok(
        &mut self,
        env: &EnvironnementSdk,
        f: &Fournisseur,
        modele: &str,
        demande: &DemandeGeneration,
    ) -> Resultat {
        self.lancer(
            env,
            f,
            modele,
            CLE_FAUX,
            demande,
            &Annulation::new(),
            &vite(),
        )
        .unwrap_or_else(|e| panic!("{modele} : {e}"))
    }

    fn image_locale(&self) -> PathBuf {
        let p = self.dossier.path().join("ref.png");
        std::fs::write(&p, champ_providers::faux::png_minuscule()).unwrap();
        p
    }

    fn sans_partiel(&self) {
        let reste: Vec<_> = std::fs::read_dir(self.destination().parent().unwrap())
            .map(|d| d.flatten().map(|e| e.file_name()).collect())
            .unwrap_or_default();
        assert!(
            reste
                .iter()
                .all(|n| !n.to_string_lossy().ends_with(".partiel")),
            "{reste:?}"
        );
    }
}

/// La requête POST reçue sur ce chemin exact.
fn post(s: &FauxServeur, chemin: &str) -> champ_providers::faux::RequeteRecue {
    s.requetes()
        .into_iter()
        .find(|r| r.methode == "POST" && r.chemin == chemin)
        .unwrap_or_else(|| panic!("aucun POST {chemin}"))
}

fn video(duree: f64) -> DemandeGeneration {
    DemandeGeneration {
        duree_s: Some(duree),
        format: Some("16:9".into()),
        ..DemandeGeneration::pour(Usage::Video, "un plan large")
    }
}

// ---- Sans SDK (rapides, non ignorés) ----

#[test]
fn sans_configuration_les_outils_sont_absents() {
    let s = FauxServeur::demarrer();
    let f = fournisseur("fal", &s.adresse);
    let e = generer_dans(
        None,
        &f,
        f.modele("fal-ai/flux-2").unwrap(),
        CLE_FAUX,
        &DemandeGeneration::pour(Usage::Image, "x"),
        &std::env::temp_dir().join("champ-sdk-absent"),
        &mut |_| {},
        &Annulation::new(),
        &vite(),
    )
    .unwrap_err();
    assert_eq!(e, ErreurGeneration::OutilsAbsents);
    assert!(s.requetes().is_empty());
}

#[test]
fn image_de_reference_illisible_avant_tout_lancement() {
    let s = FauxServeur::demarrer();
    let f = fournisseur("google", &s.adresse);
    let essai = Essai::nouveau();
    let mauvais = essai.dossier.path().join("ref.bmp");
    std::fs::write(&mauvais, b"BM").unwrap();
    let vide = essai.dossier.path().join("vide.png");
    std::fs::write(&vide, b"").unwrap();
    for chemin in [mauvais, vide, essai.dossier.path().join("absente.png")] {
        let demande = DemandeGeneration {
            images: vec![chemin],
            ..DemandeGeneration::pour(Usage::Image, "x")
        };
        let e = generer_dans(
            None,
            &f,
            f.modele("gemini-3.1-flash-image").unwrap(),
            CLE_FAUX,
            &demande,
            &essai.destination(),
            &mut |_| {},
            &Annulation::new(),
            &vite(),
        )
        .unwrap_err();
        assert!(
            matches!(e, ErreurGeneration::ImageIllisible { .. }),
            "{e:?}"
        );
    }
}

#[test]
fn le_devis_respecte_les_durees_fermees() {
    let (catalogue, _) = Catalogue::charger(None);
    let veo = catalogue.modele("fal", "fal-ai/veo3.1/fast").unwrap();
    let d = |x: f64| DemandeDevis {
        duree_s: Some(x),
        ..DemandeDevis::pour(Usage::Video)
    };
    for bonne in [4.0, 6.0, 8.0] {
        assert!(devis(veo, &d(bonne)).is_ok());
    }
    let e = devis(veo, &d(5.0)).unwrap_err();
    assert!(matches!(e, ErreurDevis::DureeNonPermise { .. }), "{e:?}");
    assert!(e.to_string().contains("4, 6 ou 8 s"), "{e}");
    let kling = catalogue
        .modele("fal", "fal-ai/kling-video/v2.6/pro/text-to-video")
        .unwrap();
    assert!(devis(kling, &d(10.0)).is_ok());
    assert!(devis(kling, &d(7.0)).is_err());
}

// ---- Avec le vrai SDK (npm ci) ----

#[test]
#[ignore = "demande npm ci (réseau) et node"]
fn fal_video_voix_et_image() {
    let env = sdk_ou_arret!();
    let s = FauxServeur::demarrer();
    let f = fournisseur("fal", &s.adresse);

    // Vidéo Veo : file d'attente (le SDK écrit en dur queue.fal.run, le script le redirige).
    let mut e = Essai::nouveau();
    let r = e.ok(&env, &f, "fal-ai/veo3.1/fast", &video(8.0));
    assert!(r.fichier.is_file() && r.fichier.to_string_lossy().ends_with("clip.mp4"));
    assert_eq!(
        (r.extension.as_str(), r.type_mime.as_str()),
        ("mp4", "video/mp4")
    );
    assert_eq!(
        std::fs::read(&r.fichier).unwrap(),
        champ_providers::faux::mp4_minuscule()
    );
    e.sans_partiel();
    let etapes: Vec<Etape> = e.evenements.iter().map(|a| a.etape.clone()).collect();
    assert_eq!(etapes.first(), Some(&Etape::EnCours { pourcent: None }));
    assert!(etapes.contains(&Etape::Telechargement), "{etapes:?}");
    let envoi = &post(&s, "/fal-ai/veo3.1/fast");
    assert_eq!(envoi.en_tetes["authorization"], format!("Key {CLE_FAUX}"));
    let corps = envoi.json();
    assert_eq!(corps["prompt"], "un plan large");
    assert_eq!(corps["duration"], "8s");
    assert_eq!(corps["aspect_ratio"], "16:9");
    assert_eq!(corps["resolution"], "720p");
    assert_eq!(corps["generate_audio"], false);
    assert!(
        s.requetes_vers("GET", "/requests/").len() >= 2,
        "au moins une attente puis le résultat"
    );

    // Kling : la durée est un texte sans « s ».
    let mut e = Essai::nouveau();
    e.ok(
        &env,
        &f,
        "fal-ai/kling-video/v2.6/pro/text-to-video",
        &video(10.0),
    );
    let corps = post(&s, "/fal-ai/kling-video/v2.6/pro/text-to-video").json();
    assert_eq!(corps["duration"], "10");
    assert_eq!(corps["generate_audio"], false, "sans son par défaut");

    // Kling avec son : le faux serveur reçoit generate_audio = true.
    let mut e = Essai::nouveau();
    let avec_son = DemandeGeneration {
        son: Some(true),
        ..video(5.0)
    };
    e.ok(
        &env,
        &f,
        "fal-ai/kling-video/v2.6/pro/text-to-video",
        &avec_son,
    );
    let derniere = s
        .requetes()
        .into_iter()
        .rfind(|r| r.methode == "POST" && r.chemin == "/fal-ai/kling-video/v2.6/pro/text-to-video")
        .unwrap();
    assert_eq!(derniere.json()["generate_audio"], true);

    // Image à partir d'une image de référence : image_urls, format dans aspect_ratio.
    let mut e = Essai::nouveau();
    let demande = DemandeGeneration {
        format: Some("9:16".into()),
        images: vec![e.image_locale(), e.image_locale()],
        ..DemandeGeneration::pour(Usage::Image, "le même décor")
    };
    let r = e.ok(&env, &f, "fal-ai/nano-banana-2/edit", &demande);
    assert_eq!(r.extension, "png");
    let corps = post(&s, "/fal-ai/nano-banana-2/edit").json();
    assert_eq!(corps["aspect_ratio"], "9:16");
    assert_eq!(corps["image_urls"].as_array().map(Vec::len), Some(2));
    assert!(corps["image_urls"][0]
        .as_str()
        .unwrap()
        .starts_with("data:image/png;base64,"));
    assert!(corps.get("image_size").is_none());

    // Image simple.
    let mut e = Essai::nouveau();
    let demande = DemandeGeneration {
        format: Some("16:9".into()),
        ..DemandeGeneration::pour(Usage::Image, "un paysage")
    };
    e.ok(&env, &f, "fal-ai/nano-banana-2", &demande);
    let corps = post(&s, "/fal-ai/nano-banana-2").json();
    assert_eq!(corps["aspect_ratio"], "16:9");
    assert_eq!(corps["output_format"], "png");
    assert_eq!(corps["num_images"], 1);

    // FLUX.2 : image_size fixé.
    let mut e = Essai::nouveau();
    e.ok(
        &env,
        &f,
        "fal-ai/flux-2",
        &DemandeGeneration::pour(Usage::Image, "x"),
    );
    assert_eq!(
        post(&s, "/fal-ai/flux-2").json()["image_size"],
        "landscape_16_9"
    );

    // Voix : `prompt` et `output_format` posés par les options, voix par défaut du modèle.
    let mut e = Essai::nouveau();
    let demande = DemandeGeneration {
        voix: Some("Algieba".into()),
        ..DemandeGeneration::pour(Usage::Voix, "Bonjour tout le monde.")
    };
    let r = e.ok(&env, &f, "fal-ai/gemini-3.1-flash-tts", &demande);
    assert_eq!(r.extension, "wav");
    assert_eq!(&std::fs::read(&r.fichier).unwrap()[0..4], b"RIFF");
    let corps = post(&s, "/fal-ai/gemini-3.1-flash-tts").json();
    assert_eq!(corps["prompt"], "Bonjour tout le monde.");
    assert_eq!(corps["output_format"], "wav");
    assert_eq!(corps["voice"], "Algieba");
}

#[test]
#[ignore = "demande npm ci (réseau) et node"]
fn google_image_et_voix() {
    let env = sdk_ou_arret!();
    let s = FauxServeur::demarrer();
    let f = fournisseur("google", &s.adresse);

    let mut e = Essai::nouveau();
    let demande = DemandeGeneration {
        format: Some("16:9".into()),
        images: vec![e.image_locale()],
        ..DemandeGeneration::pour(Usage::Image, "dans la même lumière")
    };
    let r = e.ok(&env, &f, "gemini-3.1-flash-image", &demande);
    assert_eq!(r.extension, "png");
    let envoi = &s.requetes_vers(
        "POST",
        "/v1beta/models/gemini-3.1-flash-image:generateContent",
    )[0];
    assert_eq!(envoi.en_tetes["x-goog-api-key"], CLE_FAUX);
    let corps = envoi.json();
    assert_eq!(corps["generationConfig"]["responseModalities"][0], "IMAGE");
    assert_eq!(
        corps["generationConfig"]["imageConfig"]["aspectRatio"],
        "16:9"
    );
    let parts = corps["contents"][0]["parts"].as_array().unwrap();
    assert!(parts.iter().any(|p| p["text"] == "dans la même lumière"));
    assert!(
        parts.iter().any(|p| p.get("inlineData").is_some()),
        "image de référence en ligne"
    );

    let mut e = Essai::nouveau();
    let r = e.ok(
        &env,
        &f,
        "gemini-3.8-flash-tts",
        &DemandeGeneration::pour(Usage::Voix, "Salut."),
    );
    assert_eq!(r.extension, "wav");
    let octets = std::fs::read(&r.fichier).unwrap();
    assert_eq!(&octets[0..4], b"RIFF", "le SDK emballe le PCM en WAV");
    let corps = s.requetes_vers("POST", "gemini-3.8-flash-tts:generateContent")[0].json();
    assert_eq!(corps["generationConfig"]["responseModalities"][0], "AUDIO");
    assert_eq!(
        corps["generationConfig"]["speechConfig"]["voiceConfig"]["prebuiltVoiceConfig"]
            ["voiceName"],
        "Zephyr",
        "première voix du modèle quand la demande n'en nomme pas"
    );
}

#[test]
#[ignore = "demande npm ci (réseau) et node"]
fn openrouter_image_et_cout_reel() {
    let env = sdk_ou_arret!();
    let s = FauxServeur::demarrer();
    let f = fournisseur("openrouter", &s.adresse);
    let mut e = Essai::nouveau();
    let demande = DemandeGeneration {
        format: Some("16:9".into()),
        ..DemandeGeneration::pour(Usage::Image, "une affiche")
    };
    let r = e.ok(&env, &f, "google/gemini-3.1-flash-image", &demande);
    assert_eq!(r.extension, "png");
    assert_eq!(
        r.cout_reel,
        Some(Montant::depuis_dollars(COUT_FAUX_OPENROUTER))
    );
    let envoi = &s.requetes_vers("POST", "/api/v1/images")[0];
    assert_eq!(
        envoi.en_tetes["authorization"],
        format!("Bearer {CLE_FAUX}")
    );
    let corps = envoi.json();
    assert_eq!(corps["model"], "google/gemini-3.1-flash-image");
    assert_eq!(corps["prompt"], "une affiche");
    assert_eq!(corps["aspect_ratio"], "16:9");
}

#[test]
#[ignore = "demande npm ci (réseau) et node"]
fn cle_refusee_sans_fuite_ni_fichier() {
    let env = sdk_ou_arret!();
    let s = FauxServeur::demarrer();
    let mauvaise = "mauvaise-cle-secrete-9876";
    for (id, modele, usage) in [
        ("fal", "fal-ai/flux-2", Usage::Image),
        ("fal", "fal-ai/veo3.1/fast", Usage::Video),
        ("google", "gemini-3.1-flash-image", Usage::Image),
        ("openrouter", "google/gemini-3.1-flash-image", Usage::Image),
    ] {
        let f = fournisseur(id, &s.adresse);
        let mut e = Essai::nouveau();
        let demande = DemandeGeneration {
            duree_s: Some(4.0),
            ..DemandeGeneration::pour(usage, "x")
        };
        let err = e
            .lancer(
                &env,
                &f,
                modele,
                mauvaise,
                &demande,
                &Annulation::new(),
                &vite(),
            )
            .unwrap_err();
        assert!(
            matches!(err, ErreurGeneration::CleRefusee { .. }),
            "{id} : {err:?}"
        );
        assert!(!format!("{err:?} {err}").contains(mauvaise));
        assert!(!e.destination().exists());
        e.sans_partiel();
    }
}

#[test]
#[ignore = "demande npm ci (réseau) et node"]
fn quota_contenu_refuse_et_tache_en_echec() {
    let env = sdk_ou_arret!();
    let s = FauxServeur::demarrer();

    let f = fournisseur("fal", &s.adresse);
    s.regler(|o| o.erreur_imposee = Some((429, r#"{"detail":"Too many requests"}"#.into())));
    let mut e = Essai::nouveau();
    let err = e
        .lancer(
            &env,
            &f,
            "fal-ai/flux-2",
            CLE_FAUX,
            &DemandeGeneration::pour(Usage::Image, "x"),
            &Annulation::new(),
            &vite(),
        )
        .unwrap_err();
    assert!(matches!(err, ErreurGeneration::Limite { .. }), "{err:?}");
    s.regler(|o| o.erreur_imposee = None);

    s.regler(|o| o.echec_tache = Some("content_policy_violation".into()));
    let err = e
        .lancer(
            &env,
            &f,
            "fal-ai/veo3.1/fast",
            CLE_FAUX,
            &video(4.0),
            &Annulation::new(),
            &vite(),
        )
        .unwrap_err();
    assert!(
        matches!(err, ErreurGeneration::ContenuRefuse { .. }),
        "{err:?}"
    );
    s.regler(|o| o.echec_tache = None);

    let g = fournisseur("google", &s.adresse);
    s.regler(|o| o.gemini_bloque = true);
    let err = e
        .lancer(
            &env,
            &g,
            "gemini-3.1-flash-image",
            CLE_FAUX,
            &DemandeGeneration::pour(Usage::Image, "x"),
            &Annulation::new(),
            &vite(),
        )
        .unwrap_err();
    assert!(
        matches!(err, ErreurGeneration::ContenuRefuse { .. }),
        "{err:?}"
    );
}

#[test]
#[ignore = "demande npm ci (réseau) et node"]
fn annulation_et_delai() {
    let env = sdk_ou_arret!();
    let s = FauxServeur::avec(Options {
        file_sans_fin: true,
        ..Options::default()
    });
    let f = fournisseur("fal", &s.adresse);

    // Annulation pendant l'attente d'une vidéo.
    let mut e = Essai::nouveau();
    let annulation = Annulation::new();
    let a = annulation.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(2));
        a.annuler();
    });
    let debut = Instant::now();
    let err = e
        .lancer(
            &env,
            &f,
            "fal-ai/veo3.1/fast",
            CLE_FAUX,
            &video(4.0),
            &annulation,
            &vite(),
        )
        .unwrap_err();
    assert_eq!(err, ErreurGeneration::Annulee);
    assert!(
        debut.elapsed() < Duration::from_secs(12),
        "{:?}",
        debut.elapsed()
    );
    assert!(!e.destination().exists());
    e.sans_partiel();

    // Annulation pendant une image lente (une seule requête qui n'aboutit pas).
    s.regler(|o| o.latence_ms = 20_000);
    let annulation = Annulation::new();
    let a = annulation.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(2));
        a.annuler();
    });
    let debut = Instant::now();
    let err = e
        .lancer(
            &env,
            &f,
            "fal-ai/flux-2",
            CLE_FAUX,
            &DemandeGeneration::pour(Usage::Image, "x"),
            &annulation,
            &vite(),
        )
        .unwrap_err();
    assert_eq!(err, ErreurGeneration::Annulee);
    assert!(
        debut.elapsed() < Duration::from_secs(12),
        "{:?}",
        debut.elapsed()
    );
    s.regler(|o| o.latence_ms = 0);

    // Délai dépassé : la file ne finit jamais.
    let court = Reglages {
        delai_max: Duration::from_secs(2),
        ..vite()
    };
    let debut = Instant::now();
    let err = e
        .lancer(
            &env,
            &f,
            "fal-ai/veo3.1/fast",
            CLE_FAUX,
            &video(4.0),
            &Annulation::new(),
            &court,
        )
        .unwrap_err();
    assert_eq!(err, ErreurGeneration::DelaiDepasse { secondes: 2 });
    assert!(
        debut.elapsed() < Duration::from_secs(12),
        "{:?}",
        debut.elapsed()
    );
}

/// Le dossier d'installation est bien celui de l'empreinte des versions figées.
#[test]
#[ignore = "demande npm ci (réseau) et node"]
fn le_sdk_est_installe_dans_le_dossier_de_l_empreinte() {
    let env = sdk_ou_arret!();
    assert!(env
        .dossier_installation
        .ends_with(dossier_sdk(Path::new("x")).file_name().unwrap()));
    let version = std::fs::read_to_string(
        env.dossier_installation
            .join("node_modules/ai/package.json"),
    )
    .unwrap();
    assert!(version.contains("\"version\": \"7.0.185\""), "{version}");
}
