//! Les templates : `<dossier de travail>/templates/<nom>/template.json`, seule source de vérité de la fiche.
//!
//! Un template est un dossier (règle « tout est un dossier ») : la structure d'une vidéo qui a marché,
//! qu'on rouvre avec un nouveau contenu. Il se propose, il ne s'impose jamais : l'agent le lit pour savoir
//! quoi remplacer, et signale ce qui ne rentre pas au lieu de le forcer.
//!
//! ```text
//! templates/<nom>/
//!   template.json   fiche : nom, description, formats, emplacements (ce qui change), notes
//!   scenes/         les compositions, copiées telles quelles dans chaque nouveau projet
//!   apercu.png      aperçu, fourni par l'appelant (facultatif)
//!   exemples/       exemples de contenu, à la main (facultatif)
//! ```
//!
//! Ce qui est copié depuis un projet : seulement `scenes/`. Ni `rendus/`, ni `sources/`, ni `proxys/`,
//! ni `transcriptions/`, ni `.champ/` : ce sont les médias et les résultats de la vidéo d'origine, pas sa
//! structure. Les compositions citent la marque par `../../marque/…` ; le template ne garde que le nom du
//! dossier de la marque d'origine (`marque`) : le projet créé recopie **sa** marque dans `marque/`.
//!
//! Les champs inconnus de `template.json` sont conservés à la réécriture, comme pour `projet.json`.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use time::OffsetDateTime;

use crate::marques::{chemin_relatif_sur, slug};
use crate::projet::{self, nom_de_dossier_sur, ErreurNom, ErreurProjet, Format};

/// Nom du dossier des templates dans le dossier de travail.
pub const DOSSIER_TEMPLATES: &str = "templates";
/// Nom du fichier de la fiche.
pub const FICHIER_TEMPLATE: &str = "template.json";
/// Dossier des compositions, dans le template comme dans le projet.
pub const DOSSIER_SCENES: &str = "scenes";
/// Dossier facultatif d'exemples de contenu.
pub const DOSSIER_EXEMPLES: &str = "exemples";
/// Nom du fichier d'aperçu.
pub const FICHIER_APERCU: &str = "apercu.png";
/// Version actuelle du schéma de `template.json`.
pub const VERSION_TEMPLATE: u32 = 1;
/// Nombre maximal d'emplacements d'un template.
pub const EMPLACEMENTS_MAX: usize = 200;

/// Ce que contient un emplacement.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub enum GenreEmplacement {
    /// Un texte (titre, légende, citation).
    Texte,
    /// Un média (image, vidéo, son, logo).
    Media,
    /// Une durée (d'une scène, d'un plan).
    Duree,
}

/// Une chose qui change d'une fois à l'autre.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct Emplacement {
    /// Identifiant stable dans le template (ex. `titre`, `photo-1`).
    pub id: String,
    pub genre: GenreEmplacement,
    /// Ce qu'on met là, en une phrase (ex. « Titre de l'épisode, 40 caractères au plus »).
    pub description: String,
    /// Où c'est : fichier relatif au template, puis au besoin un sélecteur ou un attribut, séparés par
    /// une virgule (ex. `scenes/16x9/index.html, #titre`).
    pub ou: String,
    /// Valeur du template d'origine, pour donner l'ordre de grandeur.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub exemple: Option<String>,
}

fn version_template() -> u32 {
    VERSION_TEMPLATE
}

/// Contenu de `template.json`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct Template {
    #[serde(default = "version_template")]
    pub version: u32,
    /// Nom affiché (le dossier porte un nom de fichier dérivé, voir `slug`).
    pub nom: String,
    #[serde(default)]
    pub description: String,
    /// Formats des compositions du template.
    #[serde(default)]
    pub formats: Vec<Format>,
    /// Dossier (dans `marques/`) de la marque du projet d'origine, à titre d'indication : le projet créé
    /// en recopie la marque si elle existe encore.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub marque: Option<String>,
    /// Ce qui change d'une fois à l'autre.
    #[serde(default)]
    pub emplacements: Vec<Emplacement>,
    /// Notes libres (conseils, pièges, ce qui a marché).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub notes: Option<String>,
    /// Date de création, en RFC 3339.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "time::serde::rfc3339::option"
    )]
    #[cfg_attr(feature = "ts", ts(type = "string", optional))]
    pub cree_le: Option<OffsetDateTime>,
    /// Nom du projet dont le template est tiré, s'il l'est.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub depuis_projet: Option<String>,
    /// Champs inconnus, conservés tels quels à la réécriture.
    #[serde(flatten)]
    #[cfg_attr(feature = "ts", ts(skip))]
    pub autres: Map<String, Value>,
}

/// Ligne de la liste des templates.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct ResumeTemplate {
    /// Nom du dossier du template, dans le dossier `templates/`.
    pub dossier: String,
    /// Nom affiché ; à défaut (fiche illisible), le nom du dossier.
    pub nom: String,
    pub description: String,
    pub formats: Vec<Format>,
    /// `apercu.png` existe.
    pub a_un_apercu: bool,
    /// Pourquoi la fiche est illisible, si elle l'est.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub erreur: Option<String>,
}

/// Erreurs de lecture, d'écriture, de création et de copie de template.
#[derive(Debug, thiserror::Error)]
pub enum ErreurTemplate {
    /// Pas de `template.json` dans le dossier.
    #[error("« {} » n'est pas un template : le fichier {FICHIER_TEMPLATE} est absent", .0.display())]
    FichierAbsent(PathBuf),
    /// Le JSON est mal formé.
    #[error("{FICHIER_TEMPLATE} est invalide à la ligne {ligne}, colonne {colonne} : {message}")]
    JsonInvalide {
        /// Ligne de l'erreur, à partir de 1.
        ligne: usize,
        /// Colonne de l'erreur, à partir de 1.
        colonne: usize,
        /// Détail donné par l'analyseur.
        message: String,
    },
    /// Le JSON est bien formé mais son contenu ne correspond pas à un template.
    #[error("{FICHIER_TEMPLATE} ne décrit pas un template valide : {0}")]
    ContenuInvalide(String),
    /// Le fichier vient d'une version plus récente de Champ Libre.
    #[error(
        "{FICHIER_TEMPLATE} est en version {trouvee}, plus récente que la version {prise_en_charge} \
         prise en charge : mettez Champ Libre à jour"
    )]
    VersionFuture {
        /// Version lue dans le fichier.
        trouvee: u64,
        /// Dernière version connue de cette copie de Champ Libre.
        prise_en_charge: u32,
    },
    /// Le nom ne donne pas un nom de dossier utilisable.
    #[error("nom de template refusé : {0}")]
    Nom(#[from] ErreurNom),
    /// Le dossier du template existe déjà.
    #[error("un template occupe déjà le dossier « {} »", .0.display())]
    DejaExistant(PathBuf),
    /// La fiche ne respecte pas les règles du format ; une phrase par problème.
    #[error("la fiche de template est invalide : {}", .0.join(" ; "))]
    FicheInvalide(Vec<String>),
    /// Le projet ou le template n'a pas de compositions à copier.
    #[error("« {} » n'a pas de dossier {DOSSIER_SCENES}/ avec des compositions", .0.display())]
    ScenesAbsentes(PathBuf),
    /// Le fichier d'aperçu n'est pas un PNG.
    #[error("« {} » n'est pas une image PNG", .0.display())]
    ApercuInvalide(PathBuf),
    /// Erreur de lecture ou de création du projet.
    #[error(transparent)]
    Projet(#[from] ErreurProjet),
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

fn io(contexte: impl Into<String>) -> impl FnOnce(std::io::Error) -> ErreurTemplate {
    let contexte = contexte.into();
    move |source| ErreurTemplate::Io { contexte, source }
}

impl Template {
    /// Fiche vide portant `nom`, créée à l'instant présent.
    pub fn nouveau(nom: impl Into<String>) -> Self {
        Self {
            version: VERSION_TEMPLATE,
            nom: nom.into(),
            description: String::new(),
            formats: Vec::new(),
            marque: None,
            emplacements: Vec::new(),
            notes: None,
            cree_le: Some(OffsetDateTime::now_utc()),
            depuis_projet: None,
            autres: Map::new(),
        }
    }

    /// Vérifie la fiche. Renvoie une phrase par problème trouvé.
    pub fn valider(&self) -> Result<(), Vec<String>> {
        let mut p = Vec::new();
        if self.nom.trim().is_empty() {
            p.push("le nom du template est vide".to_string());
        }
        if let Some(m) = &self.marque {
            if !chemin_relatif_sur(m) || m.contains(['/', '\\']) {
                p.push(format!(
                    "la marque « {m} » doit être un nom de dossier, sans chemin"
                ));
            }
        }
        if self.emplacements.len() > EMPLACEMENTS_MAX {
            p.push(format!(
                "{} emplacements, {EMPLACEMENTS_MAX} au maximum",
                self.emplacements.len()
            ));
        }
        for (i, e) in self.emplacements.iter().enumerate() {
            if e.id.trim().is_empty() {
                p.push("un emplacement n'a pas d'identifiant".to_string());
            } else if self.emplacements[..i].iter().any(|autre| autre.id == e.id) {
                p.push(format!(
                    "l'identifiant d'emplacement « {} » est en double",
                    e.id
                ));
            }
            let fichier = fichier_de(&e.ou);
            if !chemin_relatif_sur(fichier) {
                p.push(format!(
                    "emplacement « {} » : « {fichier} » doit être un chemin relatif au template, sans « .. »",
                    e.id
                ));
            }
        }
        if p.is_empty() {
            Ok(())
        } else {
            Err(p)
        }
    }

    /// Le template en français lisible, pour l'agent : ce qu'on garde, ce qui change, emplacement par
    /// emplacement, les notes, et la consigne.
    pub fn texte_pour_agent(&self) -> String {
        let mut t = format!("Template : {}\n", self.nom);
        if !self.description.trim().is_empty() {
            t.push_str(&format!("{}\n", self.description.trim()));
        }
        if !self.formats.is_empty() {
            let formats: Vec<&str> = self.formats.iter().map(|f| format_texte(*f)).collect();
            t.push_str(&format!("Formats : {}\n", formats.join(", ")));
        }
        t.push_str(&format!(
            "\nCe qu'on garde : la structure et la charte des compositions ({DOSSIER_SCENES}/)"
        ));
        if let Some(m) = &self.marque {
            t.push_str(&format!(", avec la marque « {m} » du projet d'origine"));
        }
        t.push_str(".\n");
        t.push_str("Ce qui change d'une fois à l'autre :");
        if self.emplacements.is_empty() {
            t.push_str(" rien n'est indiqué ; lis les compositions pour repérer les textes, médias et durées.");
        }
        for e in &self.emplacements {
            t.push_str(&format!(
                "\n- [{}] {} : {} (dans {})",
                e.id,
                genre_texte(e.genre),
                e.description.trim(),
                e.ou.trim()
            ));
            if let Some(ex) = e.exemple.as_deref().filter(|x| !x.trim().is_empty()) {
                t.push_str(&format!(" ; exemple d'origine : « {} »", ex.trim()));
            }
        }
        t.push('\n');
        if let Some(n) = self.notes.as_deref().filter(|n| !n.trim().is_empty()) {
            t.push_str(&format!("\nNotes :\n{}\n", n.trim()));
        }
        t.push_str(
            "\nRemplace le contenu des emplacements ; garde la structure et la charte ; si un contenu \
             ne rentre pas (texte trop long, média manquant, durée), dis-le au lieu de forcer.\n",
        );
        t
    }
}

/// La partie « fichier » d'un champ `ou` : ce qui précède la première virgule.
fn fichier_de(ou: &str) -> &str {
    ou.split(',').next().unwrap_or(ou).trim()
}

fn format_texte(f: Format) -> &'static str {
    match f {
        Format::Paysage => "16:9",
        Format::Vertical => "9:16",
        Format::Carre => "1:1",
        Format::Portrait => "4:5",
    }
}

fn genre_texte(g: GenreEmplacement) -> &'static str {
    match g {
        GenreEmplacement::Texte => "texte",
        GenreEmplacement::Media => "média",
        GenreEmplacement::Duree => "durée",
    }
}

/// Lit le `template.json` d'un dossier de template. La lecture est tolérante : une fiche qui
/// ne passe pas la validation se lit, c'est l'écriture qui la refuse.
///
/// # Erreurs
///
/// Fichier absent, JSON invalide (avec ligne et colonne), contenu incorrect, ou version plus
/// récente que celle prise en charge.
pub fn lire(dossier_template: impl AsRef<Path>) -> Result<Template, ErreurTemplate> {
    let dossier = dossier_template.as_ref();
    let chemin = dossier.join(FICHIER_TEMPLATE);
    let texte = match fs::read_to_string(&chemin) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return Err(ErreurTemplate::FichierAbsent(dossier.to_path_buf()))
        }
        Err(e) => return Err(io(format!("lecture de {}", chemin.display()))(e)),
    };
    let valeur: Value = serde_json::from_str(&texte).map_err(|e| ErreurTemplate::JsonInvalide {
        ligne: e.line(),
        colonne: e.column(),
        message: e.to_string(),
    })?;
    let version = match valeur.get("version") {
        None => u64::from(VERSION_TEMPLATE),
        Some(v) => v.as_u64().ok_or_else(|| {
            ErreurTemplate::ContenuInvalide("« version » doit être un entier positif".into())
        })?,
    };
    if version > u64::from(VERSION_TEMPLATE) {
        return Err(ErreurTemplate::VersionFuture {
            trouvee: version,
            prise_en_charge: VERSION_TEMPLATE,
        });
    }
    serde_json::from_value(valeur).map_err(|e| ErreurTemplate::ContenuInvalide(e.to_string()))
}

/// Écrit `template.json` dans `dossier_template`, de façon atomique (fichier temporaire dans le même
/// dossier, puis renommage). Refuse une fiche invalide.
///
/// # Erreurs
///
/// [`ErreurTemplate::FicheInvalide`] ou erreur disque (dont un dossier absent).
pub fn ecrire(
    dossier_template: impl AsRef<Path>,
    template: &Template,
) -> Result<(), ErreurTemplate> {
    let dossier = dossier_template.as_ref();
    template.valider().map_err(ErreurTemplate::FicheInvalide)?;
    let mut texte = serde_json::to_string_pretty(template)
        .map_err(|e| ErreurTemplate::ContenuInvalide(e.to_string()))?;
    texte.push('\n');
    let contexte = format!("écriture de {}", dossier.join(FICHIER_TEMPLATE).display());
    let mut temporaire = tempfile::NamedTempFile::new_in(dossier).map_err(io(contexte.clone()))?;
    temporaire
        .write_all(texte.as_bytes())
        .and_then(|()| temporaire.as_file().sync_all())
        .map_err(io(contexte.clone()))?;
    temporaire
        .persist(dossier.join(FICHIER_TEMPLATE))
        .map_err(|e| io(contexte)(e.error))?;
    Ok(())
}

/// Copie récursivement `source` dans `destination` (créé). Ignore les liens symboliques et les
/// éléments cachés (nom commençant par `.`). Renvoie le nombre de fichiers copiés.
fn copier_arbre(source: &Path, destination: &Path) -> Result<usize, ErreurTemplate> {
    fs::create_dir_all(destination)
        .map_err(io(format!("création du dossier {}", destination.display())))?;
    let mut copies = 0;
    let entrees = fs::read_dir(source).map_err(io(format!("lecture de {}", source.display())))?;
    for entree in entrees {
        let entree = entree.map_err(io(format!("lecture de {}", source.display())))?;
        if entree.file_name().to_string_lossy().starts_with('.') {
            continue;
        }
        let type_ = entree
            .file_type()
            .map_err(io(format!("lecture de {}", entree.path().display())))?;
        let cible = destination.join(entree.file_name());
        if type_.is_dir() {
            copies += copier_arbre(&entree.path(), &cible)?;
        } else if type_.is_file() {
            fs::copy(entree.path(), &cible).map_err(io(format!(
                "copie de {} vers {}",
                entree.path().display(),
                cible.display()
            )))?;
            copies += 1;
        }
    }
    Ok(copies)
}

/// Enregistre un projet comme template : crée `dossier_templates/<slug du nom>/` avec `template.json` et
/// une copie de `scenes/` (voir le module pour ce qui est copié). Les formats et la marque viennent de
/// `projet.json`. Crée `dossier_templates` s'il manque. Renvoie le chemin du template et sa fiche.
///
/// # Erreurs
///
/// Nom inutilisable (voir [`slug`]), dossier déjà occupé (rien n'est écrasé), fiche invalide, projet sans
/// `scenes/`, ou erreur disque. En cas d'échec, le dossier créé est retiré.
pub fn enregistrer_depuis_projet(
    dossier_templates: impl AsRef<Path>,
    dossier_projet: impl AsRef<Path>,
    nom: &str,
    description: &str,
    emplacements: Vec<Emplacement>,
    notes: Option<String>,
) -> Result<(PathBuf, Template), ErreurTemplate> {
    let nom = nom.trim();
    let dossier = slug(nom)?;
    let projet_dossier = dossier_projet.as_ref();
    let fiche_projet = projet::lire(projet_dossier)?;
    let scenes = projet_dossier.join(DOSSIER_SCENES);
    if !scenes.is_dir() {
        return Err(ErreurTemplate::ScenesAbsentes(projet_dossier.to_path_buf()));
    }
    let mut template = Template::nouveau(nom);
    template.description = description.trim().to_string();
    template.formats = fiche_projet.formats.clone();
    template.marque = fiche_projet.marque.clone();
    template.emplacements = emplacements;
    template.notes = notes.filter(|n| !n.trim().is_empty());
    template.depuis_projet = Some(fiche_projet.nom);
    template.valider().map_err(ErreurTemplate::FicheInvalide)?;

    let parent = dossier_templates.as_ref();
    fs::create_dir_all(parent).map_err(io(format!("création du dossier {}", parent.display())))?;
    let chemin = parent.join(&dossier);
    if chemin.exists() {
        return Err(ErreurTemplate::DejaExistant(chemin));
    }
    // `create_dir` (et non `create_dir_all`) échoue si le dossier apparaît entre-temps.
    fs::create_dir(&chemin).map_err(|e| {
        if e.kind() == std::io::ErrorKind::AlreadyExists {
            ErreurTemplate::DejaExistant(chemin.clone())
        } else {
            io(format!("création du dossier {}", chemin.display()))(e)
        }
    })?;
    // Le dossier vient d'être créé par nous : si une étape échoue, on le retire.
    let fait = copier_arbre(&scenes, &chemin.join(DOSSIER_SCENES))
        .and_then(|_| ecrire(&chemin, &template));
    if let Err(e) = fait {
        let _ = fs::remove_dir_all(&chemin);
        return Err(e);
    }
    Ok((chemin, template))
}

/// Copie un PNG comme `apercu.png` du template (remplace l'ancien).
///
/// # Erreurs
///
/// Le fichier n'est pas un PNG (signature) ou erreur disque.
pub fn copier_apercu(
    dossier_template: impl AsRef<Path>,
    png: impl AsRef<Path>,
) -> Result<(), ErreurTemplate> {
    const SIGNATURE: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
    let png = png.as_ref();
    let octets = fs::read(png).map_err(io(format!("lecture de {}", png.display())))?;
    if !octets.starts_with(&SIGNATURE) {
        return Err(ErreurTemplate::ApercuInvalide(png.to_path_buf()));
    }
    let cible = dossier_template.as_ref().join(FICHIER_APERCU);
    let mut temporaire = tempfile::NamedTempFile::new_in(dossier_template.as_ref())
        .map_err(io(format!("écriture de {}", cible.display())))?;
    temporaire
        .write_all(&octets)
        .map_err(io(format!("écriture de {}", cible.display())))?;
    temporaire
        .persist(&cible)
        .map_err(|e| io(format!("écriture de {}", cible.display()))(e.error))?;
    Ok(())
}

/// Liste les templates de `dossier_templates`, triés par nom. Ignore les fichiers, les dossiers cachés
/// (nom commençant par `.`) et les dossiers sans `template.json`. Une fiche illisible est listée avec son
/// erreur. Un dossier `templates/` absent donne une liste vide.
pub fn lister(dossier_templates: impl AsRef<Path>) -> Vec<ResumeTemplate> {
    let Ok(entrees) = fs::read_dir(dossier_templates.as_ref()) else {
        return Vec::new();
    };
    let mut templates: Vec<ResumeTemplate> = entrees
        .filter_map(Result::ok)
        .filter_map(|e| {
            let dossier = e.file_name().to_string_lossy().into_owned();
            let chemin = e.path();
            if dossier.starts_with('.')
                || !chemin.is_dir()
                || !chemin.join(FICHIER_TEMPLATE).is_file()
            {
                return None;
            }
            let a_un_apercu = chemin.join(FICHIER_APERCU).is_file();
            Some(match lire(&chemin) {
                Ok(t) => ResumeTemplate {
                    nom: if t.nom.trim().is_empty() {
                        dossier.clone()
                    } else {
                        t.nom
                    },
                    dossier,
                    description: t.description,
                    formats: t.formats,
                    a_un_apercu,
                    erreur: None,
                },
                Err(err) => ResumeTemplate {
                    nom: dossier.clone(),
                    dossier,
                    description: String::new(),
                    formats: Vec::new(),
                    a_un_apercu,
                    erreur: Some(err.to_string()),
                },
            })
        })
        .collect();
    templates.sort_by_key(|t| (t.nom.to_lowercase(), t.dossier.clone()));
    templates
}

/// Crée un projet à partir d'un template : comme [`projet::creer_projet`] (dossier, `projet.json`,
/// sous-dossiers), puis copie `scenes/` du template. `projet.json` reçoit le champ `template` (nom du
/// dossier du template) et les `formats` du template (s'il en a). La marque n'est pas touchée : c'est à
/// l'appelant de recopier celle de la personne dans `marque/`. Renvoie le chemin du projet.
///
/// # Erreurs
///
/// Template illisible ou sans `scenes/`, nom de projet refusé, dossier déjà existant (rien n'est
/// écrasé), ou erreur disque. En cas d'échec, le dossier du projet est retiré.
pub fn creer_projet_depuis(
    dossier_template: impl AsRef<Path>,
    dossier_parent: impl AsRef<Path>,
    nom_projet: &str,
) -> Result<PathBuf, ErreurTemplate> {
    let source = dossier_template.as_ref();
    let template = lire(source)?;
    let scenes = source.join(DOSSIER_SCENES);
    if !scenes.is_dir() {
        return Err(ErreurTemplate::ScenesAbsentes(source.to_path_buf()));
    }
    let dossier_du_template = source
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .ok_or_else(|| ErreurTemplate::ContenuInvalide("dossier de template illisible".into()))?;
    nom_de_dossier_sur(nom_projet)?;
    let (chemin, mut fiche) = projet::creer_projet(dossier_parent, nom_projet)?;
    let fait = (|| -> Result<(), ErreurTemplate> {
        copier_arbre(&scenes, &chemin.join(DOSSIER_SCENES))?;
        fiche.template = Some(dossier_du_template);
        if !template.formats.is_empty() {
            fiche.formats = template.formats.clone();
        }
        projet::ecrire(&chemin, &fiche)?;
        Ok(())
    })();
    if let Err(e) = fait {
        let _ = fs::remove_dir_all(&chemin);
        return Err(e);
    }
    Ok(chemin)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn emplacement(id: &str) -> Emplacement {
        Emplacement {
            id: id.into(),
            genre: GenreEmplacement::Texte,
            description: "Titre de l'épisode".into(),
            ou: "scenes/16x9/index.html, #titre".into(),
            exemple: Some("Épisode 1".into()),
        }
    }

    fn template_complet() -> Template {
        let mut t = Template::nouveau("Série formation");
        t.description = "Un épisode de formation".into();
        t.formats = vec![Format::Paysage, Format::Vertical];
        t.marque = Some("lumen".into());
        t.emplacements = vec![emplacement("titre"), {
            let mut e = emplacement("photo");
            e.genre = GenreEmplacement::Media;
            e.exemple = None;
            e
        }];
        t.notes = Some("Titre court.".into());
        t.depuis_projet = Some("Épisode 1".into());
        t
    }

    fn ecrire_fichier(base: &Path, relatif: &str, contenu: &str) {
        let f = base.join(relatif);
        fs::create_dir_all(f.parent().unwrap()).unwrap();
        fs::write(f, contenu).unwrap();
    }

    /// Un projet avec scenes, rendus, sources, etc.
    fn projet_de_depart(parent: &Path) -> PathBuf {
        let (p, mut fiche) = projet::creer_projet(parent, "Épisode 1").unwrap();
        fiche.formats = vec![Format::Vertical, Format::Paysage];
        fiche.marque = Some("lumen".into());
        projet::ecrire(&p, &fiche).unwrap();
        ecrire_fichier(&p, "scenes/16x9/index.html", "<h1 id=\"titre\">x</h1>");
        ecrire_fichier(&p, "scenes/index.html", "<main/>");
        ecrire_fichier(&p, "scenes/.cache/x", "caché");
        ecrire_fichier(&p, "rendus/film.mp4", "rendu");
        ecrire_fichier(&p, "sources/a.mp4", "source");
        ecrire_fichier(&p, "proxys/a.mp4", "proxy");
        ecrire_fichier(&p, "transcriptions/a.json", "{}");
        ecrire_fichier(&p, "marque/marque.json", "{}");
        ecrire_fichier(&p, ".champ/etat.json", "{}");
        p
    }

    #[test]
    fn aller_retour_json() {
        let t = tempfile::tempdir().unwrap();
        let m = template_complet();
        ecrire(t.path(), &m).unwrap();
        assert_eq!(lire(t.path()).unwrap(), m);
        let brut = fs::read_to_string(t.path().join(FICHIER_TEMPLATE)).unwrap();
        assert!(brut.ends_with("}\n"));
        assert!(brut.contains("\"genre\": \"media\""));
        assert!(brut.contains("\"16:9\""));
        // Pas de fichier temporaire oublié.
        assert_eq!(fs::read_dir(t.path()).unwrap().count(), 1);
    }

    #[test]
    fn champs_inconnus_conserves_et_defauts() {
        let t = tempfile::tempdir().unwrap();
        fs::write(
            t.path().join(FICHIER_TEMPLATE),
            r#"{"nom":"x","futur":{"a":[1,2]},"note":"main"}"#,
        )
        .unwrap();
        let m = lire(t.path()).unwrap();
        assert_eq!(m.version, VERSION_TEMPLATE);
        assert!(m.emplacements.is_empty() && m.formats.is_empty());
        assert_eq!(m.autres["note"], json!("main"));
        ecrire(t.path(), &m).unwrap();
        let v: Value =
            serde_json::from_str(&fs::read_to_string(t.path().join(FICHIER_TEMPLATE)).unwrap())
                .unwrap();
        assert_eq!(v["futur"], json!({"a":[1,2]}));
        assert_eq!(v["note"], json!("main"));
        assert!(v.get("marque").is_none() && v.get("cree_le").is_none());
    }

    #[test]
    fn erreurs_de_lecture() {
        let t = tempfile::tempdir().unwrap();
        assert!(matches!(
            lire(t.path()).unwrap_err(),
            ErreurTemplate::FichierAbsent(_)
        ));
        let f = t.path().join(FICHIER_TEMPLATE);
        fs::write(&f, "{\n  \"nom\": ").unwrap();
        assert!(matches!(
            lire(t.path()).unwrap_err(),
            ErreurTemplate::JsonInvalide { ligne: 2, .. }
        ));
        fs::write(&f, r#"{"version":1}"#).unwrap();
        assert!(matches!(
            lire(t.path()).unwrap_err(),
            ErreurTemplate::ContenuInvalide(_)
        ));
        fs::write(&f, r#"{"version":2,"nom":"x"}"#).unwrap();
        assert!(lire(t.path())
            .unwrap_err()
            .to_string()
            .contains("plus récente"));
    }

    #[test]
    fn validation() {
        let mut m = template_complet();
        assert!(m.valider().is_ok());
        m.nom = "  ".into();
        m.emplacements.push(emplacement("titre"));
        m.emplacements[1].ou = "../secret.html".into();
        m.emplacements[0].ou = "/etc/passwd".into();
        m.emplacements.push(emplacement(" "));
        m.marque = Some("../x".into());
        let e = m.valider().unwrap_err().join(" | ");
        assert!(e.contains("nom du template est vide"), "{e}");
        assert!(e.contains("« titre » est en double"), "{e}");
        assert!(e.contains("../secret.html"), "{e}");
        assert!(e.contains("/etc/passwd"), "{e}");
        assert!(e.contains("pas d'identifiant"), "{e}");
        assert!(e.contains("marque"), "{e}");
        // L'écriture refuse la fiche.
        let t = tempfile::tempdir().unwrap();
        assert!(matches!(
            ecrire(t.path(), &m).unwrap_err(),
            ErreurTemplate::FicheInvalide(_)
        ));
        assert!(!t.path().join(FICHIER_TEMPLATE).exists());
    }

    #[test]
    fn enregistrer_copie_les_scenes_et_rien_d_autre() {
        let t = tempfile::tempdir().unwrap();
        let p = projet_de_depart(t.path());
        let dossier_templates = t.path().join("templates");
        let (chemin, fiche) = enregistrer_depuis_projet(
            &dossier_templates,
            &p,
            "Série formation",
            " Épisodes de formation ",
            vec![emplacement("titre")],
            Some("note".into()),
        )
        .unwrap();
        assert_eq!(chemin, dossier_templates.join("serie-formation"));
        assert_eq!(fiche.nom, "Série formation");
        assert_eq!(fiche.description, "Épisodes de formation");
        assert_eq!(fiche.formats, vec![Format::Vertical, Format::Paysage]);
        assert_eq!(fiche.marque.as_deref(), Some("lumen"));
        assert_eq!(fiche.depuis_projet.as_deref(), Some("Épisode 1"));
        assert!(fiche.cree_le.is_some());
        assert_eq!(lire(&chemin).unwrap(), fiche);

        assert!(chemin.join("scenes/16x9/index.html").is_file());
        assert!(chemin.join("scenes/index.html").is_file());
        assert!(!chemin.join("scenes/.cache").exists());
        for absent in [
            "rendus",
            "sources",
            "proxys",
            "transcriptions",
            ".champ",
            "marque",
            "projet.json",
        ] {
            assert!(!chemin.join(absent).exists(), "{absent} copié");
        }
        // Le projet d'origine est intact.
        assert!(p.join("rendus/film.mp4").is_file());
    }

    #[test]
    fn enregistrer_refuse_existant_invalide_et_sans_scenes() {
        let t = tempfile::tempdir().unwrap();
        let p = projet_de_depart(t.path());
        let dt = t.path().join("templates");
        enregistrer_depuis_projet(&dt, &p, "A", "", vec![], None).unwrap();
        assert!(matches!(
            enregistrer_depuis_projet(&dt, &p, "a", "", vec![], None).unwrap_err(),
            ErreurTemplate::DejaExistant(_)
        ));
        assert!(matches!(
            enregistrer_depuis_projet(&dt, &p, "?!", "", vec![], None).unwrap_err(),
            ErreurTemplate::Nom(_)
        ));
        let mut mauvais = emplacement("x");
        mauvais.ou = "../y".into();
        assert!(matches!(
            enregistrer_depuis_projet(&dt, &p, "B", "", vec![mauvais], None).unwrap_err(),
            ErreurTemplate::FicheInvalide(_)
        ));
        assert!(!dt.join("b").exists());
        let (vide, _) = projet::creer_projet(t.path(), "Vide").unwrap();
        assert!(matches!(
            enregistrer_depuis_projet(&dt, &vide, "C", "", vec![], None).unwrap_err(),
            ErreurTemplate::ScenesAbsentes(_)
        ));
        assert!(!dt.join("c").exists());
        assert!(matches!(
            enregistrer_depuis_projet(&dt, t.path().join("rien"), "D", "", vec![], None)
                .unwrap_err(),
            ErreurTemplate::Projet(_)
        ));
    }

    #[test]
    fn lister_trie_et_signale_les_fiches_illisibles() {
        let t = tempfile::tempdir().unwrap();
        assert!(lister(t.path().join("absent")).is_empty());
        let p = projet_de_depart(t.path());
        let dt = t.path().join("templates");
        enregistrer_depuis_projet(&dt, &p, "zèbre", "", vec![], None).unwrap();
        let (b, _) = enregistrer_depuis_projet(&dt, &p, "Abeille", "Miel", vec![], None).unwrap();
        fs::write(b.join(FICHIER_APERCU), "png").unwrap();
        fs::create_dir_all(dt.join("casse")).unwrap();
        fs::write(dt.join("casse").join(FICHIER_TEMPLATE), "{pas du json").unwrap();
        fs::create_dir_all(dt.join("sans-fiche")).unwrap();
        fs::create_dir_all(dt.join(".cache")).unwrap();
        fs::write(dt.join("fichier.txt"), "x").unwrap();

        let liste = lister(&dt);
        let noms: Vec<&str> = liste.iter().map(|r| r.nom.as_str()).collect();
        assert_eq!(noms, ["Abeille", "casse", "zèbre"]);
        assert_eq!(liste[0].description, "Miel");
        assert!(liste[0].a_un_apercu && !liste[2].a_un_apercu);
        assert!(liste[0].erreur.is_none());
        assert!(liste[1].erreur.as_deref().unwrap().contains("invalide"));
    }

    #[test]
    fn creer_un_projet_depuis_un_template() {
        let t = tempfile::tempdir().unwrap();
        let p = projet_de_depart(t.path());
        let dt = t.path().join("templates");
        let (modele, _) = enregistrer_depuis_projet(&dt, &p, "Série", "", vec![], None).unwrap();
        let parent = t.path().join("projets");
        fs::create_dir_all(&parent).unwrap();

        let neuf = creer_projet_depuis(&modele, &parent, "Épisode 2").unwrap();
        assert_eq!(neuf, parent.join("Épisode 2"));
        assert!(neuf.join("scenes/16x9/index.html").is_file());
        assert!(neuf.join("sources").is_dir() && neuf.join("rendus").is_dir());
        assert!(!neuf.join("rendus/film.mp4").exists());
        let fiche = projet::lire(&neuf).unwrap();
        assert_eq!(fiche.nom, "Épisode 2");
        assert_eq!(fiche.template.as_deref(), Some("serie"));
        assert_eq!(fiche.formats, vec![Format::Vertical, Format::Paysage]);
        assert_eq!(fiche.marque, None);
        let brut = fs::read_to_string(neuf.join(projet::FICHIER_PROJET)).unwrap();
        assert!(brut.contains("\"template\": \"serie\""));

        // Rien n'est écrasé ; un nom refusé ne laisse rien.
        assert!(matches!(
            creer_projet_depuis(&modele, &parent, "Épisode 2").unwrap_err(),
            ErreurTemplate::Projet(ErreurProjet::DejaExistant(_))
        ));
        assert!(creer_projet_depuis(&modele, &parent, "a/b").is_err());
        assert_eq!(fs::read_dir(&parent).unwrap().count(), 1);
        // Template sans scenes.
        fs::remove_dir_all(modele.join("scenes")).unwrap();
        assert!(matches!(
            creer_projet_depuis(&modele, &parent, "Autre").unwrap_err(),
            ErreurTemplate::ScenesAbsentes(_)
        ));
        assert!(!parent.join("Autre").exists());
    }

    #[test]
    fn projet_sans_template_ne_serialise_pas_le_champ() {
        let t = tempfile::tempdir().unwrap();
        let (p, _) = projet::creer_projet(t.path(), "X").unwrap();
        let brut = fs::read_to_string(p.join(projet::FICHIER_PROJET)).unwrap();
        assert!(!brut.contains("template"));
    }

    #[test]
    fn apercu_png_seulement() {
        let t = tempfile::tempdir().unwrap();
        let d = t.path().join("tpl");
        fs::create_dir(&d).unwrap();
        let png = t.path().join("a.png");
        fs::write(&png, [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 1, 2]).unwrap();
        copier_apercu(&d, &png).unwrap();
        assert!(d.join(FICHIER_APERCU).is_file());
        let faux = t.path().join("b.png");
        fs::write(&faux, "pas un png").unwrap();
        assert!(matches!(
            copier_apercu(&d, &faux).unwrap_err(),
            ErreurTemplate::ApercuInvalide(_)
        ));
    }

    #[test]
    fn texte_pour_l_agent() {
        let texte = template_complet().texte_pour_agent();
        assert!(texte.starts_with("Template : Série formation\n"));
        assert!(texte.contains("Formats : 16:9, 9:16"));
        assert!(texte.contains("la structure et la charte"));
        assert!(texte.contains("marque « lumen »"));
        assert!(texte.contains(
            "- [titre] texte : Titre de l'épisode (dans scenes/16x9/index.html, #titre) ; exemple d'origine : « Épisode 1 »"
        ));
        assert!(texte.contains("- [photo] média :"));
        assert!(texte.contains("Notes :\nTitre court."));
        assert!(texte.contains("dis-le au lieu de forcer"));
        let vide = Template::nouveau("Vide").texte_pour_agent();
        assert!(vide.contains("rien n'est indiqué"));
    }
}
