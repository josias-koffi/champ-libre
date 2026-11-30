//! Fichiers d'une marque : import (logo, polices, documents de charte), `polices.css`, et copie dans
//! `<projet>/marque/` au rattachement. L'aperçu et le rendu ne lisent que le dossier du projet : une version
//! rendue garde ainsi la charte de son époque.
//!
//! Dans le projet :
//!
//! ```text
//! <projet>/marque/
//!   logo.<ext>
//!   polices/…
//!   polices.css    @font-face de chaque fichier de police de la fiche
//!   marque.json    copie de la fiche, pour mémoire
//! ```

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::marques::{ErreurMarque, Marque};

/// Dossier de la marque dans un projet.
pub const DOSSIER_MARQUE_PROJET: &str = "marque";
/// Feuille de style des polices (dans la marque et dans `<projet>/marque/`).
pub const FICHIER_POLICES_CSS: &str = "polices.css";

/// Ce qu'est un fichier déposé dans une marque, d'après son extension.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub enum GenreFichierMarque {
    /// Image (svg, png, jpg, webp) : rangée comme logo si la fiche n'en a pas, sinon dans `charte/`.
    Logo,
    /// Police (ttf, otf, woff, woff2) : rangée dans `polices/`.
    Police,
    /// Tout le reste (pdf, txt, md, docx…) : rangé dans `charte/`.
    Charte,
}

/// Un fichier importé dans une marque.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct FichierImporte {
    pub genre: GenreFichierMarque,
    /// Chemin relatif au dossier de la marque, séparateur `/` (ex. `polices/Plex-Bold.woff2`).
    pub chemin: String,
    /// Pour une police : nom de famille lu dans le fichier, s'il a pu l'être.
    pub famille: Option<String>,
}

/// Bilan de la copie d'une marque dans un projet.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct BilanCopie {
    /// Chemins relatifs au projet des fichiers écrits (ex. `marque/logo.svg`).
    pub fichiers: Vec<String>,
    /// Fichiers cités par la fiche mais introuvables dans la marque.
    pub manquants: Vec<String>,
}

/// Importe des fichiers dans le dossier d'une marque (copie, jamais de déplacement), sans écraser :
/// un nom déjà pris reçoit un suffixe. Met à jour la fiche (logo si absent, polices avec leur famille)
/// et l'écrit. Renvoie ce qui a été importé.
pub fn importer(
    dossier_marque: &Path,
    fichiers: &[PathBuf],
) -> Result<Vec<FichierImporte>, ErreurMarque> {
    let _ = (dossier_marque, fichiers);
    todo!("L5.2")
}

/// Nom de famille d'un fichier de police (table `name` d'un ttf/otf ; woff/woff2 si possible).
pub fn famille_de_police(fichier: &Path) -> Option<String> {
    let _ = fichier;
    todo!("L5.2")
}

/// Texte de `polices.css` pour une fiche : un `@font-face` par fichier de police, chemins relatifs à la
/// feuille (`polices/…`).
pub fn polices_css(marque: &Marque) -> String {
    let _ = marque;
    todo!("L5.2")
}

/// Copie la marque dans `<projet>/marque/` (remplace le contenu précédent de ce dossier) : logo, fichiers
/// de police de la fiche, `polices.css` et `marque.json`.
pub fn copier_dans_projet(
    dossier_marque: &Path,
    dossier_projet: &Path,
) -> Result<BilanCopie, ErreurMarque> {
    let _ = (dossier_marque, dossier_projet);
    todo!("L5.2")
}

/// Retire `<projet>/marque/` quand le projet n'a plus de marque.
pub fn retirer_du_projet(dossier_projet: &Path) -> Result<(), ErreurMarque> {
    let _ = dossier_projet;
    todo!("L5.2")
}
