//! Les marques : `<dossier de travail>/marques/<nom>/marque.json`, seule source de vérité de la fiche.
//!
//! Disposition d'une marque sur le disque :
//!
//! ```text
//! marques/<nom>/
//!   marque.json   fiche : couleurs, polices, logo, ton, voix, règles
//!   charte/       documents d'origine (PDF, images, notes)
//!   logo.<ext>    logo principal
//!   polices/      fichiers de police
//! ```
//!
//! Les champs inconnus de `marque.json` sont conservés à la réécriture, comme pour `projet.json`.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use time::OffsetDateTime;

/// Nom du dossier des marques dans le dossier de travail.
pub const DOSSIER_MARQUES: &str = "marques";
/// Nom du fichier de la fiche.
pub const FICHIER_MARQUE: &str = "marque.json";
/// Dossier des documents d'origine.
pub const DOSSIER_CHARTE: &str = "charte";
/// Dossier des fichiers de police.
pub const DOSSIER_POLICES: &str = "polices";
/// Version actuelle du schéma de `marque.json`.
pub const VERSION_MARQUE: u32 = 1;
/// Nombre maximal de couleurs d'une fiche.
pub const COULEURS_MAX: usize = 10;
/// Nombre maximal de polices d'une fiche.
pub const POLICES_MAX: usize = 6;
/// Nombre maximal de règles d'une fiche.
pub const REGLES_MAX: usize = 100;

/// Rôle d'une couleur dans la charte.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub enum RoleCouleur {
    Fond,
    Texte,
    Accent,
    Second,
    Autre,
}

/// Une couleur de la charte.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct Couleur {
    /// Nom donné par la charte (ex. « Bleu nuit »).
    pub nom: String,
    /// Valeur hexadécimale en minuscules, `#rrggbb`.
    pub hex: String,
    pub role: RoleCouleur,
}

/// Usage d'une police.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub enum UsagePolice {
    Titres,
    Texte,
    Autre,
}

/// Une police de la charte.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct Police {
    /// Nom de famille CSS (ex. « IBM Plex Sans »).
    pub famille: String,
    pub usage: UsagePolice,
    /// Fichiers de cette famille, relatifs au dossier de la marque (ex. `polices/Plex-Bold.woff2`).
    /// Vide : police système ou à fournir.
    #[serde(default)]
    pub fichiers: Vec<String>,
}

/// Voix de la marque. Simple champ dans ce lot : l'écoute et la génération viennent au lot L6.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct Voix {
    /// Fournisseur (ex. « Google Gemini TTS »).
    pub fournisseur: String,
    /// Nom de la voix chez ce fournisseur (ex. « Algieba »).
    pub nom: String,
}

/// D'où vient une règle.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "genre", rename_all = "snake_case")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub enum OrigineRegle {
    /// Lue dans la charte (`document` relatif au dossier de la marque, page si connue).
    Charte {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(optional))]
        document: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(optional))]
        page: Option<u32>,
    },
    /// Apprise pendant un projet, après une correction de la personne.
    Appris {
        /// Nom du projet où la règle a été apprise.
        projet: String,
    },
    /// Écrite à la main dans la fiche.
    Manuelle,
}

/// Une règle de la marque, vérifiée avant chaque rendu quand elle est active.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct Regle {
    /// Identifiant stable dans la marque (ex. `r1`, `r2`…), attribué à l'ajout.
    pub id: String,
    /// La règle en une phrase (ex. « Jamais de rouge »).
    pub texte: String,
    pub origine: OrigineRegle,
    #[serde(default = "vrai")]
    pub active: bool,
    /// Date d'ajout, en RFC 3339.
    #[serde(with = "time::serde::rfc3339")]
    #[cfg_attr(feature = "ts", ts(type = "string"))]
    pub ajoutee_le: OffsetDateTime,
}

fn vrai() -> bool {
    true
}

fn version_marque() -> u32 {
    VERSION_MARQUE
}

/// Contenu de `marque.json`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct Marque {
    #[serde(default = "version_marque")]
    pub version: u32,
    /// Nom affiché (le dossier porte un nom de fichier dérivé, voir `slug`).
    pub nom: String,
    #[serde(default)]
    pub couleurs: Vec<Couleur>,
    #[serde(default)]
    pub polices: Vec<Police>,
    /// Logo principal, relatif au dossier de la marque (ex. `logo.svg`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub logo: Option<String>,
    /// Ton en quelques phrases (ex. « Chaleureux, direct, jamais familier »).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub ton: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub voix: Option<Voix>,
    #[serde(default)]
    pub regles: Vec<Regle>,
    /// Champs inconnus, conservés tels quels à la réécriture.
    #[serde(flatten)]
    #[cfg_attr(feature = "ts", ts(skip))]
    pub autres: Map<String, Value>,
}
