//! Le projet : son fichier `projet.json`, sa lecture, son écriture et sa création sur le disque.
//!
//! Un dossier est un projet s'il contient `projet.json`. Le disque fait foi.

use std::collections::BTreeMap;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use time::OffsetDateTime;

use crate::budget::Montant;

/// Nom du fichier qui fait d'un dossier un projet.
pub const FICHIER_PROJET: &str = "projet.json";

/// Version actuelle du schéma de `projet.json`.
pub const VERSION_ACTUELLE: u32 = 1;

/// Sous-dossiers créés avec un projet (les autres viennent avec leurs lots).
pub const SOUS_DOSSIERS: [&str; 3] = ["sources", "rendus", ".champ"];

/// Longueur maximale d'un nom de dossier, en octets.
const LONGUEUR_MAX_NOM: usize = 255;

/// Format d'image d'une vidéo.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub enum Format {
    /// Paysage.
    #[serde(rename = "16:9")]
    Paysage,
    /// Vertical.
    #[serde(rename = "9:16")]
    Vertical,
    /// Carré.
    #[serde(rename = "1:1")]
    Carre,
    /// Portrait.
    #[serde(rename = "4:5")]
    Portrait,
}

/// Jusqu'où l'agent agit seul (règle 2 de la vision).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub enum Autonomie {
    /// « Demande-moi tout » : chaque choix passe par la personne.
    DemandeTout,
    /// « Propose et attends » : l'agent agit seul sur les demandes simples et demande pour les
    /// vrais choix. Valeur par défaut.
    #[default]
    ProposeEtAttends,
    /// « Fais et montre-moi » : l'agent enchaîne seul jusqu'à l'essai, puis le montre.
    /// Un ancien `"autonome"` est lu comme ce niveau.
    #[serde(alias = "autonome")]
    FaisEtMontre,
}

/// Le point de départ que la personne a choisi pour ce projet. C'est une indication pour l'agent,
/// jamais un parcours imposé.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub enum Depart {
    /// « Partir d'une vidéo » : résumer, sous-titrer, découper…
    Video,
    /// « Partir d'une idée ou d'un texte » : un brief, un article, une phrase.
    Texte,
    /// « Faire une campagne » : vidéo, formats réseaux, carrousel, image.
    Campagne,
    /// « Partir d'un template » : même structure, nouveau contenu.
    Template,
}

fn formats_par_defaut() -> Vec<Format> {
    vec![Format::Paysage]
}

fn maintenant() -> OffsetDateTime {
    OffsetDateTime::now_utc()
}

/// Contenu de `projet.json`.
///
/// Les champs absents prennent leur valeur par défaut ; les champs inconnus sont conservés
/// dans [`Projet::autres`] pour ne rien perdre d'une version future ou d'une retouche à la main.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct Projet {
    /// Version du schéma (actuellement [`VERSION_ACTUELLE`]).
    #[serde(default = "version_par_defaut")]
    pub version: u32,
    /// Nom affiché du projet.
    pub nom: String,
    /// Marque associée, si le projet en a une.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub marque: Option<String>,
    /// Template d'origine (nom de son dossier dans `templates/`), si le projet est parti d'un template.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub template: Option<String>,
    /// Point de départ choisi par la personne à la création, s'il y en a un.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub depart: Option<Depart>,
    /// Formats d'export souhaités (par défaut : 16:9).
    #[serde(default = "formats_par_defaut")]
    pub formats: Vec<Format>,
    /// Niveau d'autonomie de l'agent.
    #[serde(default)]
    pub autonomie: Autonomie,
    /// Fournisseur préféré pour chaque usage (usage → fournisseur).
    #[serde(default)]
    pub fournisseurs_preferes: BTreeMap<String, String>,
    /// Plafond de dépense du projet, en dollars. Absent = pas de plafond de projet.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub plafond: Option<Montant>,
    /// Date de création, en RFC 3339. Absente du fichier, elle reste absente : on n'en invente pas.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "time::serde::rfc3339::option"
    )]
    #[cfg_attr(feature = "ts", ts(type = "string", optional))]
    pub cree_le: Option<OffsetDateTime>,
    /// Champs inconnus, conservés tels quels à la réécriture.
    #[serde(flatten)]
    #[cfg_attr(feature = "ts", ts(skip))]
    pub autres: Map<String, Value>,
}

fn version_par_defaut() -> u32 {
    VERSION_ACTUELLE
}

impl Projet {
    /// Nouveau projet avec les valeurs par défaut, créé à l'instant présent.
    pub fn nouveau(nom: impl Into<String>) -> Self {
        Self {
            version: VERSION_ACTUELLE,
            nom: nom.into(),
            marque: None,
            template: None,
            depart: None,
            formats: formats_par_defaut(),
            autonomie: Autonomie::default(),
            fournisseurs_preferes: BTreeMap::new(),
            plafond: None,
            cree_le: Some(maintenant()),
            autres: Map::new(),
        }
    }
}

/// Raison pour laquelle un nom de dossier est refusé.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ErreurNom {
    /// Le nom est vide (ou ne contient que des espaces).
    #[error("le nom est vide")]
    Vide,
    /// `.` et `..` désignent des dossiers existants.
    #[error("« {0} » n'est pas un nom de dossier utilisable")]
    PointsSeuls(String),
    /// Caractère interdit sur Windows (ou de contrôle).
    #[error("le caractère {0} est interdit dans un nom de dossier (Windows, macOS ou Linux)")]
    CaractereInterdit(String),
    /// Nom réservé par Windows.
    #[error("« {0} » est un nom réservé par Windows, même avec une extension")]
    NomReserve(String),
    /// Point ou espace final, refusé par Windows.
    #[error("le nom ne peut pas se terminer par un point ou un espace")]
    FinInterdite,
    /// Plus de 255 octets.
    #[error("le nom est trop long : {0} octets, 255 au maximum")]
    TropLong(usize),
}

/// Erreurs de lecture, d'écriture et de création de projet.
#[derive(Debug, thiserror::Error)]
pub enum ErreurProjet {
    /// Pas de `projet.json` dans le dossier.
    #[error("« {} » n'est pas un projet : le fichier {FICHIER_PROJET} est absent", .0.display())]
    FichierAbsent(PathBuf),
    /// Le JSON est mal formé.
    #[error("{FICHIER_PROJET} est invalide à la ligne {ligne}, colonne {colonne} : {message}")]
    JsonInvalide {
        /// Ligne de l'erreur, à partir de 1.
        ligne: usize,
        /// Colonne de l'erreur, à partir de 1.
        colonne: usize,
        /// Détail donné par l'analyseur.
        message: String,
    },
    /// Le JSON est bien formé mais son contenu ne correspond pas à un projet.
    #[error("{FICHIER_PROJET} ne décrit pas un projet valide : {0}")]
    ContenuInvalide(String),
    /// Le fichier vient d'une version plus récente de Champ Libre.
    #[error(
        "{FICHIER_PROJET} est en version {trouvee}, plus récente que la version {prise_en_charge} \
         prise en charge : mettez Champ Libre à jour"
    )]
    VersionFuture {
        /// Version lue dans le fichier.
        trouvee: u64,
        /// Dernière version connue de cette copie de Champ Libre.
        prise_en_charge: u32,
    },
    /// Nom de dossier refusé.
    #[error("nom de projet refusé : {0}")]
    Nom(#[from] ErreurNom),
    /// Le dossier du projet existe déjà.
    #[error("le dossier « {} » existe déjà", .0.display())]
    DejaExistant(PathBuf),
    /// Erreur du système de fichiers.
    #[error("{contexte} : {source}")]
    Io {
        /// Ce qu'on essayait de faire.
        contexte: String,
        /// Erreur d'origine.
        #[source]
        source: std::io::Error,
    },
}

fn io(contexte: impl Into<String>) -> impl FnOnce(std::io::Error) -> ErreurProjet {
    let contexte = contexte.into();
    move |source| ErreurProjet::Io { contexte, source }
}

/// Dit si `chemin` est un dossier de projet (il contient `projet.json`).
pub fn est_projet(chemin: impl AsRef<Path>) -> bool {
    chemin.as_ref().join(FICHIER_PROJET).is_file()
}

/// Met à jour le JSON brut d'une version ancienne du schéma vers la version actuelle.
///
/// Prévue pour les versions futures du schéma ; vide pour la version 1.
pub fn migrer(_valeur: &mut Value, _version: u32) {}

/// Lit le `projet.json` d'un dossier de projet.
///
/// # Erreurs
///
/// Fichier absent, JSON invalide (avec ligne et colonne), contenu incorrect, ou version plus
/// récente que celle prise en charge.
pub fn lire(dossier: impl AsRef<Path>) -> Result<Projet, ErreurProjet> {
    let dossier = dossier.as_ref();
    let chemin = dossier.join(FICHIER_PROJET);
    let texte = match fs::read_to_string(&chemin) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return Err(ErreurProjet::FichierAbsent(dossier.to_path_buf()))
        }
        Err(e) => return Err(io(format!("lecture de {}", chemin.display()))(e)),
    };
    de_texte(&texte)
}

fn de_texte(texte: &str) -> Result<Projet, ErreurProjet> {
    let mut valeur: Value =
        serde_json::from_str(texte).map_err(|e| ErreurProjet::JsonInvalide {
            ligne: e.line(),
            colonne: e.column(),
            message: e.to_string(),
        })?;
    let version = match valeur.get("version") {
        None => u64::from(VERSION_ACTUELLE),
        Some(v) => v.as_u64().ok_or_else(|| {
            ErreurProjet::ContenuInvalide("« version » doit être un entier positif".into())
        })?,
    };
    if version > u64::from(VERSION_ACTUELLE) {
        return Err(ErreurProjet::VersionFuture {
            trouvee: version,
            prise_en_charge: VERSION_ACTUELLE,
        });
    }
    // Sans perte : `version` <= VERSION_ACTUELLE.
    migrer(&mut valeur, version as u32);
    serde_json::from_value(valeur).map_err(|e| ErreurProjet::ContenuInvalide(e.to_string()))
}

/// Écrit `projet.json` dans `dossier`, de façon atomique : fichier temporaire dans le même
/// dossier, puis renommage. JSON indenté, saut de ligne final.
pub fn ecrire(dossier: impl AsRef<Path>, projet: &Projet) -> Result<(), ErreurProjet> {
    let dossier = dossier.as_ref();
    let mut texte = serde_json::to_string_pretty(projet)
        .map_err(|e| ErreurProjet::ContenuInvalide(e.to_string()))?;
    texte.push('\n');
    let contexte = format!("écriture de {}", dossier.join(FICHIER_PROJET).display());
    let mut temporaire = tempfile::NamedTempFile::new_in(dossier).map_err(io(contexte.clone()))?;
    temporaire
        .write_all(texte.as_bytes())
        .and_then(|()| temporaire.as_file().sync_all())
        .map_err(io(contexte.clone()))?;
    temporaire
        .persist(dossier.join(FICHIER_PROJET))
        .map_err(|e| io(contexte)(e.error))?;
    Ok(())
}

/// Vérifie qu'un nom convient comme nom de dossier sur macOS, Windows et Linux.
///
/// Rogne les espaces de début et de fin, puis renvoie le nom propre. Ne remplace rien en silence :
/// un nom refusé donne une erreur qui explique pourquoi.
pub fn nom_de_dossier_sur(nom: &str) -> Result<String, ErreurNom> {
    let nom = nom.trim();
    if nom.is_empty() {
        return Err(ErreurNom::Vide);
    }
    if nom == "." || nom == ".." {
        return Err(ErreurNom::PointsSeuls(nom.into()));
    }
    if let Some(c) = nom
        .chars()
        .find(|c| c.is_control() || "<>:\"/\\|?*".contains(*c))
    {
        let affiche = if c.is_control() {
            format!("de contrôle U+{:04X}", c as u32)
        } else {
            format!("« {c} »")
        };
        return Err(ErreurNom::CaractereInterdit(affiche));
    }
    if nom.ends_with('.') {
        return Err(ErreurNom::FinInterdite);
    }
    let base = nom.split('.').next().unwrap_or(nom).trim_end();
    if est_reserve_windows(base) {
        return Err(ErreurNom::NomReserve(base.to_uppercase()));
    }
    if nom.len() > LONGUEUR_MAX_NOM {
        return Err(ErreurNom::TropLong(nom.len()));
    }
    Ok(nom.to_string())
}

fn est_reserve_windows(base: &str) -> bool {
    let maj = base.to_ascii_uppercase();
    if matches!(maj.as_str(), "CON" | "PRN" | "AUX" | "NUL") {
        return true;
    }
    ["COM", "LPT"].iter().any(|p| {
        maj.strip_prefix(p)
            .is_some_and(|n| matches!(n.as_bytes(), [b'1'..=b'9']))
    })
}

/// Crée un projet : le dossier `dossier_parent/nom`, son `projet.json` et les sous-dossiers
/// `sources/`, `rendus/` et `.champ/`. Renvoie le chemin du projet et son contenu.
///
/// # Erreurs
///
/// Nom refusé par [`nom_de_dossier_sur`], dossier déjà existant (rien n'est écrasé), ou erreur disque.
pub fn creer_projet(
    dossier_parent: impl AsRef<Path>,
    nom: &str,
) -> Result<(PathBuf, Projet), ErreurProjet> {
    let nom = nom_de_dossier_sur(nom)?;
    let chemin = dossier_parent.as_ref().join(&nom);
    if chemin.exists() {
        return Err(ErreurProjet::DejaExistant(chemin));
    }
    // `create_dir` (et non `create_dir_all`) échoue si le dossier apparaît entre-temps.
    fs::create_dir(&chemin).map_err(|e| {
        if e.kind() == std::io::ErrorKind::AlreadyExists {
            ErreurProjet::DejaExistant(chemin.clone())
        } else {
            io(format!("création du dossier {}", chemin.display()))(e)
        }
    })?;
    // Le dossier vient d'être créé par nous : si une étape échoue, on le retire (il ne contient
    // rien de la personne) puis on renvoie l'erreur d'origine. Pas de test : l'échec est difficile
    // à provoquer de façon portable.
    let projet = Projet::nouveau(nom);
    if let Err(e) = remplir(&chemin, &projet) {
        let _ = fs::remove_dir_all(&chemin);
        return Err(e);
    }
    Ok((chemin, projet))
}

fn remplir(chemin: &Path, projet: &Projet) -> Result<(), ErreurProjet> {
    for sous in SOUS_DOSSIERS {
        let d = chemin.join(sous);
        fs::create_dir(&d).map_err(io(format!("création du dossier {}", d.display())))?;
    }
    ecrire(chemin, projet)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn ecrire_brut(dossier: &Path, texte: &str) {
        fs::write(dossier.join(FICHIER_PROJET), texte).unwrap();
    }

    #[test]
    fn aller_retour() {
        let t = tempfile::tempdir().unwrap();
        let mut p = Projet::nouveau("Démo");
        p.marque = Some("acme".into());
        p.formats = vec![Format::Vertical, Format::Carre, Format::Portrait];
        p.autonomie = Autonomie::FaisEtMontre;
        p.fournisseurs_preferes
            .insert("voix".into(), "elevenlabs".into());
        ecrire(t.path(), &p).unwrap();
        assert_eq!(lire(t.path()).unwrap(), p);
        let brut = fs::read_to_string(t.path().join(FICHIER_PROJET)).unwrap();
        assert!(brut.ends_with("}\n"));
        assert!(brut.contains("\n  \"nom\""));
        assert!(brut.contains("\"9:16\""));
        assert!(brut.contains("\"fais_et_montre\""));
        // Pas de fichier temporaire oublié.
        assert_eq!(fs::read_dir(t.path()).unwrap().count(), 1);
    }

    #[test]
    fn plafond_lu_ecrit_et_absent_reste_absent() {
        let t = tempfile::tempdir().unwrap();
        ecrire_brut(t.path(), r#"{"nom":"X"}"#);
        let mut p = lire(t.path()).unwrap();
        assert_eq!(p.plafond, None);
        ecrire(t.path(), &p).unwrap();
        let brut = fs::read_to_string(t.path().join(FICHIER_PROJET)).unwrap();
        assert!(!brut.contains("plafond"));

        p.plafond = Some(Montant::depuis_dollars(5.0));
        ecrire(t.path(), &p).unwrap();
        let brut = fs::read_to_string(t.path().join(FICHIER_PROJET)).unwrap();
        assert!(brut.contains(r#""plafond": 5000000"#));
        assert_eq!(lire(t.path()).unwrap().plafond, Some(Montant(5_000_000)));
        assert_eq!(Projet::nouveau("N").plafond, None);
    }

    #[test]
    fn depart_lu_ecrit_et_absent_reste_absent() {
        let t = tempfile::tempdir().unwrap();
        ecrire_brut(t.path(), r#"{"nom":"X"}"#);
        let mut p = lire(t.path()).unwrap();
        assert_eq!(p.depart, None);
        ecrire(t.path(), &p).unwrap();
        let brut = fs::read_to_string(t.path().join(FICHIER_PROJET)).unwrap();
        assert!(!brut.contains("depart"));

        p.depart = Some(Depart::Campagne);
        ecrire(t.path(), &p).unwrap();
        let brut = fs::read_to_string(t.path().join(FICHIER_PROJET)).unwrap();
        assert!(brut.contains(r#""depart": "campagne""#));
        assert_eq!(lire(t.path()).unwrap().depart, Some(Depart::Campagne));
        for (texte, attendu) in [
            ("video", Depart::Video),
            ("texte", Depart::Texte),
            ("template", Depart::Template),
        ] {
            ecrire_brut(t.path(), &format!(r#"{{"nom":"X","depart":"{texte}"}}"#));
            assert_eq!(lire(t.path()).unwrap().depart, Some(attendu));
        }
    }

    #[test]
    fn champs_inconnus_conserves() {
        let t = tempfile::tempdir().unwrap();
        ecrire_brut(
            t.path(),
            r#"{"version":1,"nom":"x","futur":{"a":[1,2]},"note":"main"}"#,
        );
        let p = lire(t.path()).unwrap();
        assert_eq!(p.autres["note"], json!("main"));
        ecrire(t.path(), &p).unwrap();
        let v: Value =
            serde_json::from_str(&fs::read_to_string(t.path().join(FICHIER_PROJET)).unwrap())
                .unwrap();
        assert_eq!(v["futur"], json!({"a":[1,2]}));
        assert_eq!(v["note"], json!("main"));
    }

    #[test]
    fn ancien_autonome_est_lu_comme_fais_et_montre() {
        let t = tempfile::tempdir().unwrap();
        ecrire_brut(
            t.path(),
            r#"{"version":1,"nom":"x","autonomie":"autonome"}"#,
        );
        assert_eq!(lire(t.path()).unwrap().autonomie, Autonomie::FaisEtMontre);
        ecrire_brut(
            t.path(),
            r#"{"version":1,"nom":"x","autonomie":"demande_tout"}"#,
        );
        assert_eq!(lire(t.path()).unwrap().autonomie, Autonomie::DemandeTout);
    }

    #[test]
    fn fichier_minimal_prend_les_defauts() {
        let t = tempfile::tempdir().unwrap();
        ecrire_brut(t.path(), r#"{"version":1,"nom":"x"}"#);
        let p = lire(t.path()).unwrap();
        assert_eq!(p.nom, "x");
        assert_eq!(p.marque, None);
        assert_eq!(p.formats, vec![Format::Paysage]);
        assert_eq!(p.autonomie, Autonomie::ProposeEtAttends);
        assert!(p.fournisseurs_preferes.is_empty());
        assert!(p.autres.is_empty());
        assert_eq!(p.cree_le, None);
        // Réécrit, le fichier ne gagne pas de date.
        ecrire(t.path(), &p).unwrap();
        let brut = fs::read_to_string(t.path().join(FICHIER_PROJET)).unwrap();
        assert!(!brut.contains("cree_le"));
        assert_eq!(lire(t.path()).unwrap().cree_le, None);
    }

    #[test]
    fn version_future_refusee() {
        let t = tempfile::tempdir().unwrap();
        ecrire_brut(t.path(), r#"{"version":2,"nom":"x"}"#);
        let e = lire(t.path()).unwrap_err();
        assert!(matches!(e, ErreurProjet::VersionFuture { trouvee: 2, .. }));
        assert!(e.to_string().contains("plus récente"));
    }

    #[test]
    fn erreurs_de_lecture() {
        let t = tempfile::tempdir().unwrap();
        let e = lire(t.path()).unwrap_err();
        assert!(matches!(e, ErreurProjet::FichierAbsent(_)));
        assert!(e.to_string().contains("absent"));

        ecrire_brut(t.path(), "{\n  \"nom\": \"x\",\n  oups\n}");
        match lire(t.path()).unwrap_err() {
            ErreurProjet::JsonInvalide { ligne, .. } => assert_eq!(ligne, 3),
            e => panic!("erreur inattendue : {e}"),
        }

        ecrire_brut(t.path(), r#"{"version":1}"#);
        assert!(matches!(
            lire(t.path()).unwrap_err(),
            ErreurProjet::ContenuInvalide(_)
        ));
        ecrire_brut(t.path(), r#"{"version":1,"nom":"x","formats":["2:1"]}"#);
        assert!(matches!(
            lire(t.path()).unwrap_err(),
            ErreurProjet::ContenuInvalide(_)
        ));
    }

    #[test]
    fn est_projet_detecte_le_fichier() {
        let t = tempfile::tempdir().unwrap();
        assert!(!est_projet(t.path()));
        assert!(!est_projet(t.path().join("absent")));
        ecrire_brut(t.path(), r#"{"nom":"x"}"#);
        assert!(est_projet(t.path()));
    }

    #[test]
    fn noms_valides() {
        assert_eq!(
            nom_de_dossier_sur("  Mon projet 2  ").unwrap(),
            "Mon projet 2"
        );
        assert_eq!(nom_de_dossier_sur("Café été").unwrap(), "Café été");
        assert_eq!(nom_de_dossier_sur("console").unwrap(), "console");
        assert_eq!(nom_de_dossier_sur("COM10").unwrap(), "COM10");
        assert_eq!(nom_de_dossier_sur(".champ").unwrap(), ".champ");
        assert_eq!(nom_de_dossier_sur(&"a".repeat(255)).unwrap().len(), 255);
    }

    #[test]
    fn noms_refuses() {
        assert_eq!(nom_de_dossier_sur(""), Err(ErreurNom::Vide));
        assert_eq!(nom_de_dossier_sur("   "), Err(ErreurNom::Vide));
        assert!(matches!(
            nom_de_dossier_sur("."),
            Err(ErreurNom::PointsSeuls(_))
        ));
        assert!(matches!(
            nom_de_dossier_sur(".."),
            Err(ErreurNom::PointsSeuls(_))
        ));
        for c in [
            '<', '>', ':', '"', '/', '\\', '|', '?', '*', '\n', '\0', '\t',
        ] {
            let nom = format!("a{c}b");
            assert!(
                matches!(
                    nom_de_dossier_sur(&nom),
                    Err(ErreurNom::CaractereInterdit(_))
                ),
                "{nom:?}"
            );
        }
        for nom in [
            "CON",
            "con",
            "Prn",
            "AUX",
            "nul",
            "COM1",
            "com9",
            "LPT1",
            "lpt9",
            "nul.txt",
            "Con.tar.gz",
            "AUX .x",
        ] {
            assert!(
                matches!(nom_de_dossier_sur(nom), Err(ErreurNom::NomReserve(_))),
                "{nom}"
            );
        }
        assert_eq!(nom_de_dossier_sur("abc."), Err(ErreurNom::FinInterdite));
        assert_eq!(nom_de_dossier_sur("abc.."), Err(ErreurNom::FinInterdite));
        assert_eq!(
            nom_de_dossier_sur(&"a".repeat(256)),
            Err(ErreurNom::TropLong(256))
        );
        // 128 caractères de 2 octets = 256 octets.
        assert_eq!(
            nom_de_dossier_sur(&"é".repeat(128)),
            Err(ErreurNom::TropLong(256))
        );
    }

    #[test]
    fn creation_et_refus_de_doublon() {
        let t = tempfile::tempdir().unwrap();
        let (chemin, p) = creer_projet(t.path(), "  Mon film ").unwrap();
        assert_eq!(chemin, t.path().join("Mon film"));
        assert_eq!(p.nom, "Mon film");
        assert!(est_projet(&chemin));
        for d in SOUS_DOSSIERS {
            assert!(chemin.join(d).is_dir(), "{d}");
        }
        assert_eq!(lire(&chemin).unwrap(), p);

        let e = creer_projet(t.path(), "Mon film").unwrap_err();
        assert!(matches!(e, ErreurProjet::DejaExistant(_)));
        assert!(e.to_string().contains("existe déjà"));

        let e = creer_projet(t.path(), "NUL").unwrap_err();
        assert!(matches!(e, ErreurProjet::Nom(ErreurNom::NomReserve(_))));
        assert!(!t.path().join("NUL").exists());
    }
}
