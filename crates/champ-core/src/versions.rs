//! Versions des rendus : `rendus/vN/`.
//!
//! Chaque rendu complet est une version : un dossier `rendus/vN/` (N = 1, 2, …) qui contient une
//! copie de `scenes/` et un `version.json`. Revenir à une version recopie sa composition dans
//! `scenes/`, **après** avoir gardé l'état actuel comme une nouvelle version : rien ne s'écrase
//! (règle de la vision). L'ancien `scenes/` est en plus rangé dans `.champ/corbeille/`.
//!
//! Les essais courts (`rendus/essais/`) ne sont pas des versions et ne sont pas comptés.
//!
//! # Médias lourds
//!
//! La copie de `scenes/` est faite telle quelle (fichiers, dossiers, liens symboliques copiés
//! comme liens, jamais suivis). Les compositions doivent donc référencer les médias de `sources/`
//! par chemin relatif (`../sources/...`) et ne pas les copier dans `scenes/`, sinon chaque
//! version les dupliquerait.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use time::OffsetDateTime;

use crate::projet::Format;

/// Nom du fichier qui décrit une version.
pub const FICHIER_VERSION: &str = "version.json";

/// Dossier des versions, dans le projet.
const DOSSIER_RENDUS: &str = "rendus";

/// Dossier de la composition, dans le projet et dans chaque version.
const DOSSIER_SCENES: &str = "scenes";

/// Copie de la marque dans le projet (`marque/`) : les compositions la citent en
/// `../../marque/...`, donc chaque version la garde avec `scenes/`.
const DOSSIER_MARQUE: &str = "marque";

/// Pourquoi une version existe.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub enum OrigineVersion {
    /// Un rendu complet.
    Rendu,
    /// L'état gardé avant un retour en arrière.
    Sauvegarde,
}

/// Un fichier produit par un rendu : une vidéo, ou une PNG (`image.png`, `carrousel/01.png`…).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct FichierRendu {
    /// Format de la vidéo ou de l'image.
    pub format: Format,
    /// Chemin du fichier, relatif au dossier `rendus/vN`.
    pub fichier: String,
    /// Durée en secondes, si connue.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub duree_s: Option<f64>,
    /// Taille en octets, si connue.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional, type = "number"))]
    pub taille: Option<u64>,
}

/// Contenu de `rendus/vN/version.json`.
///
/// Les champs inconnus sont conservés dans [`Version::autres`], comme pour `projet.json`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct Version {
    /// Numéro de la version (1, 2, …).
    pub numero: u32,
    /// Date de création.
    #[serde(with = "time::serde::rfc3339")]
    #[cfg_attr(feature = "ts", ts(type = "string"))]
    pub cree_le: OffsetDateTime,
    /// Pourquoi cette version existe.
    pub origine: OrigineVersion,
    /// Remarque libre.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub note: Option<String>,
    /// Vidéos et images produites, ajoutées au fur et à mesure du rendu.
    #[serde(default)]
    pub fichiers: Vec<FichierRendu>,
    /// Autres fichiers produits par le rendu (sous-titres `.srt`, transcriptions), chemins relatifs
    /// à `rendus/vN`. Absent des anciennes versions.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "ts", ts(optional, as = "Option<Vec<String>>"))]
    pub annexes: Vec<String>,
    /// Ce que le rendu a signalé sans s'arrêter (« sous-titres partiels : … »).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "ts", ts(optional, as = "Option<Vec<String>>"))]
    pub avertissements: Vec<String>,
    /// Champs inconnus, gardés tels quels.
    #[serde(flatten)]
    #[cfg_attr(feature = "ts", ts(skip))]
    pub autres: Map<String, Value>,
}

/// Ce qui peut mal tourner avec les versions.
#[derive(Debug, thiserror::Error)]
pub enum ErreurVersions {
    /// Lecture ou écriture impossible.
    #[error("{contexte} : {source}")]
    Io {
        /// Ce qu'on essayait de faire.
        contexte: String,
        /// Erreur d'origine.
        #[source]
        source: io::Error,
    },
    /// `version.json` illisible.
    #[error("le fichier {chemin} est illisible : {message}")]
    Illisible {
        /// Fichier concerné.
        chemin: String,
        /// Détail.
        message: String,
    },
    /// Aucune version de ce numéro.
    #[error("la version v{0} n'existe pas")]
    Introuvable(u32),
}

fn io_ctx(contexte: impl Into<String>) -> impl FnOnce(io::Error) -> ErreurVersions {
    let contexte = contexte.into();
    move |source| ErreurVersions::Io { contexte, source }
}

fn dossier_rendus(projet: &Path) -> PathBuf {
    projet.join(DOSSIER_RENDUS)
}

fn dossier_version(projet: &Path, numero: u32) -> PathBuf {
    dossier_rendus(projet).join(format!("v{numero}"))
}

/// Lit `vN` dans un nom de dossier (forme canonique : pas de zéro en tête).
fn numero_depuis_nom(nom: &str) -> Option<u32> {
    let n: u32 = nom.strip_prefix('v')?.parse().ok()?;
    (nom == format!("v{n}")).then_some(n)
}

/// Numéros des dossiers `vN` présents, triés.
fn numeros_presents(projet: &Path) -> Result<Vec<u32>, ErreurVersions> {
    let rendus = dossier_rendus(projet);
    let entrees = match fs::read_dir(&rendus) {
        Ok(e) => e,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(io_ctx(format!("lecture de {}", rendus.display()))(e)),
    };
    let mut numeros = Vec::new();
    for entree in entrees {
        let entree = entree.map_err(io_ctx(format!("lecture de {}", rendus.display())))?;
        let est_dossier = entree.file_type().map(|t| t.is_dir()).unwrap_or(false);
        if let (true, Some(n)) = (
            est_dossier,
            entree.file_name().to_str().and_then(numero_depuis_nom),
        ) {
            numeros.push(n);
        }
    }
    numeros.sort_unstable();
    Ok(numeros)
}

fn lire_version_strict(projet: &Path, numero: u32) -> Result<Version, ErreurVersions> {
    let dossier = dossier_version(projet, numero);
    if !dossier.is_dir() {
        return Err(ErreurVersions::Introuvable(numero));
    }
    let chemin = dossier.join(FICHIER_VERSION);
    let texte =
        fs::read_to_string(&chemin).map_err(io_ctx(format!("lecture de {}", chemin.display())))?;
    let mut v: Version = serde_json::from_str(&texte).map_err(|e| ErreurVersions::Illisible {
        chemin: chemin.display().to_string(),
        message: e.to_string(),
    })?;
    v.numero = numero;
    Ok(v)
}

/// Version d'un dossier `vN` dont le `version.json` manque ou est illisible : on garde ce qu'on sait.
fn version_de_secours(projet: &Path, numero: u32) -> Version {
    let cree_le = fs::metadata(dossier_version(projet, numero))
        .and_then(|m| m.modified())
        .map(OffsetDateTime::from)
        .unwrap_or_else(|_| OffsetDateTime::now_utc());
    Version {
        numero,
        cree_le,
        origine: OrigineVersion::Rendu,
        note: None,
        fichiers: Vec::new(),
        annexes: Vec::new(),
        avertissements: Vec::new(),
        autres: Map::new(),
    }
}

fn ecrire_version(projet: &Path, v: &Version) -> Result<(), ErreurVersions> {
    let dossier = dossier_version(projet, v.numero);
    let contexte = format!("écriture de {}", dossier.join(FICHIER_VERSION).display());
    let json = serde_json::to_string_pretty(v).map_err(|e| ErreurVersions::Illisible {
        chemin: dossier.join(FICHIER_VERSION).display().to_string(),
        message: e.to_string(),
    })?;
    let mut tmp = tempfile::NamedTempFile::new_in(&dossier).map_err(io_ctx(contexte.clone()))?;
    io::Write::write_all(&mut tmp, json.as_bytes()).map_err(io_ctx(contexte.clone()))?;
    io::Write::write_all(&mut tmp, b"\n").map_err(io_ctx(contexte.clone()))?;
    tmp.persist(dossier.join(FICHIER_VERSION))
        .map_err(|e| io_ctx(contexte)(e.error))?;
    Ok(())
}

/// Liste les versions, triées par numéro.
///
/// Seuls les dossiers `vN` comptent (`rendus/essais` et le reste sont ignorés). Un `version.json`
/// absent ou illisible n'écarte pas la version : elle est listée avec la date du dossier et
/// l'origine `Rendu`.
pub fn lister(projet: &Path) -> Result<Vec<Version>, ErreurVersions> {
    Ok(numeros_presents(projet)?
        .into_iter()
        .map(|n| lire_version_strict(projet, n).unwrap_or_else(|_| version_de_secours(projet, n)))
        .collect())
}

/// Crée la version suivante : `rendus/vN/` avec une copie de `scenes/` et son `version.json`.
///
/// Sûr si deux appels se croisent : la création du dossier échoue s'il existe déjà, on essaie
/// alors le numéro suivant.
pub fn reserver(
    projet: &Path,
    origine: OrigineVersion,
    note: Option<String>,
) -> Result<Version, ErreurVersions> {
    let rendus = dossier_rendus(projet);
    fs::create_dir_all(&rendus).map_err(io_ctx(format!("création de {}", rendus.display())))?;
    let mut numero = numeros_presents(projet)?.last().map_or(1, |n| n + 1);
    let dossier = loop {
        let dossier = dossier_version(projet, numero);
        match fs::create_dir(&dossier) {
            Ok(()) => break dossier,
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => numero += 1,
            Err(e) => return Err(io_ctx(format!("création de {}", dossier.display()))(e)),
        }
    };

    let source = projet.join(DOSSIER_SCENES);
    let destination = dossier.join(DOSSIER_SCENES);
    let mut note = note;
    if source.is_dir() {
        copier_arbre(&source, &destination)?;
    } else {
        fs::create_dir(&destination)
            .map_err(io_ctx(format!("création de {}", destination.display())))?;
        let remarque = "Aucune composition (`scenes/`) à copier.";
        note = Some(match note {
            Some(n) => format!("{n} {remarque}"),
            None => remarque.to_string(),
        });
    }

    let marque = projet.join(DOSSIER_MARQUE);
    if marque.is_dir() {
        copier_arbre(&marque, &dossier.join(DOSSIER_MARQUE))?;
    }

    let version = Version {
        numero,
        cree_le: OffsetDateTime::now_utc(),
        origine,
        note,
        fichiers: Vec::new(),
        annexes: Vec::new(),
        avertissements: Vec::new(),
        autres: Map::new(),
    };
    ecrire_version(projet, &version)?;
    Ok(version)
}

/// Ajoute une vidéo à une version (le rendu les produit une par une). Un fichier déjà présent
/// sous le même nom est remplacé. Les appels simultanés sur la même version ne sont pas
/// protégés : le rendu les enchaîne.
pub fn ajouter_fichier(
    projet: &Path,
    numero: u32,
    fichier: FichierRendu,
) -> Result<Version, ErreurVersions> {
    let mut v = lire_version_strict(projet, numero)?;
    match v.fichiers.iter_mut().find(|f| f.fichier == fichier.fichier) {
        Some(existant) => *existant = fichier,
        None => v.fichiers.push(fichier),
    }
    ecrire_version(projet, &v)?;
    Ok(v)
}

/// Ajoute à une version des annexes (sans doublon) et des avertissements.
pub fn ajouter_annexes(
    projet: &Path,
    numero: u32,
    annexes: &[String],
    avertissements: &[String],
) -> Result<Version, ErreurVersions> {
    let mut v = lire_version_strict(projet, numero)?;
    for a in annexes {
        if !v.annexes.contains(a) {
            v.annexes.push(a.clone());
        }
    }
    for a in avertissements {
        if !v.avertissements.contains(a) {
            v.avertissements.push(a.clone());
        }
    }
    ecrire_version(projet, &v)?;
    Ok(v)
}

/// Revient à une version : garde d'abord l'état actuel (version `Sauvegarde`, renvoyée), puis
/// remplace `scenes/` (et `marque/` si la version en a un) par ceux de la version. Les anciens
/// dossiers vont dans `.champ/corbeille/<nom>-<horodatage>`.
pub fn revenir_a(projet: &Path, numero: u32) -> Result<Version, ErreurVersions> {
    let source = dossier_version(projet, numero).join(DOSSIER_SCENES);
    if !source.is_dir() {
        return Err(ErreurVersions::Introuvable(numero));
    }

    let sauvegarde = reserver(
        projet,
        OrigineVersion::Sauvegarde,
        Some(format!("avant le retour à la v{numero}")),
    )?;

    let horodatage = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    remplacer_dossier(projet, DOSSIER_SCENES, &source, horodatage)?;

    // `marque/` suit `scenes/` si la version en avait un (sinon on laisse celui du projet).
    let marque_version = dossier_version(projet, numero).join(DOSSIER_MARQUE);
    if marque_version.is_dir() {
        remplacer_dossier(projet, DOSSIER_MARQUE, &marque_version, horodatage)?;
    }
    Ok(sauvegarde)
}

/// Remplace `<projet>/<nom>` par une copie de `source`. L'ancien dossier va dans
/// `.champ/corbeille/<nom>-<horodatage>` (même disque : simple renommage).
fn remplacer_dossier(
    projet: &Path,
    nom: &str,
    source: &Path,
    horodatage: u128,
) -> Result<(), ErreurVersions> {
    let temporaire = projet.join(format!(".{nom}-retour-{horodatage}"));
    let actuel = projet.join(nom);

    if let Err(e) = copier_arbre(source, &temporaire) {
        let _ = fs::remove_dir_all(&temporaire);
        return Err(e);
    }

    let mut mis_de_cote: Option<PathBuf> = None;
    if fs::symlink_metadata(&actuel).is_ok() {
        let corbeille = projet.join(".champ").join("corbeille");
        let cible = corbeille.join(format!("{nom}-{horodatage}"));
        let deplacement = fs::create_dir_all(&corbeille)
            .and_then(|()| fs::rename(&actuel, &cible))
            .map_err(io_ctx(format!(
                "déplacement de {} à la corbeille",
                actuel.display()
            )));
        if let Err(e) = deplacement {
            let _ = fs::remove_dir_all(&temporaire);
            return Err(e);
        }
        mis_de_cote = Some(cible);
    }

    if let Err(e) = fs::rename(&temporaire, &actuel) {
        if let Some(cible) = mis_de_cote {
            let _ = fs::rename(cible, &actuel);
        }
        let _ = fs::remove_dir_all(&temporaire);
        return Err(io_ctx(format!("remise en place de {}", actuel.display()))(
            e,
        ));
    }
    Ok(())
}

/// Copie récursive. Les liens symboliques sont recréés comme liens, jamais suivis.
fn copier_arbre(source: &Path, destination: &Path) -> Result<(), ErreurVersions> {
    fs::create_dir_all(destination)
        .map_err(io_ctx(format!("création de {}", destination.display())))?;
    let lecture = || format!("lecture de {}", source.display());
    for entree in fs::read_dir(source).map_err(io_ctx(lecture()))? {
        let entree = entree.map_err(io_ctx(lecture()))?;
        let de = entree.path();
        let vers = destination.join(entree.file_name());
        let genre = entree
            .file_type()
            .map_err(io_ctx(format!("lecture de {}", de.display())))?;
        if genre.is_symlink() {
            copier_lien(&de, &vers)?;
        } else if genre.is_dir() {
            copier_arbre(&de, &vers)?;
        } else {
            fs::copy(&de, &vers).map_err(io_ctx(format!(
                "copie de {} vers {}",
                de.display(),
                vers.display()
            )))?;
        }
    }
    Ok(())
}

fn copier_lien(de: &Path, vers: &Path) -> Result<(), ErreurVersions> {
    let cible = fs::read_link(de).map_err(io_ctx(format!("lecture du lien {}", de.display())))?;
    let contexte = format!("copie du lien {}", de.display());
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(&cible, vers).map_err(io_ctx(contexte))
    }
    #[cfg(windows)]
    {
        let vise_un_dossier = de.metadata().map(|m| m.is_dir()).unwrap_or(false);
        if vise_un_dossier {
            std::os::windows::fs::symlink_dir(&cible, vers).map_err(io_ctx(contexte))
        } else {
            std::os::windows::fs::symlink_file(&cible, vers).map_err(io_ctx(contexte))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn projet_avec_scenes() -> tempfile::TempDir {
        let t = tempfile::tempdir().unwrap();
        let scenes = t.path().join("scenes");
        fs::create_dir_all(scenes.join("16x9/css")).unwrap();
        fs::write(scenes.join("index.html"), "principal").unwrap();
        fs::write(scenes.join("16x9/index.html"), "paysage").unwrap();
        fs::write(scenes.join("16x9/css/style.css"), "a{}").unwrap();
        t
    }

    fn lire(p: &Path) -> String {
        fs::read_to_string(p).unwrap()
    }

    #[test]
    fn premieres_versions_v1_puis_v2() {
        let t = projet_avec_scenes();
        let v1 = reserver(t.path(), OrigineVersion::Rendu, None).unwrap();
        let v2 = reserver(t.path(), OrigineVersion::Rendu, Some("essai".into())).unwrap();
        assert_eq!((v1.numero, v2.numero), (1, 2));
        assert_eq!(v2.note.as_deref(), Some("essai"));
        assert!(t.path().join("rendus/v2/version.json").is_file());
        let liste = lister(t.path()).unwrap();
        assert_eq!(
            liste.iter().map(|v| v.numero).collect::<Vec<_>>(),
            vec![1, 2]
        );
        assert_eq!(liste[0], v1);
    }

    #[test]
    fn copie_imbriquee_de_scenes() {
        let t = projet_avec_scenes();
        reserver(t.path(), OrigineVersion::Rendu, None).unwrap();
        let copie = t.path().join("rendus/v1/scenes");
        assert_eq!(lire(&copie.join("index.html")), "principal");
        assert_eq!(lire(&copie.join("16x9/css/style.css")), "a{}");
    }

    #[test]
    fn scenes_absent_donne_un_dossier_vide_et_une_note() {
        let t = tempfile::tempdir().unwrap();
        let v = reserver(t.path(), OrigineVersion::Rendu, None).unwrap();
        assert!(t.path().join("rendus/v1/scenes").is_dir());
        assert!(v.note.unwrap().contains("Aucune composition"));
    }

    #[test]
    fn reservations_concurrentes_numeros_distincts() {
        let t = projet_avec_scenes();
        let chemin = t.path().to_path_buf();
        let fils: Vec<_> = (0..8)
            .map(|_| {
                let c = chemin.clone();
                std::thread::spawn(move || {
                    reserver(&c, OrigineVersion::Rendu, None).unwrap().numero
                })
            })
            .collect();
        let mut numeros: Vec<u32> = fils.into_iter().map(|f| f.join().unwrap()).collect();
        numeros.sort_unstable();
        assert_eq!(numeros, (1..=8).collect::<Vec<_>>());
    }

    #[test]
    fn ajouter_fichier_ecrit_et_remplace() {
        let t = projet_avec_scenes();
        let v = reserver(t.path(), OrigineVersion::Rendu, None).unwrap();
        let f = FichierRendu {
            format: Format::Paysage,
            fichier: "16x9.mp4".into(),
            duree_s: Some(12.5),
            taille: None,
        };
        ajouter_fichier(t.path(), v.numero, f.clone()).unwrap();
        let v = ajouter_fichier(
            t.path(),
            v.numero,
            FichierRendu {
                taille: Some(10),
                ..f.clone()
            },
        )
        .unwrap();
        assert_eq!(v.fichiers.len(), 1);
        assert_eq!(lister(t.path()).unwrap()[0].fichiers[0].taille, Some(10));
        let autre = FichierRendu {
            format: Format::Vertical,
            fichier: "9x16.mp4".into(),
            ..f
        };
        assert_eq!(
            ajouter_fichier(t.path(), 1, autre).unwrap().fichiers.len(),
            2
        );
        assert!(matches!(
            ajouter_fichier(
                t.path(),
                9,
                FichierRendu {
                    format: Format::Carre,
                    fichier: "x.mp4".into(),
                    duree_s: None,
                    taille: None,
                }
            ),
            Err(ErreurVersions::Introuvable(9))
        ));
    }

    #[test]
    fn champs_inconnus_conserves() {
        let t = projet_avec_scenes();
        reserver(t.path(), OrigineVersion::Rendu, None).unwrap();
        let chemin = t.path().join("rendus/v1/version.json");
        let mut brut: Value = serde_json::from_str(&lire(&chemin)).unwrap();
        brut["futur"] = json!({"a": 1});
        fs::write(&chemin, brut.to_string()).unwrap();
        ajouter_fichier(
            t.path(),
            1,
            FichierRendu {
                format: Format::Paysage,
                fichier: "a.mp4".into(),
                duree_s: None,
                taille: None,
            },
        )
        .unwrap();
        let apres: Value = serde_json::from_str(&lire(&chemin)).unwrap();
        assert_eq!(apres["futur"], json!({"a": 1}));
    }

    #[test]
    fn lister_ignore_essais_et_tolere_version_illisible() {
        let t = projet_avec_scenes();
        reserver(t.path(), OrigineVersion::Sauvegarde, None).unwrap();
        reserver(t.path(), OrigineVersion::Rendu, None).unwrap();
        fs::create_dir_all(t.path().join("rendus/essais/e1")).unwrap();
        fs::create_dir_all(t.path().join("rendus/v03")).unwrap();
        fs::create_dir_all(t.path().join("rendus/vx")).unwrap();
        fs::write(t.path().join("rendus/v5"), "fichier").unwrap();
        fs::write(t.path().join("rendus/v2/version.json"), "pas du json").unwrap();
        let liste = lister(t.path()).unwrap();
        assert_eq!(
            liste.iter().map(|v| v.numero).collect::<Vec<_>>(),
            vec![1, 2]
        );
        assert_eq!(liste[0].origine, OrigineVersion::Sauvegarde);
        assert_eq!(liste[1].origine, OrigineVersion::Rendu);
        // Une réservation suivante ne réutilise pas le numéro d'un dossier illisible.
        assert_eq!(
            reserver(t.path(), OrigineVersion::Rendu, None)
                .unwrap()
                .numero,
            3
        );
    }

    #[test]
    fn lister_sans_rendus() {
        let t = tempfile::tempdir().unwrap();
        assert!(lister(t.path()).unwrap().is_empty());
    }

    #[test]
    fn la_version_copie_et_restaure_marque() {
        let t = projet_avec_scenes();
        let marque = t.path().join("marque");
        fs::create_dir_all(&marque).unwrap();
        fs::write(marque.join("logo.svg"), "v1").unwrap();
        reserver(t.path(), OrigineVersion::Rendu, None).unwrap();
        assert_eq!(lire(&t.path().join("rendus/v1/marque/logo.svg")), "v1");

        fs::write(marque.join("logo.svg"), "v2").unwrap();
        revenir_a(t.path(), 1).unwrap();
        assert_eq!(lire(&marque.join("logo.svg")), "v1");
        // La sauvegarde a gardé l'état modifié.
        assert_eq!(lire(&t.path().join("rendus/v2/marque/logo.svg")), "v2");
        let corbeille: Vec<_> = fs::read_dir(t.path().join(".champ/corbeille"))
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        assert!(corbeille.iter().any(|n| n.starts_with("marque-")));
    }

    #[test]
    fn revenir_a_sauvegarde_puis_restaure() {
        let t = projet_avec_scenes();
        reserver(t.path(), OrigineVersion::Rendu, None).unwrap();
        // La composition change après la v1.
        let scenes = t.path().join("scenes");
        fs::write(scenes.join("index.html"), "modifié").unwrap();
        fs::write(scenes.join("nouveau.html"), "neuf").unwrap();

        let sauvegarde = revenir_a(t.path(), 1).unwrap();
        assert_eq!(sauvegarde.numero, 2);
        assert_eq!(sauvegarde.origine, OrigineVersion::Sauvegarde);
        assert_eq!(sauvegarde.note.as_deref(), Some("avant le retour à la v1"));
        // scenes/ restauré.
        assert_eq!(lire(&scenes.join("index.html")), "principal");
        assert!(!scenes.join("nouveau.html").exists());
        assert_eq!(lire(&scenes.join("16x9/css/style.css")), "a{}");
        // La sauvegarde garde l'état modifié.
        assert_eq!(
            lire(&t.path().join("rendus/v2/scenes/index.html")),
            "modifié"
        );
        // L'ancien scenes/ est à la corbeille.
        let corbeille: Vec<_> = fs::read_dir(t.path().join(".champ/corbeille"))
            .unwrap()
            .map(|e| e.unwrap().path())
            .collect();
        assert_eq!(corbeille.len(), 1);
        assert_eq!(lire(&corbeille[0].join("nouveau.html")), "neuf");
        // Pas de dossier temporaire oublié.
        assert!(fs::read_dir(t.path()).unwrap().all(|e| !e
            .unwrap()
            .file_name()
            .to_string_lossy()
            .starts_with(".scenes-retour")));
        // Revenir à une sauvegarde est permis.
        revenir_a(t.path(), 2).unwrap();
        assert_eq!(lire(&scenes.join("index.html")), "modifié");
    }

    #[test]
    fn revenir_a_version_introuvable() {
        let t = projet_avec_scenes();
        let e = revenir_a(t.path(), 4).unwrap_err();
        assert!(matches!(e, ErreurVersions::Introuvable(4)));
        assert_eq!(e.to_string(), "la version v4 n'existe pas");
        // Rien n'a été créé.
        assert!(lister(t.path()).unwrap().is_empty());
    }

    #[cfg(unix)]
    #[test]
    fn lien_symbolique_copie_comme_lien() {
        let t = projet_avec_scenes();
        std::os::unix::fs::symlink("../sources/a.mp4", t.path().join("scenes/media")).unwrap();
        reserver(t.path(), OrigineVersion::Rendu, None).unwrap();
        let copie = t.path().join("rendus/v1/scenes/media");
        assert!(fs::symlink_metadata(&copie)
            .unwrap()
            .file_type()
            .is_symlink());
        assert_eq!(
            fs::read_link(&copie).unwrap(),
            Path::new("../sources/a.mp4")
        );
        // Et au retour en arrière aussi.
        revenir_a(t.path(), 1).unwrap();
        let revenu = t.path().join("scenes/media");
        assert!(fs::symlink_metadata(&revenu)
            .unwrap()
            .file_type()
            .is_symlink());
    }
}
