//! Devis avant appel : combien coûtera une génération. On n'annonce jamais moins que le vrai coût :
//! l'arrondi se fait au micro-dollar, vers le haut.

use champ_core::budget::Montant;

use crate::description::{Modele, RegleDePrix, Usage};

#[derive(Debug, Clone, Default, PartialEq)]
pub struct DemandeDevis {
    pub usage: Option<Usage>,
    pub duree_s: Option<f64>,
    pub nb_images: Option<u32>,
    pub nb_caracteres: Option<u32>,
    /// Vidéo avec le son du modèle (faux par défaut : prix sans son).
    pub son: bool,
}

impl DemandeDevis {
    pub fn pour(usage: Usage) -> Self {
        DemandeDevis {
            usage: Some(usage),
            ..Default::default()
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Devis {
    pub montant: Montant,
    /// Le calcul en clair, ex. « 8 s × 0,08 $/s = 0,64 $ ».
    pub detail: String,
}

#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum ErreurDevis {
    #[error("le modèle « {modele} » sert à l'usage « {attendu} », pas « {demande} »")]
    UsageDifferent {
        modele: String,
        attendu: &'static str,
        demande: &'static str,
    },
    #[error("devis impossible : il manque {0}")]
    GrandeurManquante(&'static str),
    #[error("devis impossible : {0} n'est pas valable")]
    GrandeurInvalide(&'static str),
    #[error("le modèle « {modele} » ne fait pas de son : vidéo seule")]
    SonNonDisponible { modele: String },
    #[error("durée de {duree} s hors des bornes du modèle « {modele} » ({bornes})")]
    DureeHorsBornes {
        modele: String,
        duree: String,
        bornes: String,
    },
    #[error(
        "durée de {duree} s non permise par le modèle « {modele} » : durées permises {permises}"
    )]
    DureeNonPermise {
        modele: String,
        duree: String,
        permises: String,
    },
}

pub fn devis(modele: &Modele, demande: &DemandeDevis) -> Result<Devis, ErreurDevis> {
    if let Some(u) = demande.usage {
        if u != modele.usage {
            return Err(ErreurDevis::UsageDifferent {
                modele: modele.id.clone(),
                attendu: modele.usage.nom(),
                demande: u.nom(),
            });
        }
    }
    if let Some(d) = demande.duree_s {
        verifier_duree(modele, d)?;
    }
    let prix = if demande.son {
        modele
            .prix_avec_son
            .as_ref()
            .ok_or_else(|| ErreurDevis::SonNonDisponible {
                modele: modele.id.clone(),
            })?
    } else {
        &modele.prix
    };
    let suffixe = if demande.son { " (avec son)" } else { "" };
    match prix {
        RegleDePrix::Gratuit => Ok(Devis {
            montant: Montant::ZERO,
            detail: "gratuit".to_string(),
        }),
        RegleDePrix::Fixe { dollars } => {
            let montant = Montant::depuis_dollars(*dollars);
            Ok(Devis {
                montant,
                detail: format!("prix fixe, {}", montant.texte()),
            })
        }
        RegleDePrix::ParSeconde { dollars } => {
            let d = demande
                .duree_s
                .ok_or(ErreurDevis::GrandeurManquante("la durée"))?;
            let prix = Montant::depuis_dollars(*dollars).0;
            let micro = plafond_avec_tolerance(d * prix as f64);
            let montant = Montant(micro);
            Ok(Devis {
                montant,
                detail: format!(
                    "{} s × {} $/s{suffixe} = {}",
                    nombre(d),
                    prix_unitaire(prix),
                    montant.texte()
                ),
            })
        }
        RegleDePrix::ParImage { dollars } => {
            let n = demande
                .nb_images
                .ok_or(ErreurDevis::GrandeurManquante("le nombre d'images"))?;
            let prix = Montant::depuis_dollars(*dollars).0;
            let montant = Montant(prix.saturating_mul(u64::from(n)));
            Ok(Devis {
                montant,
                detail: format!(
                    "{n} × {} $/image = {}",
                    prix_unitaire(prix),
                    montant.texte()
                ),
            })
        }
        RegleDePrix::ParMillierCaracteres { dollars } => {
            let n = demande
                .nb_caracteres
                .ok_or(ErreurDevis::GrandeurManquante("le nombre de caractères"))?;
            let prix = Montant::depuis_dollars(*dollars).0;
            let micro = (u128::from(prix) * u128::from(n)).div_ceil(1000);
            let montant = Montant(u64::try_from(micro).unwrap_or(u64::MAX));
            Ok(Devis {
                montant,
                detail: format!(
                    "{n} caractères × {} $/1 000 caractères = {}",
                    prix_unitaire(prix),
                    montant.texte()
                ),
            })
        }
    }
}

fn verifier_duree(modele: &Modele, d: f64) -> Result<(), ErreurDevis> {
    if !d.is_finite() || d <= 0.0 {
        return Err(ErreurDevis::GrandeurInvalide("la durée"));
    }
    let p = &modele.parametres;
    let trop_court = p.duree_min_s.is_some_and(|min| d < min);
    let trop_long = p.duree_max_s.is_some_and(|max| d > max);
    if trop_court || trop_long {
        let bornes = match (p.duree_min_s, p.duree_max_s) {
            (Some(a), Some(b)) => format!("de {} à {} s", nombre(a), nombre(b)),
            (Some(a), None) => format!("au moins {} s", nombre(a)),
            (None, Some(b)) => format!("au plus {} s", nombre(b)),
            (None, None) => String::new(),
        };
        return Err(ErreurDevis::DureeHorsBornes {
            modele: modele.id.clone(),
            duree: nombre(d),
            bornes,
        });
    }
    if let Some(permises) = &p.durees {
        if !permises.iter().any(|x| (x - d).abs() < 1e-9) {
            let liste: Vec<String> = permises.iter().map(|x| nombre(*x)).collect();
            let texte = match liste.split_last() {
                Some((dernier, debut)) if !debut.is_empty() => {
                    format!("{} ou {dernier} s", debut.join(", "))
                }
                _ => format!("{} s", liste.join(", ")),
            };
            return Err(ErreurDevis::DureeNonPermise {
                modele: modele.id.clone(),
                duree: nombre(d),
                permises: texte,
            });
        }
    }
    Ok(())
}

/// Plafond d'un produit flottant, sans que le bruit de calcul (`640000.0000000001`) ajoute un micro-dollar.
fn plafond_avec_tolerance(x: f64) -> u64 {
    let proche = x.round();
    if (x - proche).abs() < 1e-6 {
        proche as u64
    } else {
        x.ceil() as u64
    }
}

/// `8.0` → « 8 », `2.5` → « 2,5 ».
fn nombre(x: f64) -> String {
    format!("{x}").replace('.', ",")
}

/// Un prix unitaire en micro-dollars, sans perdre de décimale : « 0,08 », « 0,0004 », « 12,00 » (sans le « $ »).
fn prix_unitaire(micro: u64) -> String {
    let entier = micro / 1_000_000;
    let mut decimales = format!("{:06}", micro % 1_000_000);
    while decimales.len() > 2 && decimales.ends_with('0') {
        decimales.pop();
    }
    format!("{entier},{decimales}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::description::Parametres;

    fn modele(usage: Usage, prix: RegleDePrix) -> Modele {
        Modele {
            id: "m".to_string(),
            nom: "M".to_string(),
            usage,
            description: None,
            prix,
            gratuit_jusqu_a: None,
            parametres: Parametres::default(),
            entrees: Default::default(),
            sortie: None,
            options_fournisseur: Default::default(),
            prix_avec_son: None,
        }
    }

    #[test]
    fn par_seconde() {
        let m = modele(Usage::Video, RegleDePrix::ParSeconde { dollars: 0.08 });
        let d = DemandeDevis {
            duree_s: Some(8.0),
            ..DemandeDevis::pour(Usage::Video)
        };
        let r = devis(&m, &d).unwrap();
        assert_eq!(r.montant, Montant(640_000));
        assert_eq!(r.detail, "8 s × 0,08 $/s = 0,64 $");
    }

    #[test]
    fn avec_son() {
        let mut m = modele(Usage::Video, RegleDePrix::ParSeconde { dollars: 0.10 });
        m.prix_avec_son = Some(RegleDePrix::ParSeconde { dollars: 0.15 });
        let d = |son| DemandeDevis {
            duree_s: Some(8.0),
            son,
            ..DemandeDevis::pour(Usage::Video)
        };
        let r = devis(&m, &d(true)).unwrap();
        assert_eq!(r.montant, Montant(1_200_000));
        assert_eq!(r.detail, "8 s × 0,15 $/s (avec son) = 1,20 $");
        let r = devis(&m, &d(false)).unwrap();
        assert_eq!(r.montant, Montant(800_000));
        assert_eq!(r.detail, "8 s × 0,10 $/s = 0,80 $");
    }

    #[test]
    fn son_non_disponible() {
        let m = modele(Usage::Video, RegleDePrix::ParSeconde { dollars: 0.10 });
        let d = DemandeDevis {
            duree_s: Some(8.0),
            son: true,
            ..DemandeDevis::pour(Usage::Video)
        };
        assert_eq!(
            devis(&m, &d).unwrap_err(),
            ErreurDevis::SonNonDisponible {
                modele: "m".to_string()
            }
        );
    }

    #[test]
    fn par_image_et_par_millier_de_caracteres() {
        let m = modele(Usage::Image, RegleDePrix::ParImage { dollars: 0.04 });
        let d = DemandeDevis {
            nb_images: Some(3),
            ..Default::default()
        };
        let r = devis(&m, &d).unwrap();
        assert_eq!(r.montant, Montant(120_000));
        assert_eq!(r.detail, "3 × 0,04 $/image = 0,12 $");

        let m = modele(
            Usage::Voix,
            RegleDePrix::ParMillierCaracteres { dollars: 0.30 },
        );
        let d = DemandeDevis {
            nb_caracteres: Some(2500),
            ..Default::default()
        };
        assert_eq!(devis(&m, &d).unwrap().montant, Montant(750_000));
    }

    #[test]
    fn fixe_et_gratuit() {
        let m = modele(Usage::Image, RegleDePrix::Fixe { dollars: 0.5 });
        assert_eq!(
            devis(&m, &DemandeDevis::default()).unwrap().montant,
            Montant(500_000)
        );
        let m = modele(Usage::Voix, RegleDePrix::Gratuit);
        let r = devis(&m, &DemandeDevis::default()).unwrap();
        assert_eq!(r.montant, Montant::ZERO);
    }

    #[test]
    fn arrondi_vers_le_haut() {
        // 0,000001 $ par millier de caractères × 1 caractère = 0,001 micro-dollar → 1 micro-dollar.
        let m = modele(
            Usage::Voix,
            RegleDePrix::ParMillierCaracteres { dollars: 0.000001 },
        );
        let d = DemandeDevis {
            nb_caracteres: Some(1),
            ..Default::default()
        };
        assert_eq!(devis(&m, &d).unwrap().montant, Montant(1));
        // 0,000003 $/s × 0,5 s = 1,5 micro-dollar → 2.
        let m = modele(Usage::Video, RegleDePrix::ParSeconde { dollars: 0.000003 });
        let d = DemandeDevis {
            duree_s: Some(0.5),
            ..Default::default()
        };
        assert_eq!(devis(&m, &d).unwrap().montant, Montant(2));
        // Pas de micro-dollar de trop sur un produit exact.
        let m = modele(Usage::Video, RegleDePrix::ParSeconde { dollars: 0.07 });
        let d = DemandeDevis {
            duree_s: Some(3.0),
            ..Default::default()
        };
        assert_eq!(devis(&m, &d).unwrap().montant, Montant(210_000));
    }

    #[test]
    fn grandeur_manquante_ou_invalide() {
        let m = modele(Usage::Video, RegleDePrix::ParSeconde { dollars: 0.08 });
        let e = devis(&m, &DemandeDevis::default()).unwrap_err();
        assert_eq!(e, ErreurDevis::GrandeurManquante("la durée"));
        assert!(e.to_string().contains("la durée"));
        let m = modele(Usage::Image, RegleDePrix::ParImage { dollars: 0.04 });
        assert!(matches!(
            devis(&m, &DemandeDevis::default()),
            Err(ErreurDevis::GrandeurManquante(_))
        ));
        let m = modele(
            Usage::Voix,
            RegleDePrix::ParMillierCaracteres { dollars: 0.3 },
        );
        assert!(matches!(
            devis(&m, &DemandeDevis::default()),
            Err(ErreurDevis::GrandeurManquante(_))
        ));
        let m = modele(Usage::Video, RegleDePrix::ParSeconde { dollars: 0.08 });
        let d = DemandeDevis {
            duree_s: Some(f64::NAN),
            ..Default::default()
        };
        assert!(matches!(
            devis(&m, &d),
            Err(ErreurDevis::GrandeurInvalide(_))
        ));
    }

    #[test]
    fn bornes_de_duree() {
        let mut m = modele(Usage::Video, RegleDePrix::ParSeconde { dollars: 0.08 });
        m.parametres.duree_min_s = Some(2.0);
        m.parametres.duree_max_s = Some(10.0);
        let avec = |d| DemandeDevis {
            duree_s: Some(d),
            ..Default::default()
        };
        assert!(devis(&m, &avec(2.0)).is_ok());
        assert!(devis(&m, &avec(10.0)).is_ok());
        let e = devis(&m, &avec(12.0)).unwrap_err().to_string();
        assert!(e.contains("12 s") && e.contains("de 2 à 10 s"), "{e}");
        assert!(matches!(
            devis(&m, &avec(1.0)),
            Err(ErreurDevis::DureeHorsBornes { .. })
        ));
    }

    #[test]
    fn usage_different() {
        let m = modele(Usage::Video, RegleDePrix::Gratuit);
        let e = devis(&m, &DemandeDevis::pour(Usage::Image)).unwrap_err();
        assert!(matches!(e, ErreurDevis::UsageDifferent { .. }));
    }

    #[test]
    fn prix_unitaire_garde_les_decimales() {
        assert_eq!(prix_unitaire(80_000), "0,08");
        assert_eq!(prix_unitaire(400), "0,0004");
        assert_eq!(prix_unitaire(12_000_000), "12,00");
    }

    #[test]
    fn durees_fermees() {
        let mut m = modele(Usage::Video, RegleDePrix::ParSeconde { dollars: 0.15 });
        m.parametres.durees = Some(vec![4.0, 6.0, 8.0]);
        let d = |x: f64| DemandeDevis {
            duree_s: Some(x),
            ..DemandeDevis::pour(Usage::Video)
        };
        assert!(devis(&m, &d(6.0)).is_ok());
        let e = devis(&m, &d(5.0)).unwrap_err();
        assert_eq!(
            e.to_string(),
            "durée de 5 s non permise par le modèle « m » : durées permises 4, 6 ou 8 s"
        );
    }
}
