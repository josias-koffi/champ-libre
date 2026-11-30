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

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::marques::{
    chemin_relatif_sur, ecrire, lire, ErreurMarque, Marque, Police, UsagePolice, DOSSIER_CHARTE,
    DOSSIER_POLICES, FICHIER_MARQUE, POLICES_MAX,
};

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

fn erreur_io(contexte: impl Into<String>, source: std::io::Error) -> ErreurMarque {
    ErreurMarque::Io {
        contexte: contexte.into(),
        source,
    }
}

fn erreur_source(chemin: &Path, kind: std::io::ErrorKind, message: &str) -> ErreurMarque {
    erreur_io(
        format!("import de « {} »", chemin.display()),
        std::io::Error::new(kind, message.to_string()),
    )
}

const EXTENSIONS_IMAGE: [&str; 5] = ["svg", "png", "jpg", "jpeg", "webp"];
const EXTENSIONS_POLICE: [&str; 4] = ["ttf", "otf", "woff", "woff2"];

fn extension_minuscule(chemin: &Path) -> String {
    chemin
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default()
}

fn genre_de(chemin: &Path) -> GenreFichierMarque {
    let ext = extension_minuscule(chemin);
    if EXTENSIONS_IMAGE.contains(&ext.as_str()) {
        GenreFichierMarque::Logo
    } else if EXTENSIONS_POLICE.contains(&ext.as_str()) {
        GenreFichierMarque::Police
    } else {
        GenreFichierMarque::Charte
    }
}

/// Noms que Windows réserve, quelle que soit l'extension.
fn nom_reserve_windows(radical: &str) -> bool {
    let r = radical.to_ascii_lowercase();
    matches!(r.as_str(), "con" | "prn" | "aux" | "nul")
        || (r.len() == 4
            && (r.starts_with("com") || r.starts_with("lpt"))
            && r.as_bytes()[3].is_ascii_digit())
}

/// Radical et extension d'un nom de fichier portable (sans séparateur ni caractère interdit sous
/// Windows, sans point ni espace en bord). L'extension est gardée telle quelle.
fn nom_portable(source: &Path) -> (String, String) {
    let radical_brut = source
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let mut radical: String = radical_brut
        .chars()
        .map(|c| {
            if c.is_control() || "<>:\"/\\|?*".contains(c) {
                '_'
            } else {
                c
            }
        })
        .collect();
    radical = radical.trim_matches(|c| c == '.' || c == ' ').to_string();
    if radical.is_empty() {
        radical = "fichier".to_string();
    }
    if nom_reserve_windows(&radical) {
        radical.insert(0, '_');
    }
    radical.truncate(
        radical
            .char_indices()
            .nth(100)
            .map_or(radical.len(), |(i, _)| i),
    );
    let ext: String = source
        .extension()
        .map(|e| {
            e.to_string_lossy()
                .chars()
                .filter(|c| c.is_ascii_alphanumeric())
                .collect()
        })
        .unwrap_or_default();
    (radical, ext)
}

/// Premier nom libre dans `dossier` : `radical.ext`, puis `radical (2).ext`… La comparaison ignore la
/// casse (Mac et Windows) et tient compte des noms déjà réservés pendant cet import.
fn nom_libre(dossier: &Path, radical: &str, ext: &str, pris: &HashSet<String>) -> String {
    let pris_sur_disque: HashSet<String> = fs::read_dir(dossier)
        .map(|it| {
            it.flatten()
                .map(|e| e.file_name().to_string_lossy().to_lowercase())
                .collect()
        })
        .unwrap_or_default();
    let nom = |n: u32| {
        let r = if n == 1 {
            radical.to_string()
        } else {
            format!("{radical} ({n})")
        };
        if ext.is_empty() {
            r
        } else {
            format!("{r}.{ext}")
        }
    };
    (1..)
        .map(nom)
        .find(|candidat| {
            let bas = candidat.to_lowercase();
            !pris_sur_disque.contains(&bas) && !pris.contains(&bas)
        })
        .expect("la suite est infinie")
}

/// Importe des fichiers dans le dossier d'une marque (copie, jamais de déplacement), sans écraser :
/// un nom déjà pris reçoit un suffixe. Met à jour la fiche (logo si absent, polices avec leur famille)
/// et l'écrit. Renvoie ce qui a été importé.
pub fn importer(
    dossier_marque: &Path,
    fichiers: &[PathBuf],
) -> Result<Vec<FichierImporte>, ErreurMarque> {
    let mut marque = lire(dossier_marque)?;
    // Tout est vérifié avant la première copie : un mauvais chemin n'importe rien.
    for f in fichiers {
        let meta = fs::metadata(f).map_err(|e| {
            if e.kind() == std::io::ErrorKind::NotFound {
                erreur_source(f, e.kind(), "fichier introuvable")
            } else {
                erreur_io(format!("lecture de « {} »", f.display()), e)
            }
        })?;
        if meta.is_dir() {
            return Err(erreur_source(
                f,
                std::io::ErrorKind::InvalidInput,
                "c'est un dossier : choisissez des fichiers",
            ));
        }
    }

    let mut importes = Vec::with_capacity(fichiers.len());
    let mut pris: HashSet<String> = HashSet::new();
    for source in fichiers {
        let genre = genre_de(source);
        let (radical, ext) = nom_portable(source);
        let famille = if genre == GenreFichierMarque::Police {
            famille_de_police(source)
        } else {
            None
        };
        let (sous_dossier, nom_de_base) = match genre {
            GenreFichierMarque::Logo if marque.logo.is_none() => (None, "logo".to_string()),
            GenreFichierMarque::Logo | GenreFichierMarque::Charte => {
                (Some(DOSSIER_CHARTE), radical)
            }
            GenreFichierMarque::Police => (Some(DOSSIER_POLICES), radical),
        };
        let dossier_cible = match sous_dossier {
            Some(d) => dossier_marque.join(d),
            None => dossier_marque.to_path_buf(),
        };
        fs::create_dir_all(&dossier_cible)
            .map_err(|e| erreur_io(format!("création de {}", dossier_cible.display()), e))?;
        let cle_pris = |nom: &str| format!("{}/{}", sous_dossier.unwrap_or(""), nom.to_lowercase());
        let pris_ici: HashSet<String> = pris
            .iter()
            .filter_map(|p| {
                p.strip_prefix(&format!("{}/", sous_dossier.unwrap_or("")))
                    .map(str::to_string)
            })
            .collect();
        let nom = nom_libre(&dossier_cible, &nom_de_base, &ext, &pris_ici);
        pris.insert(cle_pris(&nom));
        let destination = dossier_cible.join(&nom);
        fs::copy(source, &destination).map_err(|e| {
            erreur_io(
                format!(
                    "copie de « {} » vers {}",
                    source.display(),
                    destination.display()
                ),
                e,
            )
        })?;
        let chemin = match sous_dossier {
            Some(d) => format!("{d}/{nom}"),
            None => nom,
        };
        match genre {
            GenreFichierMarque::Logo if sous_dossier.is_none() => {
                marque.logo = Some(chemin.clone());
            }
            GenreFichierMarque::Police => {
                if let Some(f) = &famille {
                    rattacher_police(&mut marque, f, &chemin);
                }
            }
            _ => {}
        }
        importes.push(FichierImporte {
            genre,
            chemin,
            famille,
        });
    }
    ecrire(dossier_marque, &marque)?;
    Ok(importes)
}

/// Rattache un fichier à la police de même famille (casse ignorée) ou en crée une, dans la limite de
/// [`POLICES_MAX`].
fn rattacher_police(marque: &mut Marque, famille: &str, chemin: &str) {
    let existante = marque
        .polices
        .iter_mut()
        .find(|p| p.famille.to_lowercase() == famille.to_lowercase());
    if let Some(p) = existante {
        if !p.fichiers.iter().any(|f| f == chemin) {
            p.fichiers.push(chemin.to_string());
        }
    } else if marque.polices.len() < POLICES_MAX {
        let usage = if marque.polices.is_empty() {
            UsagePolice::Texte
        } else {
            UsagePolice::Autre
        };
        marque.polices.push(Police {
            famille: famille.to_string(),
            usage,
            fichiers: vec![chemin.to_string()],
        });
    }
}

/// Nom de famille d'un fichier de police : table `name` d'un ttf/otf (nameID 16 « famille
/// typographique » d'abord, sinon 1). woff et woff2 sont compressés : `None` (la décompression
/// n'en vaut pas la dépendance), tout comme pour un fichier illisible.
pub fn famille_de_police(fichier: &Path) -> Option<String> {
    let ext = extension_minuscule(fichier);
    if ext != "ttf" && ext != "otf" {
        return None;
    }
    let octets = fs::read(fichier).ok()?;
    let face = ttf_parser::Face::parse(&octets, 0).ok()?;
    [
        ttf_parser::name_id::TYPOGRAPHIC_FAMILY,
        ttf_parser::name_id::FAMILY,
    ]
    .into_iter()
    .find_map(|id| {
        face.names()
            .into_iter()
            .filter(|n| n.name_id == id)
            .filter_map(|n| n.to_string())
            .map(|s| s.trim().to_string())
            .find(|s| !s.is_empty())
    })
}

/// Format CSS d'après l'extension d'un fichier de police.
fn format_css(chemin: &str) -> Option<&'static str> {
    match extension_minuscule(Path::new(chemin)).as_str() {
        "woff2" => Some("woff2"),
        "woff" => Some("woff"),
        "ttf" => Some("truetype"),
        "otf" => Some("opentype"),
        _ => None,
    }
}

/// Graisse et style d'après le nom du fichier (`Plex-BoldItalic.woff2` donne 700 et italic).
fn graisse_et_style(chemin: &str) -> (u16, &'static str) {
    let nom = Path::new(chemin)
        .file_stem()
        .map(|s| s.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    let nom: String = nom.chars().filter(|c| c.is_alphanumeric()).collect();
    let style = if nom.contains("italic") || nom.contains("oblique") {
        "italic"
    } else {
        "normal"
    };
    // Les mots les plus longs d'abord : « extrabold » avant « bold », « semibold » avant « bold ».
    let table: [(&[&str], u16); 10] = [
        (&["extralight", "ultralight"], 200),
        (&["extrabold", "ultrabold"], 800),
        (&["semibold", "demibold"], 600),
        (&["thin", "hairline"], 100),
        (&["light"], 300),
        (&["medium"], 500),
        (&["black", "heavy"], 900),
        (&["bold"], 700),
        (&["regular", "normal", "book"], 400),
        (&[], 400),
    ];
    let graisse = table
        .iter()
        .find(|(mots, _)| mots.iter().any(|m| nom.contains(m)))
        .map_or(400, |(_, g)| *g);
    (graisse, style)
}

fn echapper_css(texte: &str) -> String {
    let mut sortie = String::with_capacity(texte.len());
    for c in texte.chars() {
        match c {
            '"' => sortie.push_str("\\\""),
            '\\' => sortie.push_str("\\\\"),
            c if c.is_control() => sortie.push(' '),
            c => sortie.push(c),
        }
    }
    sortie
}

/// Texte de `polices.css` pour une fiche : un `@font-face` par fichier de police, chemins relatifs à la
/// feuille (`polices/…`). `font-display: block` : le rendu image par image doit avoir la police.
pub fn polices_css(marque: &Marque) -> String {
    let mut css = String::from("/* Généré par Champ Libre depuis la fiche de la marque. */\n");
    for police in &marque.polices {
        for fichier in &police.fichiers {
            let Some(format) = format_css(fichier) else {
                continue;
            };
            if !chemin_relatif_sur(fichier) {
                continue;
            }
            let (graisse, style) = graisse_et_style(fichier);
            css.push_str(&format!(
                "\n@font-face {{\n  font-family: \"{}\";\n  src: url(\"{}\") format(\"{format}\");\n  font-weight: {graisse};\n  font-style: {style};\n  font-display: block;\n}}\n",
                echapper_css(&police.famille),
                echapper_css(&fichier.replace('\\', "/")),
            ));
        }
    }
    css
}

/// Copie `relatif` (chemin de la fiche) de la marque vers `cible`, en gardant le chemin relatif.
/// `false` si le chemin est dangereux ou le fichier absent.
fn copier_fichier(
    dossier_marque: &Path,
    cible: &Path,
    relatif: &str,
) -> Result<bool, ErreurMarque> {
    if !chemin_relatif_sur(relatif) {
        return Ok(false);
    }
    let relatif = relatif.replace('\\', "/");
    let source = dossier_marque.join(&relatif);
    if !source.is_file() {
        return Ok(false);
    }
    let destination = cible.join(&relatif);
    if let Some(parent) = destination.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| erreur_io(format!("création de {}", parent.display()), e))?;
    }
    fs::copy(&source, &destination).map_err(|e| {
        erreur_io(
            format!(
                "copie de {} vers {}",
                source.display(),
                destination.display()
            ),
            e,
        )
    })?;
    Ok(true)
}

fn ecrire_fichier(chemin: &Path, contenu: &str) -> Result<(), ErreurMarque> {
    fs::write(chemin, contenu)
        .map_err(|e| erreur_io(format!("écriture de {}", chemin.display()), e))
}

/// Copie la marque dans `<projet>/marque/` (remplace le contenu précédent de ce dossier) : logo, fichiers
/// de police de la fiche, `polices.css` et `marque.json`. La copie se fait d'abord dans un dossier
/// voisin, puis remplace l'ancien d'un coup : jamais de dossier à moitié copié. Les fichiers cités mais
/// absents (ou au chemin dangereux) sont signalés dans `manquants`.
pub fn copier_dans_projet(
    dossier_marque: &Path,
    dossier_projet: &Path,
) -> Result<BilanCopie, ErreurMarque> {
    let marque = lire(dossier_marque)?;
    let nouveau = dossier_projet.join(".marque-nouveau");
    let ancien = dossier_projet.join(".marque-ancien");
    for reste in [&nouveau, &ancien] {
        if reste.exists() {
            fs::remove_dir_all(reste)
                .map_err(|e| erreur_io(format!("nettoyage de {}", reste.display()), e))?;
        }
    }
    fs::create_dir_all(&nouveau)
        .map_err(|e| erreur_io(format!("création de {}", nouveau.display()), e))?;

    let resultat = preparer_copie(dossier_marque, &nouveau, marque);
    let mut bilan = match resultat {
        Ok(r) => r,
        Err(e) => {
            let _ = fs::remove_dir_all(&nouveau);
            return Err(e);
        }
    };

    let destination = dossier_projet.join(DOSSIER_MARQUE_PROJET);
    let a_remplacer = destination.exists();
    let echange = (|| {
        if a_remplacer {
            fs::rename(&destination, &ancien)
                .map_err(|e| erreur_io(format!("remplacement de {}", destination.display()), e))?;
        }
        if let Err(e) = fs::rename(&nouveau, &destination) {
            if a_remplacer {
                let _ = fs::rename(&ancien, &destination);
            }
            return Err(erreur_io(
                format!("remplacement de {}", destination.display()),
                e,
            ));
        }
        Ok(())
    })();
    if let Err(e) = echange {
        let _ = fs::remove_dir_all(&nouveau);
        return Err(e);
    }
    if a_remplacer {
        let _ = fs::remove_dir_all(&ancien);
    }
    bilan.fichiers = bilan
        .fichiers
        .into_iter()
        .map(|f| format!("{DOSSIER_MARQUE_PROJET}/{f}"))
        .collect();
    Ok(bilan)
}

/// Écrit le contenu de la copie dans `nouveau`. Les chemins du bilan sont relatifs à `marque/`
/// (le préfixe est ajouté par l'appelant).
fn preparer_copie(
    dossier_marque: &Path,
    nouveau: &Path,
    marque: Marque,
) -> Result<BilanCopie, ErreurMarque> {
    let mut fichiers = Vec::new();
    let mut manquants = Vec::new();
    let mut vus: HashSet<String> = HashSet::new();
    let mut a_copier: Vec<String> = Vec::new();
    a_copier.extend(marque.logo.iter().cloned());
    a_copier.extend(
        marque
            .polices
            .iter()
            .flat_map(|p| p.fichiers.iter().cloned()),
    );
    for relatif in a_copier {
        let normal = relatif.replace('\\', "/");
        if !vus.insert(normal.clone()) {
            continue;
        }
        if copier_fichier(dossier_marque, nouveau, &relatif)? {
            fichiers.push(normal);
        } else {
            manquants.push(normal);
        }
    }
    // La feuille ne cite que ce qui a vraiment été copié.
    let mut pour_css = marque.clone();
    for p in &mut pour_css.polices {
        p.fichiers
            .retain(|f| fichiers.contains(&f.replace('\\', "/")));
    }
    ecrire_fichier(&nouveau.join(FICHIER_POLICES_CSS), &polices_css(&pour_css))?;
    fichiers.push(FICHIER_POLICES_CSS.to_string());
    let mut json = serde_json::to_string_pretty(&marque)
        .map_err(|e| ErreurMarque::ContenuInvalide(e.to_string()))?;
    json.push('\n');
    ecrire_fichier(&nouveau.join(FICHIER_MARQUE), &json)?;
    fichiers.push(FICHIER_MARQUE.to_string());
    Ok(BilanCopie {
        fichiers,
        manquants,
    })
}

/// Retire `<projet>/marque/` quand le projet n'a plus de marque. Pas d'erreur s'il n'existe pas.
pub fn retirer_du_projet(dossier_projet: &Path) -> Result<(), ErreurMarque> {
    let dossier = dossier_projet.join(DOSSIER_MARQUE_PROJET);
    match fs::remove_dir_all(&dossier) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(erreur_io(
            format!("suppression de {}", dossier.display()),
            e,
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::marques::creer;

    /// Police minimale (tables `head`, `hhea`, `maxp`, `name`) construite à la main : assez pour que la
    /// table `name` se lise, sans glyphes.
    fn police_minimale(famille: &str, typographique: Option<&str>) -> Vec<u8> {
        fn utf16(s: &str) -> Vec<u8> {
            s.encode_utf16().flat_map(u16::to_be_bytes).collect()
        }
        let mut chaines: Vec<(u16, Vec<u8>)> = vec![(1, utf16(famille)), (2, utf16("Regular"))];
        if let Some(t) = typographique {
            chaines.push((16, utf16(t)));
        }
        let mut name = Vec::new();
        name.extend_from_slice(&0u16.to_be_bytes());
        name.extend_from_slice(&(chaines.len() as u16).to_be_bytes());
        name.extend_from_slice(&((6 + 12 * chaines.len()) as u16).to_be_bytes());
        let mut offset = 0u16;
        for (id, c) in &chaines {
            for v in [3u16, 1, 0x409, *id, c.len() as u16, offset] {
                name.extend_from_slice(&v.to_be_bytes());
            }
            offset += c.len() as u16;
        }
        for (_, c) in &chaines {
            name.extend_from_slice(c);
        }
        let mut head = vec![0u8; 54];
        head[0..4].copy_from_slice(&[0, 1, 0, 0]); // version 1.0
        head[12..16].copy_from_slice(&0x5F0F_3CF5u32.to_be_bytes()); // magic
        head[18..20].copy_from_slice(&1000u16.to_be_bytes()); // unitsPerEm
        let mut hhea = vec![0u8; 36];
        hhea[0..4].copy_from_slice(&[0, 1, 0, 0]);
        hhea[34..36].copy_from_slice(&1u16.to_be_bytes()); // numberOfHMetrics
        let mut maxp = vec![0u8; 6];
        maxp[0..4].copy_from_slice(&[0, 0, 0x50, 0]);
        maxp[4..6].copy_from_slice(&1u16.to_be_bytes());
        let mut tables = vec![
            (*b"head", head),
            (*b"hhea", hhea),
            (*b"maxp", maxp),
            (*b"name", name),
        ];
        tables.sort_by_key(|(tag, _)| *tag);
        let mut sortie = Vec::new();
        sortie.extend_from_slice(&[0, 1, 0, 0]);
        sortie.extend_from_slice(&(tables.len() as u16).to_be_bytes());
        sortie.extend_from_slice(&[0, 0, 0, 0, 0, 0]);
        let mut debut = 12 + 16 * tables.len();
        for (tag, donnees) in &tables {
            sortie.extend_from_slice(tag);
            sortie.extend_from_slice(&0u32.to_be_bytes());
            sortie.extend_from_slice(&(debut as u32).to_be_bytes());
            sortie.extend_from_slice(&(donnees.len() as u32).to_be_bytes());
            debut += donnees.len().div_ceil(4) * 4;
        }
        for (_, donnees) in &tables {
            sortie.extend_from_slice(donnees);
            sortie.resize(sortie.len().div_ceil(4) * 4, 0);
        }
        sortie
    }

    fn nouvelle_marque(racine: &Path) -> PathBuf {
        let (dossier, _) = creer(racine.join("marques"), "Atelier Lumen").unwrap();
        dossier
    }

    fn ecrire_source(dossier: &Path, nom: &str, contenu: &[u8]) -> PathBuf {
        fs::create_dir_all(dossier).unwrap();
        let p = dossier.join(nom);
        fs::write(&p, contenu).unwrap();
        p
    }

    #[test]
    fn genres_par_extension_sans_casse() {
        assert_eq!(genre_de(Path::new("a.SVG")), GenreFichierMarque::Logo);
        assert_eq!(genre_de(Path::new("a.jpeg")), GenreFichierMarque::Logo);
        assert_eq!(genre_de(Path::new("a.WOFF2")), GenreFichierMarque::Police);
        assert_eq!(genre_de(Path::new("a.otf")), GenreFichierMarque::Police);
        assert_eq!(genre_de(Path::new("a.pdf")), GenreFichierMarque::Charte);
        assert_eq!(
            genre_de(Path::new("sans_extension")),
            GenreFichierMarque::Charte
        );
    }

    #[test]
    fn premier_logo_a_la_racine_le_second_dans_la_charte() {
        let t = tempfile::tempdir().unwrap();
        let marque = nouvelle_marque(t.path());
        let src = t.path().join("src");
        let a = ecrire_source(&src, "Mon Logo.PNG", b"a");
        let b = ecrire_source(&src, "autre.svg", b"b");
        let pdf = ecrire_source(&src, "charte.pdf", b"c");
        let res = importer(&marque, &[a.clone(), b, pdf]).unwrap();
        assert_eq!(res[0].chemin, "logo.PNG");
        assert_eq!(res[1].chemin, "charte/autre.svg");
        assert_eq!(res[2].chemin, "charte/charte.pdf");
        assert_eq!(res[2].genre, GenreFichierMarque::Charte);
        assert!(a.exists(), "la source n'est jamais déplacée");
        assert!(marque.join("logo.PNG").is_file());
        assert_eq!(lire(&marque).unwrap().logo.as_deref(), Some("logo.PNG"));
        // Un logo déjà renseigné : le suivant va dans la charte.
        let c = ecrire_source(&src, "troisieme.png", b"d");
        let res = importer(&marque, &[c]).unwrap();
        assert_eq!(res[0].chemin, "charte/troisieme.png");
    }

    #[test]
    fn nom_pris_recoit_un_suffixe() {
        let t = tempfile::tempdir().unwrap();
        let marque = nouvelle_marque(t.path());
        let a = ecrire_source(&t.path().join("a"), "note.txt", b"1");
        let b = ecrire_source(&t.path().join("b"), "note.txt", b"2");
        let c = ecrire_source(&t.path().join("c"), "NOTE.txt", b"3");
        let res = importer(&marque, &[a, b]).unwrap();
        assert_eq!(res[0].chemin, "charte/note.txt");
        assert_eq!(res[1].chemin, "charte/note (2).txt");
        let res = importer(&marque, &[c]).unwrap();
        assert_eq!(res[0].chemin, "charte/NOTE (3).txt");
    }

    #[test]
    fn noms_rendus_portables() {
        // Pas de « : » en deuxième position : sous Windows, « a:… » se lit comme un lecteur.
        let (r, e) = nom_portable(Path::new("a?b*c.png"));
        assert_eq!((r.as_str(), e.as_str()), ("a_b_c", "png"));
        let (r, _) = nom_portable(Path::new("CON.txt"));
        assert_eq!(r, "_CON");
    }

    #[test]
    fn refuse_dossier_et_fichier_introuvable() {
        let t = tempfile::tempdir().unwrap();
        let marque = nouvelle_marque(t.path());
        let bon = ecrire_source(&t.path().join("s"), "ok.txt", b"x");
        let err = importer(&marque, &[t.path().to_path_buf()]).unwrap_err();
        assert!(err.to_string().contains("dossier"), "{err}");
        let err = importer(&marque, &[bon, t.path().join("absent.png")]).unwrap_err();
        assert!(err.to_string().contains("introuvable"), "{err}");
        assert!(!marque.join("charte/ok.txt").exists(), "rien n'est importé");
    }

    #[test]
    fn famille_lue_dans_la_table_name() {
        let t = tempfile::tempdir().unwrap();
        let simple = ecrire_source(t.path(), "a.ttf", &police_minimale("Plex Sans Bold", None));
        assert_eq!(
            famille_de_police(&simple).as_deref(),
            Some("Plex Sans Bold")
        );
        let typo = ecrire_source(
            t.path(),
            "b.otf",
            &police_minimale("Plex Sans Bold", Some("Plex Sans")),
        );
        assert_eq!(famille_de_police(&typo).as_deref(), Some("Plex Sans"));
        let faux = ecrire_source(t.path(), "c.ttf", b"pas une police");
        assert_eq!(famille_de_police(&faux), None);
        let woff = ecrire_source(t.path(), "d.woff2", b"wOF2");
        assert_eq!(famille_de_police(&woff), None);
        assert_eq!(famille_de_police(&t.path().join("absent.ttf")), None);
    }

    #[test]
    fn import_de_polices_rattache_par_famille() {
        let t = tempfile::tempdir().unwrap();
        let marque = nouvelle_marque(t.path());
        let src = t.path().join("src");
        let reg = ecrire_source(&src, "Plex-Regular.ttf", &police_minimale("Plex", None));
        let bold = ecrire_source(&src, "Plex-Bold.ttf", &police_minimale("PLEX", None));
        let mono = ecrire_source(&src, "Mono.otf", &police_minimale("Plex Mono", None));
        let inconnue = ecrire_source(&src, "X.woff2", b"wOF2");
        let res = importer(&marque, &[reg, bold, mono, inconnue]).unwrap();
        assert_eq!(res[0].famille.as_deref(), Some("Plex"));
        assert_eq!(res[3].famille, None);
        assert_eq!(res[3].chemin, "polices/X.woff2");
        let m = lire(&marque).unwrap();
        assert_eq!(m.polices.len(), 2, "pas de police créée pour l'inconnue");
        assert_eq!(m.polices[0].famille, "Plex");
        assert_eq!(m.polices[0].usage, UsagePolice::Texte);
        assert_eq!(
            m.polices[0].fichiers,
            ["polices/Plex-Regular.ttf", "polices/Plex-Bold.ttf"]
        );
        assert_eq!(m.polices[1].usage, UsagePolice::Autre);
    }

    #[test]
    fn import_respecte_la_limite_de_polices() {
        let t = tempfile::tempdir().unwrap();
        let marque = nouvelle_marque(t.path());
        let src = t.path().join("src");
        let fichiers: Vec<PathBuf> = (0..POLICES_MAX + 2)
            .map(|i| {
                ecrire_source(
                    &src,
                    &format!("f{i}.ttf"),
                    &police_minimale(&format!("Famille {i}"), None),
                )
            })
            .collect();
        importer(&marque, &fichiers).unwrap();
        assert_eq!(lire(&marque).unwrap().polices.len(), POLICES_MAX);
        assert!(marque.join("polices/f7.ttf").is_file());
    }

    fn marque_avec_polices() -> Marque {
        let mut m = Marque::nouvelle("Test");
        m.polices = vec![Police {
            famille: "Plex \"Sans\"".into(),
            usage: UsagePolice::Texte,
            fichiers: vec![
                "polices/Plex-Regular.woff2".into(),
                "polices/Plex-SemiBold.woff".into(),
                "polices/Plex-BoldItalic.ttf".into(),
                "polices/Plex-Light.otf".into(),
                "polices/lisez-moi.txt".into(),
                "../dehors.ttf".into(),
            ],
        }];
        m
    }

    #[test]
    fn feuille_css() {
        let css = polices_css(&marque_avec_polices());
        assert!(css.starts_with("/* Généré par Champ Libre depuis la fiche de la marque. */"));
        assert_eq!(css.matches("@font-face").count(), 4);
        assert!(css.contains("font-family: \"Plex \\\"Sans\\\"\";"));
        assert!(css.contains("src: url(\"polices/Plex-Regular.woff2\") format(\"woff2\");"));
        assert!(css.contains("format(\"woff\");\n  font-weight: 600;"));
        assert!(css.contains("format(\"truetype\");\n  font-weight: 700;\n  font-style: italic;"));
        assert!(css.contains("format(\"opentype\");\n  font-weight: 300;"));
        assert!(css.contains("font-display: block;"));
        assert!(!css.contains("dehors"));
        assert!(!css.contains("lisez-moi"));
    }

    fn marque_complete(t: &Path) -> PathBuf {
        let marque = nouvelle_marque(t);
        let src = t.join("src");
        let logo = ecrire_source(&src, "logo.svg", b"<svg/>");
        let police = ecrire_source(&src, "Plex-Bold.ttf", &police_minimale("Plex", None));
        importer(&marque, &[logo, police]).unwrap();
        marque
    }

    #[test]
    fn copie_dans_le_projet() {
        let t = tempfile::tempdir().unwrap();
        let marque = marque_complete(t.path());
        let projet = t.path().join("projet");
        fs::create_dir_all(&projet).unwrap();
        let bilan = copier_dans_projet(&marque, &projet).unwrap();
        assert!(bilan.manquants.is_empty());
        assert_eq!(
            bilan.fichiers,
            [
                "marque/logo.svg",
                "marque/polices/Plex-Bold.ttf",
                "marque/polices.css",
                "marque/marque.json"
            ]
        );
        for f in &bilan.fichiers {
            assert!(projet.join(f).is_file(), "{f}");
        }
        let css = fs::read_to_string(projet.join("marque/polices.css")).unwrap();
        assert!(css.contains("url(\"polices/Plex-Bold.ttf\")"));
        assert!(lire(projet.join("marque")).is_ok());
        assert!(!projet.join(".marque-nouveau").exists());
        assert!(!projet.join(".marque-ancien").exists());
    }

    #[test]
    fn copie_signale_les_fichiers_manquants_et_dangereux() {
        let t = tempfile::tempdir().unwrap();
        let marque = marque_complete(t.path());
        let mut m = lire(&marque).unwrap();
        m.polices[0].fichiers.push("polices/disparu.ttf".into());
        m.polices[0].fichiers.push("../secret.ttf".into());
        // `ecrire` refuse le chemin dangereux : on écrit la fiche à la main.
        fs::write(
            marque.join(FICHIER_MARQUE),
            serde_json::to_string(&m).unwrap(),
        )
        .unwrap();
        fs::remove_file(marque.join("logo.svg")).unwrap();
        let projet = t.path().join("projet");
        fs::create_dir_all(&projet).unwrap();
        let bilan = copier_dans_projet(&marque, &projet).unwrap();
        assert_eq!(
            bilan.manquants,
            ["logo.svg", "polices/disparu.ttf", "../secret.ttf"]
        );
        let css = fs::read_to_string(projet.join("marque/polices.css")).unwrap();
        assert!(!css.contains("disparu"));
        assert!(!t.path().join("secret.ttf").exists());
    }

    #[test]
    fn copie_remplace_la_precedente_et_retrait() {
        let t = tempfile::tempdir().unwrap();
        let marque = marque_complete(t.path());
        let projet = t.path().join("projet");
        fs::create_dir_all(projet.join("marque")).unwrap();
        fs::write(projet.join("marque/vieux.txt"), "ancien").unwrap();
        copier_dans_projet(&marque, &projet).unwrap();
        assert!(!projet.join("marque/vieux.txt").exists());
        assert!(projet.join("marque/logo.svg").is_file());
        // Une seconde copie fonctionne aussi.
        copier_dans_projet(&marque, &projet).unwrap();
        assert!(projet.join("marque/marque.json").is_file());

        retirer_du_projet(&projet).unwrap();
        assert!(!projet.join("marque").exists());
        retirer_du_projet(&projet).unwrap();
    }

    #[test]
    fn copie_refuse_un_dossier_qui_n_est_pas_une_marque() {
        let t = tempfile::tempdir().unwrap();
        let err = copier_dans_projet(t.path(), t.path()).unwrap_err();
        assert!(matches!(err, ErreurMarque::FichierAbsent(_)));
    }
}
