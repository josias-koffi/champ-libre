//! Parcours complet : fichier d'exemple → catalogue → devis.

use champ_core::budget::Montant;
use champ_providers::{devis, Catalogue, DemandeDevis, Paquet, Protocole, Usage};

const EXEMPLE: &str = include_str!("donnees/exemple.toml");

#[test]
fn de_la_description_au_devis() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("exemple.toml"), EXEMPLE).unwrap();
    let (catalogue, avertissements) = Catalogue::charger_avec(&[], Some(dir.path()));
    assert!(avertissements.is_empty(), "{avertissements:?}");

    let f = catalogue.fournisseur("exemple").unwrap();
    assert_eq!(f.protocole, Protocole::AiSdk);
    assert_eq!(f.paquet, Paquet::Fal);

    let videos = catalogue.par_usage(Usage::Video);
    assert_eq!(videos.len(), 1);
    let (_, modele) = videos[0];
    let demande = DemandeDevis {
        duree_s: Some(8.0),
        ..DemandeDevis::pour(Usage::Video)
    };
    let d = devis(modele, &demande).unwrap();
    assert_eq!(d.montant, Montant(640_000));
    assert_eq!(d.detail, "8 s × 0,08 $/s = 0,64 $");

    let transcription = catalogue.modele("exemple", "ex/transcription-1").unwrap();
    let d = devis(transcription, &DemandeDevis::default()).unwrap();
    assert_eq!(d.montant, Montant::ZERO);
}

#[test]
fn le_catalogue_integre_est_complet_et_chiffrable() {
    let (catalogue, avertissements) = Catalogue::charger(None);
    assert!(avertissements.is_empty(), "{avertissements:?}");
    for id in ["fal", "google", "openrouter"] {
        let f = catalogue.fournisseur(id).unwrap_or_else(|| panic!("{id}"));
        assert!(f.cle.lien.starts_with("https://"), "{id}");
        assert!(f.cle.aide.is_some(), "{id}");
        assert_eq!(f.prix_verifies_le, "2026-11-30", "{id}");
    }
    for usage in [Usage::Video, Usage::Image, Usage::Voix] {
        assert!(
            !catalogue.par_usage(usage).is_empty(),
            "aucun modèle pour {usage:?}"
        );
    }
    let mut nombre = 0;
    for f in catalogue.fournisseurs() {
        for m in &f.modeles {
            let demande = DemandeDevis {
                // Les durées fermées (Veo, Kling 2.6) n'admettent pas toutes 8 s.
                duree_s: Some(m.parametres.durees.as_ref().map_or(8.0, |d| d[0])),
                nb_images: Some(1),
                nb_caracteres: Some(300),
                ..DemandeDevis::pour(m.usage)
            };
            let d = devis(m, &demande).unwrap_or_else(|e| panic!("{}/{} : {e}", f.id, m.id));
            assert!(d.montant > Montant::ZERO, "{}/{}", f.id, m.id);
            nombre += 1;
        }
    }
    assert!(nombre >= 10, "{nombre} modèles");
}

#[test]
fn les_modeles_video_avec_son_se_chiffrent_des_deux_facons() {
    let (catalogue, _) = Catalogue::charger(None);
    let mut avec_son = 0;
    for (_, m) in catalogue.par_usage(Usage::Video) {
        let d = |son| DemandeDevis {
            duree_s: Some(m.parametres.durees.as_ref().map_or(8.0, |d| d[0])),
            son,
            ..DemandeDevis::pour(Usage::Video)
        };
        if m.prix_avec_son.is_some() {
            avec_son += 1;
            assert!(devis(m, &d(true)).unwrap().montant > devis(m, &d(false)).unwrap().montant);
            let gabarit = m.options_fournisseur.get("generate_audio");
            assert_eq!(gabarit, Some(&serde_json::json!("{son}")), "{}", m.id);
        } else {
            assert!(devis(m, &d(true)).is_err(), "{}", m.id);
        }
    }
    assert_eq!(avec_son, 4);
}
