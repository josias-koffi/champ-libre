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

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use time::OffsetDateTime;

use crate::projet::{nom_de_dossier_sur, ErreurNom};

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

/// Longueur maximale du nom de dossier d'une marque, en caractères.
const LONGUEUR_MAX_SLUG: usize = 64;

/// Erreurs de lecture, d'écriture et de création de marque.
#[derive(Debug, thiserror::Error)]
pub enum ErreurMarque {
    /// Pas de `marque.json` dans le dossier.
    #[error("« {} » n'est pas une marque : le fichier {FICHIER_MARQUE} est absent", .0.display())]
    FichierAbsent(PathBuf),
    /// Le JSON est mal formé.
    #[error("{FICHIER_MARQUE} est invalide à la ligne {ligne}, colonne {colonne} : {message}")]
    JsonInvalide {
        /// Ligne de l'erreur, à partir de 1.
        ligne: usize,
        /// Colonne de l'erreur, à partir de 1.
        colonne: usize,
        /// Détail donné par l'analyseur.
        message: String,
    },
    /// Le JSON est bien formé mais son contenu ne correspond pas à une marque.
    #[error("{FICHIER_MARQUE} ne décrit pas une marque valide : {0}")]
    ContenuInvalide(String),
    /// Le fichier vient d'une version plus récente de Champ Libre.
    #[error(
        "{FICHIER_MARQUE} est en version {trouvee}, plus récente que la version {prise_en_charge} \
         prise en charge : mettez Champ Libre à jour"
    )]
    VersionFuture {
        /// Version lue dans le fichier.
        trouvee: u64,
        /// Dernière version connue de cette copie de Champ Libre.
        prise_en_charge: u32,
    },
    /// Le nom ne donne pas un nom de dossier utilisable.
    #[error("nom de marque refusé : {0}")]
    Nom(#[from] ErreurNom),
    /// Le dossier de la marque existe déjà.
    #[error("une marque occupe déjà le dossier « {} »", .0.display())]
    DejaExistante(PathBuf),
    /// La fiche ne respecte pas les règles du format ; une phrase par problème.
    #[error("la fiche de marque est invalide : {}", .0.join(" ; "))]
    FicheInvalide(Vec<String>),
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

fn io(contexte: impl Into<String>) -> impl FnOnce(std::io::Error) -> ErreurMarque {
    let contexte = contexte.into();
    move |source| ErreurMarque::Io { contexte, source }
}

/// Lettre sans accent (en minuscules) qui remplace `c`, pour les lettres latines courantes.
fn sans_accent(c: char) -> Option<&'static str> {
    Some(match c {
        'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' | 'ā' => "a",
        'æ' => "ae",
        'ç' | 'ć' | 'č' => "c",
        'è' | 'é' | 'ê' | 'ë' | 'ē' | 'ė' | 'ę' => "e",
        'ì' | 'í' | 'î' | 'ï' | 'ī' => "i",
        'ñ' | 'ń' => "n",
        'ò' | 'ó' | 'ô' | 'õ' | 'ö' | 'ø' | 'ō' => "o",
        'œ' => "oe",
        'ù' | 'ú' | 'û' | 'ü' | 'ū' => "u",
        'ý' | 'ÿ' => "y",
        'ß' => "ss",
        'ł' => "l",
        'š' | 'ś' => "s",
        'ž' | 'ź' | 'ż' => "z",
        _ => return None,
    })
}

/// Nom de dossier d'une marque, dérivé de son nom : minuscules, accents retirés, tout ce qui n'est
/// pas une lettre ou un chiffre devient `-` (sans doublon ni tiret en bord). Ex. « Atelier Lumen »
/// donne `atelier-lumen`.
///
/// # Erreurs
///
/// Aucune lettre ni chiffre exploitable dans le nom, ou nom réservé par Windows (`con`, `nul`…).
pub fn slug(nom: &str) -> Result<String, ErreurNom> {
    let mut sortie = String::new();
    let mut tiret_en_attente = false;
    for c in nom.chars().flat_map(char::to_lowercase) {
        let morceau = match sans_accent(c) {
            Some(m) => m.to_string(),
            None if c.is_ascii_alphanumeric() => c.to_string(),
            None => String::new(),
        };
        if morceau.is_empty() {
            tiret_en_attente = !sortie.is_empty();
        } else {
            if tiret_en_attente {
                sortie.push('-');
                tiret_en_attente = false;
            }
            sortie.push_str(&morceau);
        }
    }
    sortie.truncate(LONGUEUR_MAX_SLUG);
    let sortie = sortie.trim_end_matches('-').to_string();
    if sortie.is_empty() {
        return Err(ErreurNom::Vide);
    }
    nom_de_dossier_sur(&sortie)
}

/// Met une couleur hexadécimale sous la forme `#rrggbb` en minuscules. Accepte `#rgb` et les
/// majuscules. `None` si ce n'est pas une couleur hexadécimale.
pub fn normaliser_hex(hex: &str) -> Option<String> {
    let chiffres = hex.trim().strip_prefix('#')?;
    if !chiffres.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let chiffres = chiffres.to_ascii_lowercase();
    match chiffres.len() {
        6 => Some(format!("#{chiffres}")),
        3 => {
            let developpe: String = chiffres.chars().flat_map(|c| [c, c]).collect();
            Some(format!("#{developpe}"))
        }
        _ => None,
    }
}

/// Dit si `chemin` convient comme chemin relatif au dossier de la marque : non vide, ni absolu
/// (ni `C:\`), ni `..`, ni caractère de contrôle. Les deux séparateurs sont acceptés.
pub fn chemin_relatif_sur(chemin: &str) -> bool {
    if chemin.trim().is_empty()
        || chemin.chars().any(char::is_control)
        || chemin.starts_with(['/', '\\'])
        || chemin.contains(':')
    {
        return false;
    }
    chemin
        .split(['/', '\\'])
        .all(|morceau| morceau != ".." && !morceau.is_empty())
}

/// Ligne de la liste des marques.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct ResumeMarque {
    /// Nom du dossier de la marque, dans le dossier `marques/`.
    pub dossier: String,
    /// Nom affiché ; à défaut (fiche illisible), le nom du dossier.
    pub nom: String,
    pub nb_couleurs: usize,
    /// Règles actives seulement.
    pub nb_regles_actives: usize,
    /// Pourquoi la fiche est illisible, si elle l'est.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub erreur: Option<String>,
}

impl Marque {
    /// Fiche vide portant `nom`.
    pub fn nouvelle(nom: impl Into<String>) -> Self {
        Self {
            version: VERSION_MARQUE,
            nom: nom.into(),
            couleurs: Vec::new(),
            polices: Vec::new(),
            logo: None,
            ton: None,
            voix: None,
            regles: Vec::new(),
            autres: Map::new(),
        }
    }

    /// Vérifie la fiche. Renvoie une phrase par problème trouvé.
    pub fn valider(&self) -> Result<(), Vec<String>> {
        let mut p = Vec::new();
        if self.nom.trim().is_empty() {
            p.push("le nom de la marque est vide".to_string());
        }
        if self.couleurs.len() > COULEURS_MAX {
            p.push(format!(
                "{} couleurs, {COULEURS_MAX} au maximum",
                self.couleurs.len()
            ));
        }
        for c in &self.couleurs {
            if normaliser_hex(&c.hex).is_none() {
                p.push(format!(
                    "la couleur « {} » a une valeur invalide : « {} » (attendu #rrggbb)",
                    c.nom, c.hex
                ));
            }
        }
        if self.polices.len() > POLICES_MAX {
            p.push(format!(
                "{} polices, {POLICES_MAX} au maximum",
                self.polices.len()
            ));
        }
        for police in &self.polices {
            if police.famille.trim().is_empty() {
                p.push("une police n'a pas de nom de famille".to_string());
            }
            for f in &police.fichiers {
                verifier_chemin(
                    &mut p,
                    &format!("fichier de la police « {} »", police.famille),
                    f,
                );
            }
        }
        if let Some(logo) = &self.logo {
            verifier_chemin(&mut p, "logo", logo);
        }
        if self.regles.len() > REGLES_MAX {
            p.push(format!(
                "{} règles, {REGLES_MAX} au maximum",
                self.regles.len()
            ));
        }
        for (i, r) in self.regles.iter().enumerate() {
            if self.regles[..i].iter().any(|autre| autre.id == r.id) {
                p.push(format!("l'identifiant de règle « {} » est en double", r.id));
            }
            if r.texte.trim().is_empty() {
                p.push(format!("la règle « {} » est vide", r.id));
            }
            if let OrigineRegle::Charte {
                document: Some(d), ..
            } = &r.origine
            {
                verifier_chemin(
                    &mut p,
                    &format!("document de charte de la règle « {} »", r.id),
                    d,
                );
            }
        }
        if p.is_empty() {
            Ok(())
        } else {
            Err(p)
        }
    }

    /// Met les couleurs sous la forme `#rrggbb` en minuscules (celles qui ne sont pas des
    /// couleurs sont laissées telles quelles, `valider` les signale).
    pub fn normaliser(&mut self) {
        for c in &mut self.couleurs {
            if let Some(hex) = normaliser_hex(&c.hex) {
                c.hex = hex;
            }
        }
    }

    /// Ajoute une règle active, avec l'identifiant `r<max + 1>`, et la renvoie.
    pub fn ajouter_regle(&mut self, texte: impl Into<String>, origine: OrigineRegle) -> &Regle {
        let suivant = self
            .regles
            .iter()
            .filter_map(|r| r.id.strip_prefix('r')?.parse::<u64>().ok())
            .max()
            .map_or(1, |m| m + 1);
        self.regles.push(Regle {
            id: format!("r{suivant}"),
            texte: texte.into().trim().to_string(),
            origine,
            active: true,
            ajoutee_le: OffsetDateTime::now_utc(),
        });
        &self.regles[self.regles.len() - 1]
    }

    /// Active ou désactive une règle. `false` si l'identifiant n'existe pas.
    pub fn activer_regle(&mut self, id: &str, active: bool) -> bool {
        match self.regles.iter_mut().find(|r| r.id == id) {
            Some(r) => {
                r.active = active;
                true
            }
            None => false,
        }
    }

    /// Retire une règle et la renvoie. `None` si l'identifiant n'existe pas.
    pub fn retirer_regle(&mut self, id: &str) -> Option<Regle> {
        let position = self.regles.iter().position(|r| r.id == id)?;
        Some(self.regles.remove(position))
    }

    /// Les règles actives, dans l'ordre de la fiche.
    pub fn regles_actives(&self) -> impl Iterator<Item = &Regle> {
        self.regles.iter().filter(|r| r.active)
    }

    /// La fiche en français lisible, pour l'agent (outil `marque_lire`). Seules les règles
    /// actives y figurent.
    pub fn texte_pour_agent(&self) -> String {
        let mut t = format!("Marque : {}\n", self.nom);
        if !self.couleurs.is_empty() {
            t.push_str("Couleurs :\n");
            for c in &self.couleurs {
                t.push_str(&format!("- {} {} ({})\n", c.nom, c.hex, role_texte(c.role)));
            }
        }
        if !self.polices.is_empty() {
            t.push_str("Polices :\n");
            for p in &self.polices {
                t.push_str(&format!("- {} ({})", p.famille, usage_texte(p.usage)));
                if !p.fichiers.is_empty() {
                    t.push_str(&format!(" : {}", p.fichiers.join(", ")));
                }
                t.push('\n');
            }
        }
        if let Some(logo) = &self.logo {
            t.push_str(&format!("Logo : {logo}\n"));
        }
        if let Some(ton) = &self.ton {
            t.push_str(&format!("Ton : {ton}\n"));
        }
        if let Some(v) = &self.voix {
            t.push_str(&format!("Voix : {}, {}\n", v.nom, v.fournisseur));
        }
        t.push_str("Règles à respecter avant chaque rendu :");
        let mut aucune = true;
        for r in self.regles_actives() {
            aucune = false;
            t.push_str(&format!(
                "\n- [{}] {} ({})",
                r.id,
                r.texte,
                origine_courte(&r.origine)
            ));
        }
        if aucune {
            t.push_str(" aucune.");
        }
        t.push('\n');
        t
    }
}

fn verifier_chemin(problemes: &mut Vec<String>, quoi: &str, chemin: &str) {
    if !chemin_relatif_sur(chemin) {
        problemes.push(format!(
            "{quoi} : « {chemin} » doit être un chemin relatif au dossier de la marque, sans « .. »"
        ));
    }
}

fn role_texte(r: RoleCouleur) -> &'static str {
    match r {
        RoleCouleur::Fond => "fond",
        RoleCouleur::Texte => "texte",
        RoleCouleur::Accent => "accent",
        RoleCouleur::Second => "secondaire",
        RoleCouleur::Autre => "autre",
    }
}

fn usage_texte(u: UsagePolice) -> &'static str {
    match u {
        UsagePolice::Titres => "titres",
        UsagePolice::Texte => "texte",
        UsagePolice::Autre => "autre usage",
    }
}

fn origine_courte(o: &OrigineRegle) -> String {
    match o {
        OrigineRegle::Charte { document, page } => {
            let mut s = "lue dans la charte".to_string();
            if let Some(d) = document {
                s.push_str(&format!(" ({d})"));
            }
            if let Some(p) = page {
                s.push_str(&format!(", page {p}"));
            }
            s
        }
        OrigineRegle::Appris { projet } => format!("apprise dans « {projet} »"),
        OrigineRegle::Manuelle => "écrite à la main".to_string(),
    }
}

/// Lit le `marque.json` d'un dossier de marque. La lecture est tolérante : une fiche hors bornes
/// se lit, c'est l'écriture qui la refuse.
///
/// # Erreurs
///
/// Fichier absent, JSON invalide (avec ligne et colonne), contenu incorrect, ou version plus
/// récente que celle prise en charge.
pub fn lire(dossier_marque: impl AsRef<Path>) -> Result<Marque, ErreurMarque> {
    let dossier = dossier_marque.as_ref();
    let chemin = dossier.join(FICHIER_MARQUE);
    let texte = match fs::read_to_string(&chemin) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return Err(ErreurMarque::FichierAbsent(dossier.to_path_buf()))
        }
        Err(e) => return Err(io(format!("lecture de {}", chemin.display()))(e)),
    };
    let valeur: Value = serde_json::from_str(&texte).map_err(|e| ErreurMarque::JsonInvalide {
        ligne: e.line(),
        colonne: e.column(),
        message: e.to_string(),
    })?;
    let version = match valeur.get("version") {
        None => u64::from(VERSION_MARQUE),
        Some(v) => v.as_u64().ok_or_else(|| {
            ErreurMarque::ContenuInvalide("« version » doit être un entier positif".into())
        })?,
    };
    if version > u64::from(VERSION_MARQUE) {
        return Err(ErreurMarque::VersionFuture {
            trouvee: version,
            prise_en_charge: VERSION_MARQUE,
        });
    }
    serde_json::from_value(valeur).map_err(|e| ErreurMarque::ContenuInvalide(e.to_string()))
}

/// Écrit `marque.json` dans `dossier_marque`, de façon atomique (fichier temporaire dans le même
/// dossier, puis renommage). Normalise les couleurs et refuse une fiche invalide.
///
/// # Erreurs
///
/// [`ErreurMarque::FicheInvalide`] ou erreur disque.
pub fn ecrire(dossier_marque: impl AsRef<Path>, marque: &Marque) -> Result<(), ErreurMarque> {
    let dossier = dossier_marque.as_ref();
    let mut marque = marque.clone();
    marque.normaliser();
    marque.valider().map_err(ErreurMarque::FicheInvalide)?;
    let mut texte = serde_json::to_string_pretty(&marque)
        .map_err(|e| ErreurMarque::ContenuInvalide(e.to_string()))?;
    texte.push('\n');
    let contexte = format!("écriture de {}", dossier.join(FICHIER_MARQUE).display());
    let mut temporaire = tempfile::NamedTempFile::new_in(dossier).map_err(io(contexte.clone()))?;
    temporaire
        .write_all(texte.as_bytes())
        .and_then(|()| temporaire.as_file().sync_all())
        .map_err(io(contexte.clone()))?;
    temporaire
        .persist(dossier.join(FICHIER_MARQUE))
        .map_err(|e| io(contexte)(e.error))?;
    Ok(())
}

/// Crée une marque : le dossier `dossier_marques/<slug>/` avec `charte/`, `polices/` et
/// `marque.json`. Crée `dossier_marques` s'il manque. Renvoie le chemin de la marque et sa fiche.
///
/// # Erreurs
///
/// Nom inutilisable (voir [`slug`]), dossier déjà occupé (rien n'est écrasé, pas de suffixe
/// automatique : la personne choisit un autre nom), ou erreur disque.
pub fn creer(
    dossier_marques: impl AsRef<Path>,
    nom: &str,
) -> Result<(PathBuf, Marque), ErreurMarque> {
    let nom = nom.trim();
    let dossier = slug(nom)?;
    let parent = dossier_marques.as_ref();
    fs::create_dir_all(parent).map_err(io(format!("création du dossier {}", parent.display())))?;
    let chemin = parent.join(&dossier);
    if chemin.exists() {
        return Err(ErreurMarque::DejaExistante(chemin));
    }
    // `create_dir` (et non `create_dir_all`) échoue si le dossier apparaît entre-temps.
    fs::create_dir(&chemin).map_err(|e| {
        if e.kind() == std::io::ErrorKind::AlreadyExists {
            ErreurMarque::DejaExistante(chemin.clone())
        } else {
            io(format!("création du dossier {}", chemin.display()))(e)
        }
    })?;
    // Le dossier vient d'être créé par nous : si une étape échoue, on le retire.
    let marque = Marque::nouvelle(nom);
    if let Err(e) = remplir(&chemin, &marque) {
        let _ = fs::remove_dir_all(&chemin);
        return Err(e);
    }
    Ok((chemin, marque))
}

fn remplir(chemin: &Path, marque: &Marque) -> Result<(), ErreurMarque> {
    for sous in [DOSSIER_CHARTE, DOSSIER_POLICES] {
        let d = chemin.join(sous);
        fs::create_dir(&d).map_err(io(format!("création du dossier {}", d.display())))?;
    }
    ecrire(chemin, marque)
}

/// Liste les marques de `dossier_marques`, triées par nom. Ignore les fichiers, les dossiers
/// cachés (nom commençant par `.`) et les dossiers sans `marque.json`. Une fiche illisible est
/// listée avec son erreur. Un dossier `marques/` absent donne une liste vide.
pub fn lister(dossier_marques: impl AsRef<Path>) -> Vec<ResumeMarque> {
    let Ok(entrees) = fs::read_dir(dossier_marques.as_ref()) else {
        return Vec::new();
    };
    let mut marques: Vec<ResumeMarque> = entrees
        .filter_map(Result::ok)
        .filter_map(|e| {
            let dossier = e.file_name().to_string_lossy().into_owned();
            let chemin = e.path();
            if dossier.starts_with('.')
                || !chemin.is_dir()
                || !chemin.join(FICHIER_MARQUE).is_file()
            {
                return None;
            }
            Some(match lire(&chemin) {
                Ok(m) => ResumeMarque {
                    nb_couleurs: m.couleurs.len(),
                    nb_regles_actives: m.regles_actives().count(),
                    nom: m.nom,
                    dossier,
                    erreur: None,
                },
                Err(err) => ResumeMarque {
                    nom: dossier.clone(),
                    dossier,
                    nb_couleurs: 0,
                    nb_regles_actives: 0,
                    erreur: Some(err.to_string()),
                },
            })
        })
        .collect();
    marques.sort_by_key(|m| (m.nom.to_lowercase(), m.dossier.clone()));
    marques
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn marque_complete() -> Marque {
        let mut m = Marque::nouvelle("Atelier Lumen");
        m.couleurs = vec![
            Couleur {
                nom: "Bleu nuit".into(),
                hex: "#0a1b2c".into(),
                role: RoleCouleur::Fond,
            },
            Couleur {
                nom: "Ambre".into(),
                hex: "#e9a23b".into(),
                role: RoleCouleur::Accent,
            },
        ];
        m.polices = vec![Police {
            famille: "IBM Plex Sans".into(),
            usage: UsagePolice::Texte,
            fichiers: vec!["polices/Plex-Regular.woff2".into()],
        }];
        m.logo = Some("logo.svg".into());
        m.ton = Some("Chaleureux, direct".into());
        m.voix = Some(Voix {
            fournisseur: "Google Gemini TTS".into(),
            nom: "Algieba".into(),
        });
        m.ajouter_regle("Jamais de rouge", OrigineRegle::Manuelle);
        m
    }

    fn erreurs(m: &Marque) -> String {
        m.valider().unwrap_err().join(" | ")
    }

    #[test]
    fn aller_retour_json() {
        let t = tempfile::tempdir().unwrap();
        let mut m = marque_complete();
        m.ajouter_regle(
            "Logo en haut à droite",
            OrigineRegle::Charte {
                document: Some("charte/charte.pdf".into()),
                page: Some(6),
            },
        );
        m.ajouter_regle(
            "Sous-titres en bas",
            OrigineRegle::Appris {
                projet: "Campagne printemps".into(),
            },
        );
        ecrire(t.path(), &m).unwrap();
        assert_eq!(lire(t.path()).unwrap(), m);
        let brut = fs::read_to_string(t.path().join(FICHIER_MARQUE)).unwrap();
        assert!(brut.ends_with("}\n"));
        assert!(brut.contains("\"role\": \"fond\""));
        assert!(brut.contains("\"genre\": \"charte\""));
        // Pas de fichier temporaire oublié.
        assert_eq!(fs::read_dir(t.path()).unwrap().count(), 1);
    }

    #[test]
    fn champs_inconnus_conserves() {
        let t = tempfile::tempdir().unwrap();
        fs::write(
            t.path().join(FICHIER_MARQUE),
            r#"{"version":1,"nom":"x","futur":{"a":[1,2]},"note":"main"}"#,
        )
        .unwrap();
        let m = lire(t.path()).unwrap();
        assert_eq!(m.autres["note"], json!("main"));
        ecrire(t.path(), &m).unwrap();
        let v: Value =
            serde_json::from_str(&fs::read_to_string(t.path().join(FICHIER_MARQUE)).unwrap())
                .unwrap();
        assert_eq!(v["futur"], json!({"a":[1,2]}));
        assert_eq!(v["note"], json!("main"));
    }

    #[test]
    fn fichier_minimal_prend_les_defauts() {
        let t = tempfile::tempdir().unwrap();
        fs::write(t.path().join(FICHIER_MARQUE), r#"{"nom":"x"}"#).unwrap();
        let m = lire(t.path()).unwrap();
        assert_eq!(m, Marque::nouvelle("x"));
    }

    #[test]
    fn erreurs_de_lecture() {
        let t = tempfile::tempdir().unwrap();
        assert!(matches!(
            lire(t.path()).unwrap_err(),
            ErreurMarque::FichierAbsent(_)
        ));
        let f = t.path().join(FICHIER_MARQUE);
        fs::write(&f, "{\n  \"nom\": ").unwrap();
        assert!(matches!(
            lire(t.path()).unwrap_err(),
            ErreurMarque::JsonInvalide { ligne: 2, .. }
        ));
        fs::write(&f, r#"{"version":1}"#).unwrap();
        assert!(matches!(
            lire(t.path()).unwrap_err(),
            ErreurMarque::ContenuInvalide(_)
        ));
        fs::write(&f, r#"{"version":2,"nom":"x"}"#).unwrap();
        let e = lire(t.path()).unwrap_err();
        assert!(matches!(e, ErreurMarque::VersionFuture { trouvee: 2, .. }));
        assert!(e.to_string().contains("plus récente"));
    }

    #[test]
    fn slug_accents_espaces_et_speciaux() {
        assert_eq!(slug("Atelier Lumen").unwrap(), "atelier-lumen");
        assert_eq!(slug("  Café  de l'Été !  ").unwrap(), "cafe-de-l-ete");
        assert_eq!(slug("Œuvre – Straße").unwrap(), "oeuvre-strasse");
        assert_eq!(slug("A/B:C*D?").unwrap(), "a-b-c-d");
        assert_eq!(slug("Marque 2").unwrap(), "marque-2");
        assert_eq!(slug("__x__").unwrap(), "x");
        let long = slug(&"ab ".repeat(100)).unwrap();
        assert!(long.len() <= LONGUEUR_MAX_SLUG);
        assert!(!long.ends_with('-'));
    }

    #[test]
    fn slug_refuse_vide_et_reserves() {
        assert_eq!(slug("").unwrap_err(), ErreurNom::Vide);
        assert_eq!(slug(" ?! ").unwrap_err(), ErreurNom::Vide);
        assert_eq!(slug("日本").unwrap_err(), ErreurNom::Vide);
        assert!(matches!(slug("CON").unwrap_err(), ErreurNom::NomReserve(_)));
        assert!(matches!(
            slug("Com1").unwrap_err(),
            ErreurNom::NomReserve(_)
        ));
        assert_eq!(slug("console").unwrap(), "console");
    }

    #[test]
    fn creer_lire_ecrire() {
        let t = tempfile::tempdir().unwrap();
        let marques = t.path().join("marques");
        let (chemin, m) = creer(&marques, "  Atelier Lumen ").unwrap();
        assert_eq!(chemin, marques.join("atelier-lumen"));
        assert_eq!(m.nom, "Atelier Lumen");
        assert!(chemin.join(DOSSIER_CHARTE).is_dir());
        assert!(chemin.join(DOSSIER_POLICES).is_dir());
        assert_eq!(lire(&chemin).unwrap(), m);

        let mut m2 = m.clone();
        m2.ton = Some("Sobre".into());
        ecrire(&chemin, &m2).unwrap();
        assert_eq!(lire(&chemin).unwrap().ton.as_deref(), Some("Sobre"));
    }

    #[test]
    fn creer_refuse_un_dossier_existant() {
        let t = tempfile::tempdir().unwrap();
        creer(t.path(), "Lumen").unwrap();
        let e = creer(t.path(), "LUMEN !").unwrap_err();
        assert!(matches!(e, ErreurMarque::DejaExistante(_)));
        assert!(e.to_string().contains("lumen"));
        assert!(matches!(
            creer(t.path(), "***").unwrap_err(),
            ErreurMarque::Nom(ErreurNom::Vide)
        ));
    }

    #[test]
    fn ecrire_normalise_et_refuse_l_invalide() {
        let t = tempfile::tempdir().unwrap();
        let mut m = marque_complete();
        m.couleurs[0].hex = "#ABC".into();
        m.couleurs[1].hex = " #E9A23B ".into();
        ecrire(t.path(), &m).unwrap();
        let lue = lire(t.path()).unwrap();
        assert_eq!(lue.couleurs[0].hex, "#aabbcc");
        assert_eq!(lue.couleurs[1].hex, "#e9a23b");

        m.logo = Some("../logo.svg".into());
        let e = ecrire(t.path(), &m).unwrap_err();
        assert!(matches!(e, ErreurMarque::FicheInvalide(_)));
        // La fiche précédente est intacte.
        assert_eq!(lire(t.path()).unwrap().logo.as_deref(), Some("logo.svg"));
    }

    #[test]
    fn lister_trie_et_signale_les_fiches_illisibles() {
        let t = tempfile::tempdir().unwrap();
        assert!(lister(t.path().join("absent")).is_empty());
        let (a, _) = creer(t.path(), "zèbre").unwrap();
        let (b, mut mb) = creer(t.path(), "Abeille").unwrap();
        mb.couleurs = marque_complete().couleurs;
        mb.ajouter_regle("R1", OrigineRegle::Manuelle);
        mb.ajouter_regle("R2", OrigineRegle::Manuelle);
        mb.activer_regle("r2", false);
        ecrire(&b, &mb).unwrap();
        assert!(a.exists());
        // Ignorés : dossier caché, dossier sans fiche, fichier.
        fs::create_dir(t.path().join(".cache")).unwrap();
        fs::write(t.path().join(".cache").join(FICHIER_MARQUE), "{}").unwrap();
        fs::create_dir(t.path().join("vide")).unwrap();
        fs::write(t.path().join("notes.txt"), "x").unwrap();
        // Illisible : listée avec son erreur.
        fs::create_dir(t.path().join("cassee")).unwrap();
        fs::write(t.path().join("cassee").join(FICHIER_MARQUE), "{").unwrap();

        let l = lister(t.path());
        let noms: Vec<_> = l.iter().map(|r| r.dossier.as_str()).collect();
        assert_eq!(noms, ["abeille", "cassee", "zebre"]);
        assert_eq!(l[0].nom, "Abeille");
        assert_eq!(l[0].nb_couleurs, 2);
        assert_eq!(l[0].nb_regles_actives, 1);
        assert_eq!(l[0].erreur, None);
        assert!(l[1].erreur.as_deref().unwrap().contains("invalide"));
        assert_eq!(l[1].nom, "cassee");
        assert_eq!(l[2].nom, "zèbre");
    }

    #[test]
    fn hex_normalise() {
        assert_eq!(normaliser_hex("#E9A23B").as_deref(), Some("#e9a23b"));
        assert_eq!(normaliser_hex("#fA0").as_deref(), Some("#ffaa00"));
        for faux in ["e9a23b", "#e9a23", "#e9a23bff", "#ggg", "", "#", "rouge"] {
            assert_eq!(normaliser_hex(faux), None, "{faux}");
        }
    }

    #[test]
    fn validation_des_couleurs_et_des_bornes() {
        assert!(marque_complete().valider().is_ok());

        let mut m = marque_complete();
        m.nom = "  ".into();
        m.couleurs[0].hex = "bleu".into();
        let e = erreurs(&m);
        assert!(e.contains("nom de la marque est vide"));
        assert!(e.contains("Bleu nuit"));

        let mut m = marque_complete();
        let c = m.couleurs[0].clone();
        m.couleurs = vec![c; COULEURS_MAX];
        assert!(m.valider().is_ok());
        m.couleurs.push(m.couleurs[0].clone());
        assert!(erreurs(&m).contains("couleurs, 10 au maximum"));

        let mut m = marque_complete();
        m.polices = vec![m.polices[0].clone(); POLICES_MAX + 1];
        assert!(erreurs(&m).contains("polices, 6 au maximum"));

        let mut m = Marque::nouvelle("x");
        for _ in 0..=REGLES_MAX {
            m.ajouter_regle("r", OrigineRegle::Manuelle);
        }
        assert!(erreurs(&m).contains("règles, 100 au maximum"));
    }

    #[test]
    fn validation_des_chemins() {
        for mauvais in [
            "../x.svg",
            "a/../../x",
            "/etc/passwd",
            "\\x.svg",
            "C:\\x.svg",
            "C:/x.svg",
            "a//b",
            "",
        ] {
            let mut m = marque_complete();
            m.logo = Some(mauvais.into());
            assert!(erreurs(&m).contains("logo"), "{mauvais}");
        }
        let mut m = marque_complete();
        m.logo = Some("images/logo.svg".into());
        assert!(m.valider().is_ok());

        let mut m = marque_complete();
        m.polices[0].fichiers.push("../Plex.woff2".into());
        assert!(erreurs(&m).contains("fichier de la police"));

        let mut m = marque_complete();
        m.ajouter_regle(
            "x",
            OrigineRegle::Charte {
                document: Some("/home/x.pdf".into()),
                page: None,
            },
        );
        assert!(erreurs(&m).contains("document de charte"));
    }

    #[test]
    fn ids_de_regle() {
        let mut m = Marque::nouvelle("x");
        assert_eq!(m.ajouter_regle("a", OrigineRegle::Manuelle).id, "r1");
        assert_eq!(m.ajouter_regle("b", OrigineRegle::Manuelle).id, "r2");
        assert_eq!(m.ajouter_regle("c", OrigineRegle::Manuelle).id, "r3");
        // Retirer une règle du milieu ne fait pas réutiliser son identifiant.
        assert_eq!(m.retirer_regle("r2").unwrap().texte, "b");
        assert!(m.retirer_regle("r2").is_none());
        assert_eq!(m.ajouter_regle("d", OrigineRegle::Manuelle).id, "r4");
        assert!(m.valider().is_ok());

        assert!(m.activer_regle("r1", false));
        assert!(!m.activer_regle("r9", false));
        let actives: Vec<_> = m.regles_actives().map(|r| r.id.as_str()).collect();
        assert_eq!(actives, ["r3", "r4"]);

        // Identifiants libres (« a », « r7 ») : le suivant part du plus grand `r<n>`.
        m.regles[0].id = "a".into();
        m.regles[1].id = "r7".into();
        assert_eq!(m.ajouter_regle("e", OrigineRegle::Manuelle).id, "r8");

        m.regles[0].id = "r7".into();
        assert!(erreurs(&m).contains("« r7 » est en double"));
    }

    #[test]
    fn texte_pour_agent_ne_garde_que_les_regles_actives() {
        let mut m = marque_complete();
        m.ajouter_regle(
            "Logo en haut à droite",
            OrigineRegle::Charte {
                document: None,
                page: Some(6),
            },
        );
        m.ajouter_regle(
            "Sous-titres en bas",
            OrigineRegle::Appris {
                projet: "Campagne printemps".into(),
            },
        );
        m.ajouter_regle("Pas de musique forte", OrigineRegle::Manuelle);
        m.activer_regle("r3", false);
        let t = m.texte_pour_agent();
        assert!(t.starts_with("Marque : Atelier Lumen\n"));
        assert!(t.contains("- Bleu nuit #0a1b2c (fond)"));
        assert!(t.contains("- IBM Plex Sans (texte) : polices/Plex-Regular.woff2"));
        assert!(t.contains("Logo : logo.svg"));
        assert!(t.contains("Ton : Chaleureux, direct"));
        assert!(t.contains("Voix : Algieba, Google Gemini TTS"));
        assert!(t.contains("Règles à respecter avant chaque rendu :"));
        assert!(t.contains("Jamais de rouge (écrite à la main)"));
        assert!(t.contains("Logo en haut à droite (lue dans la charte, page 6)"));
        assert!(!t.contains("apprise dans"));
        assert!(!t.contains("Sous-titres en bas"));
        assert!(t.contains("Pas de musique forte"));

        let vide = Marque::nouvelle("Vide").texte_pour_agent();
        assert_eq!(
            vide,
            "Marque : Vide\nRègles à respecter avant chaque rendu : aucune.\n"
        );
    }

    #[test]
    fn origine_appris_dans_le_texte() {
        let mut m = Marque::nouvelle("x");
        m.ajouter_regle(
            "Titres courts",
            OrigineRegle::Appris {
                projet: "Campagne printemps".into(),
            },
        );
        assert!(m
            .texte_pour_agent()
            .contains("apprise dans « Campagne printemps »"));
    }
}
