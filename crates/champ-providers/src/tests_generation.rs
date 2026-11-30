//! Tests des trois protocoles contre le faux serveur local (aucun appel réel).

use std::path::PathBuf;
use std::time::Duration;

use champ_core::budget::Montant;

use crate::description::{lire_fournisseur, Fournisseur, Usage};
use crate::faux::{FauxServeur, COUT_FAUX_OPENROUTER};
use crate::generation::{
    generer, generer_avec, tester_cle, Annulation, Avancement, DemandeGeneration, ErreurGeneration,
    Etape, Reglages, Resultat,
};

fn fournisseur(protocole: &str, adresse: &str, modeles: &str) -> Fournisseur {
    let texte = format!(
        r#"nom = "Faux {protocole}"
site = "https://exemple.test"
protocole = "{protocole}"
adresse_base = "{adresse}"
prix_verifies_le = "2026-11-30"
[cle]
libelle = "Clé"
lien = "https://exemple.test/cles"
{modeles}"#
    );
    lire_fournisseur("faux", "faux.toml", &texte).unwrap()
}

fn fal(adresse: &str) -> Fournisseur {
    fournisseur(
        "fal",
        adresse,
        r#"
[[modeles]]
id = "ex/video-1"
nom = "Vidéo"
usage = "video"
prix = { regle = "par_seconde", dollars = 0.1 }
sortie = "video.url"
[modeles.entrees]
duree = { nom = "duration", forme = "texte_avec_s" }
format = "aspect_ratio"
image = "image_url"
fixes = { resolution = "1080p", generate_audio = false }

[[modeles]]
id = "ex/video-2"
nom = "Vidéo 2"
usage = "video"
prix = { regle = "par_seconde", dollars = 0.1 }
[modeles.entrees]
prompt = "text"
duree = { nom = "length", forme = "nombre" }
format = "ratio"
image = "start"

[[modeles]]
id = "ex/image-1"
nom = "Image"
usage = "image"
prix = { regle = "par_image", dollars = 0.03 }

[[modeles]]
id = "ex/voix-tts"
nom = "Voix"
usage = "voix"
prix = { regle = "fixe", dollars = 0.01 }
[modeles.entrees]
voix = "voice_id"
"#,
    )
}

fn gemini(adresse: &str) -> Fournisseur {
    fournisseur(
        "gemini",
        adresse,
        r#"
[[modeles]]
id = "gemini-2.5-flash-preview-tts"
nom = "TTS"
usage = "voix"
prix = { regle = "gratuit" }
parametres = { voix = ["Puck", "Kore"] }

[[modeles]]
id = "gemini-2.5-flash-image"
nom = "Image"
usage = "image"
prix = { regle = "par_image", dollars = 0.039 }
"#,
    )
}

fn openrouter(adresse: &str) -> Fournisseur {
    fournisseur(
        "openrouter",
        adresse,
        r#"
[[modeles]]
id = "google/gemini-2.5-flash-image"
nom = "Image"
usage = "image"
prix = { regle = "par_image", dollars = 0.039 }
"#,
    )
}

fn vite() -> Reglages {
    Reglages {
        intervalle: Duration::from_millis(10),
        delai_max: Duration::from_secs(10),
        ..Reglages::pour(Usage::Image)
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

    fn etapes(&self) -> Vec<Etape> {
        self.evenements.iter().map(|a| a.etape.clone()).collect()
    }

    fn lancer(
        &mut self,
        f: &Fournisseur,
        modele: &str,
        cle: &str,
        demande: &DemandeGeneration,
        annulation: &Annulation,
        reglages: &Reglages,
    ) -> Result<Resultat, ErreurGeneration> {
        let dest = self.destination();
        let evenements = &mut self.evenements;
        generer_avec(
            f,
            f.modele(modele).unwrap(),
            cle,
            demande,
            &dest,
            &mut |a| evenements.push(a),
            annulation,
            reglages,
        )
    }

    fn image_locale(&self, nom: &str) -> PathBuf {
        let p = self.dossier.path().join(nom);
        std::fs::write(&p, crate::faux::png_minuscule()).unwrap();
        p
    }
}

fn ok(e: &mut Essai, f: &Fournisseur, modele: &str, cle: &str, d: &DemandeGeneration) -> Resultat {
    e.lancer(f, modele, cle, d, &Annulation::new(), &vite())
        .unwrap()
}

#[test]
fn fal_video_ecrit_le_fichier_et_suit_l_avancement() {
    let s = FauxServeur::demarrer();
    let f = fal(&s.adresse);
    let mut e = Essai::nouveau();
    let image = e.image_locale("ref.png");
    let d = DemandeGeneration {
        duree_s: Some(5.0),
        format: Some("16:9".into()),
        images: vec![image],
        ..DemandeGeneration::pour(Usage::Video, "Un chat sur un toit")
    };
    let r = ok(&mut e, &f, "ex/video-1", &s.cle(), &d);
    assert_eq!(r.extension, "mp4");
    assert_eq!(r.type_mime, "video/mp4");
    assert_eq!(r.fichier, e.dossier.path().join("sortie/clip.mp4"));
    assert_eq!(&std::fs::read(&r.fichier).unwrap()[4..8], b"ftyp");
    assert!(!e.dossier.path().join("sortie/clip.partiel").exists());
    assert_eq!(r.identifiant_tache.as_deref(), Some("req-0001"));
    assert_eq!(r.cout_reel, None);
    assert_eq!(
        e.etapes(),
        vec![
            Etape::EnFile { position: Some(1) },
            Etape::EnCours { pourcent: None },
            Etape::Telechargement
        ]
    );
    // Les entrées sont nommées d'après la table `entrees`.
    let req = &s.requetes_vers("POST", "/ex/video-1")[0];
    assert_eq!(req.en_tetes["authorization"], format!("Key {}", s.cle()));
    let c = req.json();
    assert_eq!(c["prompt"], "Un chat sur un toit");
    assert_eq!(c["duration"], "5s");
    assert_eq!(c["aspect_ratio"], "16:9");
    assert_eq!(c["resolution"], "1080p");
    assert_eq!(c["generate_audio"], false);
    assert!(c["image_url"]
        .as_str()
        .unwrap()
        .starts_with("data:image/png;base64,"));
    // La clé n'est pas envoyée au téléchargement.
    let dl = s.requetes_vers("GET", "/fichiers/");
    assert_eq!(dl.len(), 1);
    assert!(!dl[0].en_tetes.contains_key("authorization"));
}

#[test]
fn fal_autres_noms_et_formes_d_entree() {
    let s = FauxServeur::demarrer();
    let f = fal(&s.adresse);
    let mut e = Essai::nouveau();
    let image = e.image_locale("ref.png");
    let d = DemandeGeneration {
        duree_s: Some(6.0),
        format: Some("9:16".into()),
        images: vec![image],
        ..DemandeGeneration::pour(Usage::Video, "Texte")
    };
    ok(&mut e, &f, "ex/video-2", &s.cle(), &d);
    let c = s.requetes_vers("POST", "/ex/video-2")[0].json();
    assert_eq!(c["text"], "Texte");
    assert_eq!(c["length"], 6);
    assert_eq!(c["ratio"], "9:16");
    assert!(c["start"].as_str().unwrap().starts_with("data:image/png"));
    assert!(c.get("prompt").is_none() && c.get("duration").is_none());
}

#[test]
fn fal_image_avec_les_defauts() {
    let s = FauxServeur::demarrer();
    let f = fal(&s.adresse);
    let mut e = Essai::nouveau();
    let image = e.image_locale("ref.jpg");
    let d = DemandeGeneration {
        format: Some("1:1".into()),
        nb_images: Some(2),
        images: vec![image],
        ..DemandeGeneration::pour(Usage::Image, "Un phare")
    };
    let r = ok(&mut e, &f, "ex/image-1", &s.cle(), &d);
    assert_eq!(r.extension, "png");
    let c = s.requetes_vers("POST", "/ex/image-1")[0].json();
    assert_eq!(c["prompt"], "Un phare");
    assert_eq!(c["aspect_ratio"], "1:1");
    assert_eq!(c["num_images"], 2);
    assert!(c["image_urls"][0]
        .as_str()
        .unwrap()
        .starts_with("data:image/jpeg;base64,"));
}

#[test]
fn fal_voix_rend_un_wav() {
    let s = FauxServeur::demarrer();
    let f = fal(&s.adresse);
    let mut e = Essai::nouveau();
    let d = DemandeGeneration {
        voix: Some("Léo".into()),
        ..DemandeGeneration::pour(Usage::Voix, "Bonjour")
    };
    let r = ok(&mut e, &f, "ex/voix-tts", &s.cle(), &d);
    assert_eq!(r.extension, "wav");
    assert_eq!(&std::fs::read(&r.fichier).unwrap()[0..4], b"RIFF");
    let c = s.requetes_vers("POST", "/ex/voix-tts")[0].json();
    assert_eq!(c["text"], "Bonjour");
    assert_eq!(c["voice_id"], "Léo");
}

#[test]
fn fal_cle_refusee_sans_fuite_de_la_cle() {
    let s = FauxServeur::demarrer();
    let f = fal(&s.adresse);
    let mut e = Essai::nouveau();
    let d = DemandeGeneration::pour(Usage::Image, "x");
    let err = e
        .lancer(
            &f,
            "ex/image-1",
            "ma-cle-secrete",
            &d,
            &Annulation::new(),
            &vite(),
        )
        .unwrap_err();
    assert_eq!(
        err,
        ErreurGeneration::CleRefusee {
            fournisseur: "Faux fal".into()
        }
    );
    assert_eq!(err.to_string(), "la clé est refusée par Faux fal");
    assert!(!format!("{err:?}").contains("ma-cle-secrete"));
    assert!(!e.destination().with_extension("png").exists());
}

#[test]
fn fal_quota_et_tache_refusee() {
    let s = FauxServeur::demarrer();
    let f = fal(&s.adresse);
    let d = DemandeGeneration::pour(Usage::Image, "x");
    s.regler(|o| o.erreur_imposee = Some((429, r#"{"detail":"Too many requests"}"#.into())));
    let err = Essai::nouveau()
        .lancer(&f, "ex/image-1", &s.cle(), &d, &Annulation::new(), &vite())
        .unwrap_err();
    assert!(matches!(err, ErreurGeneration::Limite { .. }), "{err}");
    s.regler(|o| {
        o.erreur_imposee = None;
        o.echec_tache = Some("content_policy_violation".into());
    });
    let err = Essai::nouveau()
        .lancer(&f, "ex/image-1", &s.cle(), &d, &Annulation::new(), &vite())
        .unwrap_err();
    assert!(
        matches!(err, ErreurGeneration::ContenuRefuse { .. }),
        "{err}"
    );
}

#[test]
fn fal_annulation_pendant_la_file_appelle_cancel() {
    let s = FauxServeur::demarrer();
    s.regler(|o| o.file_sans_fin = true);
    let f = fal(&s.adresse);
    let annulation = Annulation::new();
    let a2 = annulation.clone();
    let mut e = Essai::nouveau();
    let dest = e.destination();
    let d = DemandeGeneration::pour(Usage::Video, "x");
    let r = generer_avec(
        &f,
        f.modele("ex/video-1").unwrap(),
        &s.cle(),
        &d,
        &dest,
        &mut |a| {
            if matches!(a.etape, Etape::EnFile { .. }) {
                a2.annuler();
            }
            e.evenements.push(a);
        },
        &annulation,
        &vite(),
    );
    assert_eq!(r.unwrap_err(), ErreurGeneration::Annulee);
    assert_eq!(s.requetes_vers("PUT", "/cancel").len(), 1);
    assert!(!dest.with_extension("mp4").exists());
}

#[test]
fn annulee_avant_de_commencer_n_appelle_rien() {
    let s = FauxServeur::demarrer();
    let f = fal(&s.adresse);
    let a = Annulation::new();
    a.annuler();
    let d = DemandeGeneration::pour(Usage::Image, "x");
    let err = Essai::nouveau()
        .lancer(&f, "ex/image-1", &s.cle(), &d, &a, &vite())
        .unwrap_err();
    assert_eq!(err, ErreurGeneration::Annulee);
    assert!(s.requetes().is_empty());
}

#[test]
fn fal_delai_depasse() {
    let s = FauxServeur::demarrer();
    s.regler(|o| o.file_sans_fin = true);
    let f = fal(&s.adresse);
    let r = Reglages {
        delai_max: Duration::from_millis(150),
        ..vite()
    };
    let d = DemandeGeneration::pour(Usage::Video, "x");
    let err = Essai::nouveau()
        .lancer(&f, "ex/video-1", &s.cle(), &d, &Annulation::new(), &r)
        .unwrap_err();
    assert!(
        matches!(err, ErreurGeneration::DelaiDepasse { .. }),
        "{err}"
    );
    assert_eq!(s.requetes_vers("PUT", "/cancel").len(), 1);
}

#[test]
fn image_de_reference_illisible() {
    let s = FauxServeur::demarrer();
    let f = fal(&s.adresse);
    let d = DemandeGeneration {
        images: vec![PathBuf::from("/introuvable/ref.png")],
        ..DemandeGeneration::pour(Usage::Video, "x")
    };
    let err = Essai::nouveau()
        .lancer(&f, "ex/video-1", &s.cle(), &d, &Annulation::new(), &vite())
        .unwrap_err();
    assert!(
        matches!(err, ErreurGeneration::ImageIllisible { .. }),
        "{err}"
    );
    assert!(s.requetes().is_empty());
}

#[test]
fn gemini_voix_rend_un_wav_24khz_mono() {
    let s = FauxServeur::demarrer();
    let f = gemini(&s.adresse);
    let mut e = Essai::nouveau();
    let d = DemandeGeneration {
        voix: Some("Puck".into()),
        ..DemandeGeneration::pour(Usage::Voix, "Bonjour tout le monde")
    };
    let r = ok(&mut e, &f, "gemini-2.5-flash-preview-tts", &s.cle(), &d);
    assert_eq!(
        (r.extension.as_str(), r.type_mime.as_str()),
        ("wav", "audio/wav")
    );
    let w = std::fs::read(&r.fichier).unwrap();
    assert_eq!(&w[0..4], b"RIFF");
    assert_eq!(&w[8..12], b"WAVE");
    assert_eq!(u16::from_le_bytes([w[22], w[23]]), 1, "mono");
    assert_eq!(u32::from_le_bytes(w[24..28].try_into().unwrap()), 24_000);
    assert_eq!(u16::from_le_bytes([w[34], w[35]]), 16);
    assert_eq!(w.len(), 44 + 4800);
    assert_eq!(
        u32::from_le_bytes(w[4..8].try_into().unwrap()) as usize,
        w.len() - 8
    );
    let req = &s.requetes_vers("POST", ":generateContent")[0];
    assert_eq!(req.en_tetes["x-goog-api-key"], s.cle());
    assert!(req
        .chemin
        .contains("/v1beta/models/gemini-2.5-flash-preview-tts:"));
    let c = req.json();
    assert_eq!(
        c["contents"][0]["parts"][0]["text"],
        "Bonjour tout le monde"
    );
    assert_eq!(c["generationConfig"]["responseModalities"][0], "AUDIO");
    assert_eq!(
        c["generationConfig"]["speechConfig"]["voiceConfig"]["prebuiltVoiceConfig"]["voiceName"],
        "Puck"
    );
    assert_eq!(e.etapes().last(), Some(&Etape::Telechargement));
}

#[test]
fn gemini_voix_par_defaut_du_modele() {
    let s = FauxServeur::demarrer();
    let f = gemini(&s.adresse);
    let mut e = Essai::nouveau();
    ok(
        &mut e,
        &f,
        "gemini-2.5-flash-preview-tts",
        &s.cle(),
        &DemandeGeneration::pour(Usage::Voix, "x"),
    );
    let c = s.requetes()[0].json();
    assert_eq!(
        c["generationConfig"]["speechConfig"]["voiceConfig"]["prebuiltVoiceConfig"]["voiceName"],
        "Puck"
    );
}

#[test]
fn gemini_image_avec_reference() {
    let s = FauxServeur::demarrer();
    let f = gemini(&s.adresse);
    let mut e = Essai::nouveau();
    let image = e.image_locale("ref.png");
    let d = DemandeGeneration {
        format: Some("16:9".into()),
        images: vec![image],
        ..DemandeGeneration::pour(Usage::Image, "Un chat")
    };
    let r = ok(&mut e, &f, "gemini-2.5-flash-image", &s.cle(), &d);
    assert_eq!(r.extension, "png");
    assert_eq!(
        std::fs::read(&r.fichier).unwrap(),
        crate::faux::png_minuscule()
    );
    let c = s.requetes()[0].json();
    assert_eq!(
        c["contents"][0]["parts"][1]["inlineData"]["mimeType"],
        "image/png"
    );
    assert!(!c["contents"][0]["parts"][1]["inlineData"]["data"]
        .as_str()
        .unwrap()
        .is_empty());
    assert_eq!(c["generationConfig"]["imageConfig"]["aspectRatio"], "16:9");
}

#[test]
fn gemini_cle_refusee_et_contenu_bloque() {
    let s = FauxServeur::demarrer();
    let f = gemini(&s.adresse);
    let d = DemandeGeneration::pour(Usage::Voix, "x");
    let err = Essai::nouveau()
        .lancer(
            &f,
            "gemini-2.5-flash-preview-tts",
            "mauvaise",
            &d,
            &Annulation::new(),
            &vite(),
        )
        .unwrap_err();
    assert!(matches!(err, ErreurGeneration::CleRefusee { .. }), "{err}");
    s.regler(|o| o.gemini_bloque = true);
    let err = Essai::nouveau()
        .lancer(
            &f,
            "gemini-2.5-flash-preview-tts",
            &s.cle(),
            &d,
            &Annulation::new(),
            &vite(),
        )
        .unwrap_err();
    assert!(
        matches!(err, ErreurGeneration::ContenuRefuse { .. }),
        "{err}"
    );
}

#[test]
fn openrouter_image_et_cout_reel() {
    let s = FauxServeur::demarrer();
    let f = openrouter(&s.adresse);
    let mut e = Essai::nouveau();
    let image = e.image_locale("ref.png");
    let d = DemandeGeneration {
        format: Some("1:1".into()),
        images: vec![image],
        ..DemandeGeneration::pour(Usage::Image, "Un phare")
    };
    let r = ok(&mut e, &f, "google/gemini-2.5-flash-image", &s.cle(), &d);
    assert_eq!(r.extension, "png");
    assert_eq!(
        std::fs::read(&r.fichier).unwrap(),
        crate::faux::png_minuscule()
    );
    assert_eq!(
        r.cout_reel,
        Some(Montant::depuis_dollars(COUT_FAUX_OPENROUTER))
    );
    assert_eq!(r.cout_reel, Some(Montant(39_100)));
    let req = &s.requetes()[0];
    assert_eq!(req.en_tetes["authorization"], format!("Bearer {}", s.cle()));
    let c = req.json();
    assert_eq!(c["model"], "google/gemini-2.5-flash-image");
    assert_eq!(c["modalities"], serde_json::json!(["image", "text"]));
    assert_eq!(c["usage"]["include"], true);
    assert_eq!(c["image_config"]["aspect_ratio"], "1:1");
    assert_eq!(c["messages"][0]["content"][0]["text"], "Un phare");
    assert!(c["messages"][0]["content"][1]["image_url"]["url"]
        .as_str()
        .unwrap()
        .starts_with("data:image/png;base64,"));
}

#[test]
fn openrouter_cle_refusee_et_quota() {
    let s = FauxServeur::demarrer();
    let f = openrouter(&s.adresse);
    let d = DemandeGeneration::pour(Usage::Image, "x");
    let err = Essai::nouveau()
        .lancer(
            &f,
            "google/gemini-2.5-flash-image",
            "mauvaise",
            &d,
            &Annulation::new(),
            &vite(),
        )
        .unwrap_err();
    assert!(matches!(err, ErreurGeneration::CleRefusee { .. }), "{err}");
    s.regler(|o| {
        o.erreur_imposee = Some((
            402,
            r#"{"error":{"message":"Insufficient credits"}}"#.into(),
        ))
    });
    let err = Essai::nouveau()
        .lancer(
            &f,
            "google/gemini-2.5-flash-image",
            &s.cle(),
            &d,
            &Annulation::new(),
            &vite(),
        )
        .unwrap_err();
    assert!(matches!(err, ErreurGeneration::Limite { .. }), "{err}");
}

#[test]
fn tester_cle_bonne_et_mauvaise_pour_les_trois_protocoles() {
    let s = FauxServeur::demarrer();
    for f in [fal(&s.adresse), gemini(&s.adresse), openrouter(&s.adresse)] {
        assert_eq!(tester_cle(&f, &s.cle()), Ok(()), "{}", f.nom);
        let err = tester_cle(&f, "mauvaise").unwrap_err();
        assert!(
            matches!(err, ErreurGeneration::CleRefusee { .. }),
            "{} : {err}",
            f.nom
        );
        assert!(!err.to_string().contains("mauvaise"));
    }
}

#[test]
fn generer_utilise_les_reglages_par_defaut() {
    let s = FauxServeur::demarrer();
    let f = gemini(&s.adresse);
    let dossier = tempfile::tempdir().unwrap();
    let mut n = 0;
    let r = generer(
        &f,
        f.modele("gemini-2.5-flash-image").unwrap(),
        &s.cle(),
        &DemandeGeneration::pour(Usage::Image, "x"),
        &dossier.path().join("img"),
        &mut |_| n += 1,
        &Annulation::new(),
    )
    .unwrap();
    assert!(r.fichier.ends_with("img.png"));
    assert!(n >= 1);
}

#[test]
fn usage_incoherent_et_transcription_refuses() {
    let s = FauxServeur::demarrer();
    let f = fal(&s.adresse);
    let d = DemandeGeneration::pour(Usage::Voix, "x");
    let err = Essai::nouveau()
        .lancer(&f, "ex/image-1", &s.cle(), &d, &Annulation::new(), &vite())
        .unwrap_err();
    assert!(matches!(err, ErreurGeneration::Demande(_)), "{err}");
    // OpenRouter ne fait que l'image.
    let o = openrouter(&s.adresse);
    assert!(o.modele("google/gemini-2.5-flash-image").is_some());
}
