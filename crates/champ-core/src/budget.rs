//! Budget des générations payantes : montants, plafonds (projet, mois) et journal des coûts.
//!
//! Les montants sont en dollars US, comptés en micro-dollars entiers (`Montant`) : aucun arrondi flottant ne
//! s'accumule dans le journal. Les prix des fournisseurs sont en dollars, comme sur leurs sites.

use std::fs::{self, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use time::OffsetDateTime;

/// Un montant en dollars US, en micro-dollars (1 $ = 1 000 000).
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
#[serde(transparent)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct Montant(pub u64);

impl Montant {
    pub const ZERO: Montant = Montant(0);

    /// Depuis des dollars (`0.64` → 640 000), arrondi au micro-dollar le plus proche ; négatif ou non fini → 0.
    pub fn depuis_dollars(dollars: f64) -> Montant {
        if dollars.is_finite() && dollars > 0.0 {
            Montant((dollars * 1_000_000.0).round() as u64)
        } else {
            Montant::ZERO
        }
    }

    /// En dollars (pour l'affichage).
    pub fn dollars(self) -> f64 {
        self.0 as f64 / 1_000_000.0
    }

    pub fn saturating_sub(self, autre: Montant) -> Montant {
        Montant(self.0.saturating_sub(autre.0))
    }

    pub fn saturating_add(self, autre: Montant) -> Montant {
        Montant(self.0.saturating_add(autre.0))
    }

    /// Affichage français : « 0,64 $ », « 12,30 $ », « 0,004 $ » sous un centime (trois décimales au plus).
    pub fn texte(self) -> String {
        let centimes = (self.0 + 5_000) / 10_000;
        if self.0 > 0 && self.0 < 10_000 {
            let milliemes = (self.0 + 500) / 1_000;
            return format!("0,{:03} $", milliemes.max(1));
        }
        format!("{},{:02} $", centimes / 100, centimes % 100)
    }
}

/// Plafond mensuel que l'interface propose (30 $), sans jamais l'imposer.
pub const PLAFOND_MENSUEL_SUGGERE: Montant = Montant(30_000_000);

/// Journal des coûts d'un projet, relatif au dossier du projet.
pub const FICHIER_COUTS: &str = ".champ/couts.jsonl";

/// Nom du journal de l'app, dans le dossier de configuration.
pub const FICHIER_COUTS_APP: &str = "couts.jsonl";

/// Nombre de mois gardés dans le journal de l'app (le mois courant compte pour un).
pub const MOIS_GARDES: u32 = 24;

/// Issue d'une génération payante.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub enum StatutCout {
    /// Le fichier est arrivé.
    Reussie,
    /// Le fournisseur a échoué.
    Echouee,
    /// La personne a annulé.
    Annulee,
}

/// Une génération payante, une ligne du journal.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct LigneCout {
    /// Quand la génération a été lancée (RFC 3339).
    #[serde(with = "time::serde::rfc3339")]
    #[cfg_attr(feature = "ts", ts(type = "string"))]
    pub date: OffsetDateTime,
    /// Fournisseur (« elevenlabs », « fal »…).
    pub fournisseur: String,
    /// Modèle utilisé.
    pub modele: String,
    /// Usage (« voix », « image », « musique »…), en texte.
    pub usage: String,
    /// Prix annoncé avant le clic.
    pub devis: Montant,
    /// Coût réel, quand le fournisseur le renvoie (0 s'il n'a rien facturé).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub reel: Option<Montant>,
    /// Fichier obtenu, chemin relatif dans le projet.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub fichier: Option<String>,
    /// Issue de la génération.
    pub statut: StatutCout,
    /// Vidéo générée avec (`true`) ou sans (`false`) le son du modèle ; absent pour une image, une voix ou
    /// une ligne écrite avant que le son existe.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub son: Option<bool>,
}

impl LigneCout {
    /// Montant compté dans les totaux : `reel` s'il existe, sinon le devis pour une réussite,
    /// 0 pour un échec ou une annulation.
    pub fn montant_retenu(&self) -> Montant {
        match (self.reel, self.statut) {
            (Some(reel), _) => reel,
            (None, StatutCout::Reussie) => self.devis,
            (None, _) => Montant::ZERO,
        }
    }

    /// Année et mois (1 à 12) de la ligne, en UTC.
    pub fn annee_mois(&self) -> (i32, u8) {
        let d = self.date.to_offset(time::UtcOffset::UTC);
        (d.year(), u8::from(d.month()))
    }
}

/// Une ligne du journal de l'app : la ligne du projet, plus le projet concerné.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LigneCoutApp {
    /// Chemin du projet, relatif au dossier de travail.
    pub projet: String,
    /// La génération.
    #[serde(flatten)]
    pub ligne: LigneCout,
}

/// Erreurs du journal des coûts (la lecture, elle, ne casse jamais).
#[derive(Debug, thiserror::Error)]
pub enum ErreurBudget {
    /// Erreur du système de fichiers.
    #[error("{contexte} : {source}")]
    Io {
        /// Ce qu'on essayait de faire.
        contexte: String,
        /// Erreur d'origine.
        #[source]
        source: std::io::Error,
    },
    /// La ligne n'a pas pu être écrite en JSON.
    #[error("ligne du journal des coûts invalide : {0}")]
    Json(String),
}

fn io(contexte: impl Into<String>) -> impl FnOnce(std::io::Error) -> ErreurBudget {
    let contexte = contexte.into();
    move |source| ErreurBudget::Io { contexte, source }
}

/// Ajoute une ligne JSON à la fin du fichier (créé avec son dossier au besoin). Si une écriture
/// précédente s'est arrêtée au milieu d'une ligne, on repart sur une ligne neuve.
fn ajouter_json<T: Serialize>(fichier: &Path, valeur: &T) -> Result<(), ErreurBudget> {
    let contexte = format!("écriture de {}", fichier.display());
    if let Some(dossier) = fichier.parent() {
        fs::create_dir_all(dossier).map_err(io(contexte.clone()))?;
    }
    let mut ligne = serde_json::to_string(valeur).map_err(|e| ErreurBudget::Json(e.to_string()))?;
    ligne.push('\n');
    let mut f = OpenOptions::new()
        .create(true)
        .read(true)
        .append(true)
        .open(fichier)
        .map_err(io(contexte.clone()))?;
    let taille = f.metadata().map_err(io(contexte.clone()))?.len();
    if taille > 0 {
        let mut dernier = [0u8; 1];
        f.seek(SeekFrom::Start(taille - 1))
            .and_then(|_| f.read_exact(&mut dernier))
            .map_err(io(contexte.clone()))?;
        if dernier[0] != b'\n' {
            ligne.insert(0, '\n');
        }
    }
    f.write_all(ligne.as_bytes())
        .and_then(|()| f.sync_data())
        .map_err(io(contexte))
}

/// Lit un journal : une ligne illisible ou vide est ignorée, un fichier absent donne une liste vide.
fn lire_json<T: for<'a> Deserialize<'a>>(fichier: &Path) -> Vec<T> {
    let Ok(texte) = fs::read(fichier) else {
        return Vec::new();
    };
    String::from_utf8_lossy(&texte)
        .lines()
        .filter_map(|l| serde_json::from_str(l.trim()).ok())
        .collect()
}

/// Chemin du journal d'un projet.
pub fn chemin_journal(dossier_projet: impl AsRef<Path>) -> PathBuf {
    dossier_projet.as_ref().join(FICHIER_COUTS)
}

/// Note une génération dans `<projet>/.champ/couts.jsonl` (le dossier `.champ/` est créé au besoin).
pub fn ajouter_ligne(
    dossier_projet: impl AsRef<Path>,
    ligne: &LigneCout,
) -> Result<(), ErreurBudget> {
    ajouter_json(&chemin_journal(dossier_projet), ligne)
}

/// Lit le journal d'un projet, dans l'ordre. Absent : vide ; ligne illisible : ignorée.
pub fn lire_journal(dossier_projet: impl AsRef<Path>) -> Vec<LigneCout> {
    lire_json(&chemin_journal(dossier_projet))
}

fn total<'a>(lignes: impl IntoIterator<Item = &'a LigneCout>) -> Montant {
    lignes
        .into_iter()
        .fold(Montant::ZERO, |t, l| t.saturating_add(l.montant_retenu()))
}

/// Total dépensé dans le projet depuis le début.
pub fn depense_projet(dossier_projet: impl AsRef<Path>) -> Montant {
    total(&lire_journal(dossier_projet))
}

/// Total des lignes datées du mois `mois` (1 à 12) de l'année `annee`, en UTC.
pub fn depense_du_mois(lignes: &[LigneCout], annee: i32, mois: u8) -> Montant {
    total(lignes.iter().filter(|l| l.annee_mois() == (annee, mois)))
}

/// Année et mois (1 à 12) d'un instant, en UTC.
pub fn annee_mois(instant: OffsetDateTime) -> (i32, u8) {
    let d = instant.to_offset(time::UtcOffset::UTC);
    (d.year(), u8::from(d.month()))
}

/// Journal de l'app : toutes les générations, tous projets confondus. Il fait foi pour le plafond
/// mensuel (le journal d'un projet peut être déplacé ou supprimé avec le dossier).
///
/// Le mois est celui du calendrier **UTC**, pas du fuseau local : le même mois pour tout le monde,
/// sans dépendre de la configuration du poste ni d'un changement d'heure. Au pire, le changement de
/// mois tombe quelques heures avant ou après minuit local.
#[derive(Debug, Clone)]
pub struct JournalApp {
    fichier: PathBuf,
}

impl JournalApp {
    /// Journal dans `dossier_config` (rien n'est créé avant la première écriture).
    pub fn ouvrir(dossier_config: impl AsRef<Path>) -> Self {
        Self {
            fichier: dossier_config.as_ref().join(FICHIER_COUTS_APP),
        }
    }

    /// Note une génération du projet `projet` (chemin relatif au dossier de travail).
    pub fn ajouter(&self, projet: &str, ligne: &LigneCout) -> Result<(), ErreurBudget> {
        ajouter_json(
            &self.fichier,
            &LigneCoutApp {
                projet: projet.to_string(),
                ligne: ligne.clone(),
            },
        )
    }

    /// Toutes les lignes, dans l'ordre. Ligne illisible : ignorée.
    pub fn lire(&self) -> Vec<LigneCoutApp> {
        lire_json(&self.fichier)
    }

    /// Total dépensé le mois `mois` (1 à 12) de l'année `annee`, tous projets, en UTC.
    pub fn depense_du_mois(&self, annee: i32, mois: u8) -> Montant {
        let lignes = self.lire();
        total(
            lignes
                .iter()
                .map(|l| &l.ligne)
                .filter(|l| l.annee_mois() == (annee, mois)),
        )
    }

    /// Total dépensé ce mois-ci (UTC), tous projets.
    pub fn depense_mois_courant(&self) -> Montant {
        let (annee, mois) = annee_mois(OffsetDateTime::now_utc());
        self.depense_du_mois(annee, mois)
    }

    /// Ne garde que les [`MOIS_GARDES`] derniers mois (le mois de `maintenant` compris) ; efface
    /// aussi les lignes illisibles. Renvoie le nombre de lignes retirées. Réécriture atomique.
    pub fn nettoyer(&self, maintenant: OffsetDateTime) -> Result<usize, ErreurBudget> {
        let lignes = self.lire();
        let (annee, mois) = annee_mois(maintenant);
        let index = |a: i32, m: u8| i64::from(a) * 12 + i64::from(m) - 1;
        let plus_ancien = index(annee, mois) - i64::from(MOIS_GARDES) + 1;
        let gardees: Vec<&LigneCoutApp> = lignes
            .iter()
            .filter(|l| {
                let (a, m) = l.ligne.annee_mois();
                index(a, m) >= plus_ancien
            })
            .collect();
        let brut = fs::read(&self.fichier).map(|b| b.len()).unwrap_or(0);
        let retirees = lignes.len() - gardees.len();
        let propre = gardees
            .iter()
            .map(|l| serde_json::to_string(l).map(|s| s.len() + 1));
        let taille_propre: usize = propre.sum::<Result<usize, _>>().unwrap_or(0);
        if retirees == 0 && brut == taille_propre {
            return Ok(0);
        }
        let contexte = format!("nettoyage de {}", self.fichier.display());
        let dossier = self.fichier.parent().unwrap_or(Path::new("."));
        let mut texte = String::new();
        for l in gardees {
            texte.push_str(
                &serde_json::to_string(l).map_err(|e| ErreurBudget::Json(e.to_string()))?,
            );
            texte.push('\n');
        }
        let mut tmp = tempfile::NamedTempFile::new_in(dossier).map_err(io(contexte.clone()))?;
        tmp.write_all(texte.as_bytes())
            .and_then(|()| tmp.as_file().sync_all())
            .map_err(io(contexte.clone()))?;
        tmp.persist(&self.fichier)
            .map_err(|e| io(contexte)(e.error))?;
        Ok(retirees)
    }
}

/// Ce que la dépense serait après une génération permise.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct Apres {
    /// Dépense du projet après la génération.
    pub projet_apres: Montant,
    /// Dépense du mois après la génération (tous projets).
    pub mois_apres: Montant,
}

/// Pourquoi une génération est bloquée. Seule la personne peut relever un plafond.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub enum Blocage {
    /// Le plafond du projet serait dépassé.
    ProjetDepasse {
        /// Plafond du projet.
        plafond: Montant,
        /// Déjà dépensé dans le projet.
        deja: Montant,
        /// Prix de la génération.
        devis: Montant,
    },
    /// Le plafond mensuel serait dépassé.
    MoisDepasse {
        /// Plafond mensuel.
        plafond: Montant,
        /// Déjà dépensé ce mois-ci.
        deja: Montant,
        /// Prix de la génération.
        devis: Montant,
    },
}

impl Blocage {
    /// Message pour la personne : quel plafond, de combien ça dépasse.
    pub fn texte(&self) -> String {
        let (nom, plafond, deja, devis) = match *self {
            Blocage::ProjetDepasse {
                plafond,
                deja,
                devis,
            } => ("du projet", plafond, deja, devis),
            Blocage::MoisDepasse {
                plafond,
                deja,
                devis,
            } => ("mensuel", plafond, deja, devis),
        };
        let depassement = deja.saturating_add(devis).saturating_sub(plafond);
        format!(
            "Le plafond {nom} de {} serait dépassé de {} : {} déjà dépensés, plus {} pour cette génération. \
             Seul vous pouvez relever le plafond.",
            plafond.texte(),
            depassement.texte(),
            deja.texte(),
            devis.texte()
        )
    }
}

impl std::fmt::Display for Blocage {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.texte())
    }
}

impl std::error::Error for Blocage {}

/// Contrôle avant l'appel au fournisseur. Pile au plafond est permis ; au-dessus, bloqué (le projet
/// est vérifié avant le mois). Sans plafond, rien ne bloque.
pub fn controler(
    devis: Montant,
    depense_projet: Montant,
    plafond_projet: Option<Montant>,
    depense_mois: Montant,
    plafond_mensuel: Option<Montant>,
) -> Result<Apres, Blocage> {
    let projet_apres = depense_projet.saturating_add(devis);
    let mois_apres = depense_mois.saturating_add(devis);
    if let Some(plafond) = plafond_projet {
        if projet_apres > plafond {
            return Err(Blocage::ProjetDepasse {
                plafond,
                deja: depense_projet,
                devis,
            });
        }
    }
    if let Some(plafond) = plafond_mensuel {
        if mois_apres > plafond {
            return Err(Blocage::MoisDepasse {
                plafond,
                deja: depense_mois,
                devis,
            });
        }
    }
    Ok(Apres {
        projet_apres,
        mois_apres,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use time::format_description::well_known::Rfc3339;

    fn dt(s: &str) -> OffsetDateTime {
        OffsetDateTime::parse(s, &Rfc3339).unwrap()
    }

    fn ligne(date: OffsetDateTime, devis: f64, reel: Option<f64>, statut: StatutCout) -> LigneCout {
        LigneCout {
            date,
            fournisseur: "elevenlabs".into(),
            modele: "v3".into(),
            usage: "voix".into(),
            devis: Montant::depuis_dollars(devis),
            reel: reel.map(Montant::depuis_dollars),
            fichier: None,
            statut,
            son: None,
        }
    }

    fn d(x: f64) -> Montant {
        Montant::depuis_dollars(x)
    }

    #[test]
    fn texte_du_montant() {
        assert_eq!(Montant::ZERO.texte(), "0,00 $");
        assert_eq!(d(0.64).texte(), "0,64 $");
        assert_eq!(d(12.3).texte(), "12,30 $");
        assert_eq!(d(0.004).texte(), "0,004 $");
        assert_eq!(Montant(1).texte(), "0,001 $");
        assert_eq!(d(4.756).texte(), "4,76 $");
        assert_eq!(PLAFOND_MENSUEL_SUGGERE.texte(), "30,00 $");
    }

    #[test]
    fn montant_retenu_selon_le_statut() {
        let t = dt("2026-11-30T10:00:00Z");
        assert_eq!(
            ligne(t, 1.0, None, StatutCout::Reussie).montant_retenu(),
            d(1.0)
        );
        assert_eq!(
            ligne(t, 1.0, Some(0.8), StatutCout::Reussie).montant_retenu(),
            d(0.8)
        );
        assert_eq!(
            ligne(t, 1.0, None, StatutCout::Echouee).montant_retenu(),
            Montant::ZERO
        );
        assert_eq!(
            ligne(t, 1.0, None, StatutCout::Annulee).montant_retenu(),
            Montant::ZERO
        );
        assert_eq!(
            ligne(t, 1.0, Some(0.2), StatutCout::Annulee).montant_retenu(),
            d(0.2)
        );
        assert_eq!(
            ligne(t, 1.0, Some(0.0), StatutCout::Echouee).montant_retenu(),
            Montant::ZERO
        );
    }

    #[test]
    fn journal_ajout_lecture_et_totaux() {
        let t = tempfile::tempdir().unwrap();
        assert!(lire_journal(t.path()).is_empty());
        assert_eq!(depense_projet(t.path()), Montant::ZERO);
        let date = dt("2026-11-30T10:00:00Z");
        let mut a = ligne(date, 0.64, None, StatutCout::Reussie);
        a.fichier = Some("sources/voix.mp3".into());
        let b = ligne(date, 2.0, Some(1.5), StatutCout::Reussie);
        let c = ligne(date, 3.0, None, StatutCout::Echouee);
        let e = ligne(date, 3.0, Some(0.1), StatutCout::Annulee);
        for l in [&a, &b, &c, &e] {
            ajouter_ligne(t.path(), l).unwrap();
        }
        assert!(t.path().join(".champ").is_dir());
        let lues = lire_journal(t.path());
        assert_eq!(lues, vec![a, b, c, e]);
        // 0,64 + 1,50 + 0 + 0,10
        assert_eq!(depense_projet(t.path()), d(2.24));
        let brut = fs::read_to_string(t.path().join(FICHIER_COUTS)).unwrap();
        assert_eq!(brut.lines().count(), 4);
        assert!(brut.contains(r#""statut":"reussie""#));
        assert!(brut.contains(r#""date":"2026-11-30T10:00:00Z""#));
        // Les champs absents restent absents.
        assert!(!brut.lines().nth(2).unwrap().contains("reel"));
    }

    #[test]
    fn ligne_illisible_ignoree_et_ligne_coupee_isolee() {
        let t = tempfile::tempdir().unwrap();
        let date = dt("2026-11-30T10:00:00Z");
        ajouter_ligne(t.path(), &ligne(date, 1.0, None, StatutCout::Reussie)).unwrap();
        let chemin = t.path().join(FICHIER_COUTS);
        let mut f = OpenOptions::new().append(true).open(&chemin).unwrap();
        f.write_all(b"pas du json\n\n{\"date\":\"coupee").unwrap();
        drop(f);
        ajouter_ligne(t.path(), &ligne(date, 2.0, None, StatutCout::Reussie)).unwrap();
        assert_eq!(lire_journal(t.path()).len(), 2);
        assert_eq!(depense_projet(t.path()), d(3.0));
    }

    #[test]
    fn mois_et_bords_de_mois() {
        let lignes = [
            ligne(dt("2026-10-31T23:59:59Z"), 1.0, None, StatutCout::Reussie),
            ligne(dt("2026-11-01T00:00:00Z"), 2.0, None, StatutCout::Reussie),
            ligne(dt("2026-11-30T23:59:59Z"), 4.0, None, StatutCout::Reussie),
            ligne(dt("2026-12-01T00:00:00Z"), 8.0, None, StatutCout::Reussie),
            ligne(dt("2025-11-15T12:00:00Z"), 16.0, None, StatutCout::Reussie),
            // 00:30 à Paris le 1er décembre, mais encore le 30 novembre en UTC.
            ligne(
                dt("2026-12-01T00:30:00+01:00"),
                32.0,
                None,
                StatutCout::Reussie,
            ),
        ];
        assert_eq!(depense_du_mois(&lignes, 2026, 11), d(2.0 + 4.0 + 32.0));
        assert_eq!(depense_du_mois(&lignes, 2026, 10), d(1.0));
        assert_eq!(depense_du_mois(&lignes, 2026, 12), d(8.0));
        assert_eq!(depense_du_mois(&lignes, 2025, 11), d(16.0));
        assert_eq!(depense_du_mois(&lignes, 2026, 9), Montant::ZERO);
    }

    #[test]
    fn journal_app_total_tous_projets_et_24_mois() {
        let t = tempfile::tempdir().unwrap();
        let j = JournalApp::ouvrir(t.path().join("config"));
        assert_eq!(j.depense_du_mois(2026, 11), Montant::ZERO);
        assert_eq!(j.nettoyer(dt("2026-11-30T00:00:00Z")).unwrap(), 0);
        let nov = dt("2026-11-10T10:00:00Z");
        j.ajouter("projets/a", &ligne(nov, 1.0, None, StatutCout::Reussie))
            .unwrap();
        j.ajouter(
            "projets/b",
            &ligne(nov, 2.0, Some(2.5), StatutCout::Reussie),
        )
        .unwrap();
        j.ajouter("projets/b", &ligne(nov, 9.0, None, StatutCout::Echouee))
            .unwrap();
        // Mois courant, mois de 24 mois de plus : décembre 2024 est le dernier gardé en novembre 2026
        // (janvier 2025 est le premier des 24 mois).
        j.ajouter(
            "projets/a",
            &ligne(dt("2024-12-31T23:00:00Z"), 5.0, None, StatutCout::Reussie),
        )
        .unwrap();
        j.ajouter(
            "projets/a",
            &ligne(dt("2024-12-01T00:00:00Z"), 5.0, None, StatutCout::Reussie),
        )
        .unwrap();
        j.ajouter(
            "projets/a",
            &ligne(dt("2024-11-30T23:00:00Z"), 5.0, None, StatutCout::Reussie),
        )
        .unwrap();
        j.ajouter(
            "projets/a",
            &ligne(dt("2024-12-15T00:00:00Z"), 5.0, None, StatutCout::Reussie),
        )
        .unwrap();
        let brut = fs::read_to_string(t.path().join("config").join(FICHIER_COUTS_APP)).unwrap();
        assert!(brut.contains(r#""projet":"projets/a","date""#));
        assert_eq!(j.depense_du_mois(2026, 11), d(3.5));
        assert_eq!(j.lire().len(), 7);

        // 24 mois : de décembre 2024 à novembre 2026 ; novembre 2024 part.
        assert_eq!(j.nettoyer(dt("2026-11-30T12:00:00Z")).unwrap(), 1);
        let restantes = j.lire();
        assert_eq!(restantes.len(), 6);
        assert!(restantes.iter().all(|l| l.ligne.annee_mois() >= (2024, 12)));
        assert_eq!(j.nettoyer(dt("2026-11-30T12:00:00Z")).unwrap(), 0);
        // Un mois plus tard, décembre 2024 part à son tour.
        assert_eq!(j.nettoyer(dt("2026-12-01T00:00:00Z")).unwrap(), 3);
        assert_eq!(j.lire().len(), 3);
        // Le courant ne dépend que de l'horloge : on vérifie seulement qu'il se calcule.
        let _ = j.depense_mois_courant();
    }

    #[test]
    fn controle_sous_pile_et_au_dessus() {
        // Sous les plafonds : la carte « après ça ».
        let ok = controler(d(0.64), d(1.0), Some(d(5.0)), d(4.12), Some(d(30.0))).unwrap();
        assert_eq!(ok.projet_apres, d(1.64));
        assert_eq!(ok.mois_apres, d(4.76));
        // Pile au plafond : permis.
        let pile = controler(d(4.0), d(1.0), Some(d(5.0)), d(26.0), Some(d(30.0))).unwrap();
        assert_eq!(pile.projet_apres, d(5.0));
        assert_eq!(pile.mois_apres, d(30.0));
        // Un micro-dollar de trop : bloqué.
        let e = controler(
            Montant(4_000_001),
            d(1.0),
            Some(d(5.0)),
            Montant::ZERO,
            None,
        )
        .unwrap_err();
        assert_eq!(
            e,
            Blocage::ProjetDepasse {
                plafond: d(5.0),
                deja: d(1.0),
                devis: Montant(4_000_001)
            }
        );
        let e = controler(d(5.0), d(1.0), None, d(26.0), Some(d(30.0))).unwrap_err();
        assert!(matches!(e, Blocage::MoisDepasse { .. }));
        // Les deux dépassés : le projet d'abord.
        let e = controler(d(5.0), d(1.0), Some(d(5.0)), d(29.0), Some(d(30.0))).unwrap_err();
        assert!(matches!(e, Blocage::ProjetDepasse { .. }));
        // Sans plafond : rien ne bloque, même gros.
        let libre = controler(d(1000.0), d(500.0), None, d(900.0), None).unwrap();
        assert_eq!(libre.mois_apres, d(1900.0));
    }

    #[test]
    fn message_de_blocage() {
        let e = controler(d(2.1), d(4.1), Some(d(5.0)), Montant::ZERO, None).unwrap_err();
        let t = e.texte();
        assert!(t.contains("plafond du projet de 5,00 $"), "{t}");
        assert!(t.contains("dépassé de 1,20 $"), "{t}");
        assert!(t.contains("4,10 $ déjà dépensés"), "{t}");
        let e = controler(d(1.0), d(0.0), None, d(29.5), Some(d(30.0))).unwrap_err();
        assert!(e
            .to_string()
            .contains("plafond mensuel de 30,00 $ serait dépassé de 0,50 $"));
    }

    #[test]
    fn plafond_suggere_est_30_dollars() {
        assert_eq!(PLAFOND_MENSUEL_SUGGERE, d(30.0));
    }
}
