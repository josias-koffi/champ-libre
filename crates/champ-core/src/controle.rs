//! Contrôle de charte : couleurs et polices d'une composition comparées à la fiche de la marque.
//!
//! Une composition est un fichier HTML (plus des `.css` voisins) écrit par l'agent : CSS dans
//! `<style>`, attributs `style="…"`, et JS GSAP (`{ color: "#ff0000" }`). Un petit scanneur à la main
//! (sans dépendance) repère les déclarations de couleur et de police, puis les compare à la charte.
//!
//! Ce qui est regardé :
//! - les couleurs, seulement dans la valeur d'une propriété de couleur (`color`, `background*`,
//!   `border*`, `outline*`, `fill`, `stroke`, `box-shadow`, `text-shadow`, `*-color`, `--variable`…),
//!   en CSS comme en JS (`backgroundColor` vaut `background-color`) ; un `#id` de sélecteur, du texte
//!   visible, une URL (`url(…)`, `src=`, `href=`) ou un commentaire ne sont jamais pris pour une couleur ;
//! - les polices, via `font-family` / `fontFamily` (pas le raccourci `font:`).
//!
//! Règles de comparaison :
//! - une couleur est conforme si chacun de ses canaux est à ±2 de celui d'une couleur de la charte
//!   (absorbe les arrondis) ; l'alpha est ignoré ;
//! - le noir `#000000` et le blanc `#ffffff` purs sont signalés comme les autres, sauf s'ils figurent
//!   dans la charte ;
//! - la première famille non générique d'un `font-family` doit être une famille de la charte
//!   (insensible à la casse et aux guillemets) ; `serif`, `sans-serif`, `system-ui`, `inherit`… sont
//!   permis en repli, `var(--x)` est ignoré ;
//! - une marque sans couleur (ou sans police) ne produit aucun écart de ce genre.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::marques::{Couleur, Marque, UsagePolice};

/// Écart maximal par canal (0 à 255) pour considérer deux couleurs comme identiques.
const TOLERANCE: i32 = 2;

/// Profondeur maximale de la recherche de fichiers dans un dossier de composition.
const PROFONDEUR_MAX: usize = 8;

/// Nature d'un écart.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub enum GenreEcart {
    Couleur,
    Police,
}

/// Une couleur ou une police hors charte, à un endroit précis d'un fichier.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct Ecart {
    pub genre: GenreEcart,
    /// Valeur telle qu'écrite (`rgb(255, 0, 0)`, `"Arial"`).
    pub valeur: String,
    /// Couleur : `#rrggbb` en minuscules. Police : famille sans guillemets.
    pub valeur_normalisee: String,
    /// Chemin relatif au projet, avec `/`. Vide pour [`controler`] sur un simple texte.
    pub fichier: String,
    /// Numéro de ligne, à partir de 1.
    pub ligne: u32,
    /// Numéro de colonne (en caractères), à partir de 1.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub colonne: Option<u32>,
    /// Couleur : la plus proche de la charte (« Nom #rrggbb »). Police : la famille de la charte.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub suggestion: Option<String>,
}

/// Résultat du contrôle d'un ensemble de fichiers.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct RapportControle {
    pub ecarts: Vec<Ecart>,
    /// Chemins relatifs (avec `/`) des fichiers lus.
    pub fichiers_controles: Vec<String>,
}

/// Erreur de lecture pendant le contrôle.
#[derive(Debug, thiserror::Error)]
pub enum ErreurControle {
    #[error("lecture de « {} » impossible : {source}", chemin.display())]
    Lecture {
        chemin: PathBuf,
        #[source]
        source: io::Error,
    },
}

impl RapportControle {
    /// Phrase pour la personne et pour l'agent. Les valeurs répétées sont regroupées.
    pub fn resume(&self) -> String {
        if self.ecarts.is_empty() {
            return "Conforme à la charte.".to_string();
        }
        let mut phrases = Vec::new();
        for (genre, un, plusieurs, indice) in [
            (GenreEcart::Couleur, "couleur", "couleurs", "la plus proche"),
            (GenreEcart::Police, "police", "polices", "charte"),
        ] {
            let groupes = self.grouper(genre);
            if groupes.is_empty() {
                continue;
            }
            let mot = if groupes.len() == 1 { un } else { plusieurs };
            let elements: Vec<String> = groupes
                .iter()
                .map(|g| {
                    let mut detail = lieux(g);
                    if let Some(s) = &g[0].suggestion {
                        detail.push_str(&format!(" ; {indice} : {s}"));
                    }
                    format!("{} ({detail})", g[0].valeur_normalisee)
                })
                .collect();
            phrases.push(format!(
                "{} {mot} hors charte : {}.",
                groupes.len(),
                elements.join(", ")
            ));
        }
        phrases.join(" ")
    }

    /// Écarts d'un genre, regroupés par valeur normalisée (ordre de première apparition).
    fn grouper(&self, genre: GenreEcart) -> Vec<Vec<&Ecart>> {
        let mut groupes: Vec<(String, Vec<&Ecart>)> = Vec::new();
        for e in self.ecarts.iter().filter(|e| e.genre == genre) {
            let cle = e.valeur_normalisee.to_lowercase();
            match groupes.iter_mut().find(|(k, _)| *k == cle) {
                Some((_, v)) => v.push(e),
                None => groupes.push((cle, vec![e])),
            }
        }
        groupes.into_iter().map(|(_, v)| v).collect()
    }
}

/// « scenes/16x9/index.html, lignes 12 et 30 ; autre.css, ligne 4 ».
fn lieux(groupe: &[&Ecart]) -> String {
    let mut par_fichier: Vec<(&str, Vec<u32>)> = Vec::new();
    for e in groupe {
        match par_fichier.iter_mut().find(|(f, _)| *f == e.fichier) {
            Some((_, l)) => {
                if !l.contains(&e.ligne) {
                    l.push(e.ligne);
                }
            }
            None => par_fichier.push((&e.fichier, vec![e.ligne])),
        }
    }
    par_fichier
        .iter()
        .map(|(f, l)| {
            let lignes = match l.as_slice() {
                [seule] => format!("ligne {seule}"),
                _ if l.len() > 6 => {
                    let debut: Vec<String> = l[..6].iter().map(u32::to_string).collect();
                    format!("lignes {}…", debut.join(", "))
                }
                _ => {
                    let (dernier, debut) = l.split_last().expect("au moins deux lignes");
                    let debut: Vec<String> = debut.iter().map(u32::to_string).collect();
                    format!("lignes {} et {dernier}", debut.join(", "))
                }
            };
            if f.is_empty() {
                lignes
            } else {
                format!("{f}, {lignes}")
            }
        })
        .collect::<Vec<_>>()
        .join(" ; ")
}

/// Contrôle le texte d'un fichier. Le champ `fichier` des écarts reste vide.
pub fn controler(texte: &str, marque: &Marque) -> Vec<Ecart> {
    analyser(texte, marque, "")
}

/// Lit et contrôle des fichiers. Les chemins relatifs sont résolus depuis `racine_projet` ; les chemins
/// du rapport sont relatifs à la racine, avec `/`.
pub fn controler_fichiers(
    racine_projet: &Path,
    fichiers: &[PathBuf],
    marque: &Marque,
) -> Result<RapportControle, ErreurControle> {
    let mut rapport = RapportControle::default();
    for f in fichiers {
        let absolu = if f.is_absolute() {
            f.clone()
        } else {
            racine_projet.join(f)
        };
        let texte = fs::read_to_string(&absolu).map_err(|source| ErreurControle::Lecture {
            chemin: absolu.clone(),
            source,
        })?;
        let relatif = chemin_relatif(racine_projet, &absolu);
        rapport.ecarts.extend(analyser(&texte, marque, &relatif));
        rapport.fichiers_controles.push(relatif);
    }
    Ok(rapport)
}

/// Contrôle toute une composition : `dossier_scene` (relatif à la racine, ex. `scenes/16x9`).
pub fn controler_composition(
    racine_projet: &Path,
    dossier_scene: &Path,
    marque: &Marque,
) -> Result<RapportControle, ErreurControle> {
    let fichiers = fichiers_a_controler(&racine_projet.join(dossier_scene))?;
    controler_fichiers(racine_projet, &fichiers, marque)
}

/// Les `.html`, `.htm` et `.css` d'un dossier de composition (récursif, trié). Ignore les fichiers et
/// dossiers cachés, `node_modules` et les liens symboliques. Un dossier absent donne une liste vide.
/// Les chemins renvoyés sont préfixés par `dossier`.
pub fn fichiers_a_controler(dossier: &Path) -> Result<Vec<PathBuf>, ErreurControle> {
    let mut trouves = Vec::new();
    parcourir(dossier, 0, &mut trouves)?;
    trouves.sort();
    Ok(trouves)
}

fn parcourir(
    dossier: &Path,
    profondeur: usize,
    trouves: &mut Vec<PathBuf>,
) -> Result<(), ErreurControle> {
    let lecture = match fs::read_dir(dossier) {
        Ok(l) => l,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(source) => {
            return Err(ErreurControle::Lecture {
                chemin: dossier.to_path_buf(),
                source,
            })
        }
    };
    for entree in lecture.flatten() {
        let nom = entree.file_name().to_string_lossy().into_owned();
        if nom.starts_with('.') || nom == "node_modules" {
            continue;
        }
        let Ok(type_fichier) = entree.file_type() else {
            continue;
        };
        let chemin = entree.path();
        if type_fichier.is_dir() {
            if profondeur < PROFONDEUR_MAX {
                parcourir(&chemin, profondeur + 1, trouves)?;
            }
        } else if type_fichier.is_file() {
            let ext = chemin
                .extension()
                .map(|e| e.to_string_lossy().to_lowercase())
                .unwrap_or_default();
            if matches!(ext.as_str(), "html" | "htm" | "css") {
                trouves.push(chemin);
            }
        }
    }
    Ok(())
}

fn chemin_relatif(racine: &Path, chemin: &Path) -> String {
    let relatif = chemin.strip_prefix(racine).unwrap_or(chemin);
    relatif
        .components()
        .filter_map(|c| match c {
            std::path::Component::Normal(s) => Some(s.to_string_lossy().into_owned()),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("/")
}

// ---------------------------------------------------------------------------------------------
// Couleurs
// ---------------------------------------------------------------------------------------------

type Rvb = [u8; 3];

/// Les 148 noms de couleur CSS (hors `transparent` et `currentColor`).
const NOMS_CSS: &[(&str, u32)] = &[
    ("aliceblue", 0xf0f8ff),
    ("antiquewhite", 0xfaebd7),
    ("aqua", 0x00ffff),
    ("aquamarine", 0x7fffd4),
    ("azure", 0xf0ffff),
    ("beige", 0xf5f5dc),
    ("bisque", 0xffe4c4),
    ("black", 0x000000),
    ("blanchedalmond", 0xffebcd),
    ("blue", 0x0000ff),
    ("blueviolet", 0x8a2be2),
    ("brown", 0xa52a2a),
    ("burlywood", 0xdeb887),
    ("cadetblue", 0x5f9ea0),
    ("chartreuse", 0x7fff00),
    ("chocolate", 0xd2691e),
    ("coral", 0xff7f50),
    ("cornflowerblue", 0x6495ed),
    ("cornsilk", 0xfff8dc),
    ("crimson", 0xdc143c),
    ("cyan", 0x00ffff),
    ("darkblue", 0x00008b),
    ("darkcyan", 0x008b8b),
    ("darkgoldenrod", 0xb8860b),
    ("darkgray", 0xa9a9a9),
    ("darkgreen", 0x006400),
    ("darkgrey", 0xa9a9a9),
    ("darkkhaki", 0xbdb76b),
    ("darkmagenta", 0x8b008b),
    ("darkolivegreen", 0x556b2f),
    ("darkorange", 0xff8c00),
    ("darkorchid", 0x9932cc),
    ("darkred", 0x8b0000),
    ("darksalmon", 0xe9967a),
    ("darkseagreen", 0x8fbc8f),
    ("darkslateblue", 0x483d8b),
    ("darkslategray", 0x2f4f4f),
    ("darkslategrey", 0x2f4f4f),
    ("darkturquoise", 0x00ced1),
    ("darkviolet", 0x9400d3),
    ("deeppink", 0xff1493),
    ("deepskyblue", 0x00bfff),
    ("dimgray", 0x696969),
    ("dimgrey", 0x696969),
    ("dodgerblue", 0x1e90ff),
    ("firebrick", 0xb22222),
    ("floralwhite", 0xfffaf0),
    ("forestgreen", 0x228b22),
    ("fuchsia", 0xff00ff),
    ("gainsboro", 0xdcdcdc),
    ("ghostwhite", 0xf8f8ff),
    ("gold", 0xffd700),
    ("goldenrod", 0xdaa520),
    ("gray", 0x808080),
    ("grey", 0x808080),
    ("green", 0x008000),
    ("greenyellow", 0xadff2f),
    ("honeydew", 0xf0fff0),
    ("hotpink", 0xff69b4),
    ("indianred", 0xcd5c5c),
    ("indigo", 0x4b0082),
    ("ivory", 0xfffff0),
    ("khaki", 0xf0e68c),
    ("lavender", 0xe6e6fa),
    ("lavenderblush", 0xfff0f5),
    ("lawngreen", 0x7cfc00),
    ("lemonchiffon", 0xfffacd),
    ("lightblue", 0xadd8e6),
    ("lightcoral", 0xf08080),
    ("lightcyan", 0xe0ffff),
    ("lightgoldenrodyellow", 0xfafad2),
    ("lightgray", 0xd3d3d3),
    ("lightgreen", 0x90ee90),
    ("lightgrey", 0xd3d3d3),
    ("lightpink", 0xffb6c1),
    ("lightsalmon", 0xffa07a),
    ("lightseagreen", 0x20b2aa),
    ("lightskyblue", 0x87cefa),
    ("lightslategray", 0x778899),
    ("lightslategrey", 0x778899),
    ("lightsteelblue", 0xb0c4de),
    ("lightyellow", 0xffffe0),
    ("lime", 0x00ff00),
    ("limegreen", 0x32cd32),
    ("linen", 0xfaf0e6),
    ("magenta", 0xff00ff),
    ("maroon", 0x800000),
    ("mediumaquamarine", 0x66cdaa),
    ("mediumblue", 0x0000cd),
    ("mediumorchid", 0xba55d3),
    ("mediumpurple", 0x9370db),
    ("mediumseagreen", 0x3cb371),
    ("mediumslateblue", 0x7b68ee),
    ("mediumspringgreen", 0x00fa9a),
    ("mediumturquoise", 0x48d1cc),
    ("mediumvioletred", 0xc71585),
    ("midnightblue", 0x191970),
    ("mintcream", 0xf5fffa),
    ("mistyrose", 0xffe4e1),
    ("moccasin", 0xffe4b5),
    ("navajowhite", 0xffdead),
    ("navy", 0x000080),
    ("oldlace", 0xfdf5e6),
    ("olive", 0x808000),
    ("olivedrab", 0x6b8e23),
    ("orange", 0xffa500),
    ("orangered", 0xff4500),
    ("orchid", 0xda70d6),
    ("palegoldenrod", 0xeee8aa),
    ("palegreen", 0x98fb98),
    ("paleturquoise", 0xafeeee),
    ("palevioletred", 0xdb7093),
    ("papayawhip", 0xffefd5),
    ("peachpuff", 0xffdab9),
    ("peru", 0xcd853f),
    ("pink", 0xffc0cb),
    ("plum", 0xdda0dd),
    ("powderblue", 0xb0e0e6),
    ("purple", 0x800080),
    ("rebeccapurple", 0x663399),
    ("red", 0xff0000),
    ("rosybrown", 0xbc8f8f),
    ("royalblue", 0x4169e1),
    ("saddlebrown", 0x8b4513),
    ("salmon", 0xfa8072),
    ("sandybrown", 0xf4a460),
    ("seagreen", 0x2e8b57),
    ("seashell", 0xfff5ee),
    ("sienna", 0xa0522d),
    ("silver", 0xc0c0c0),
    ("skyblue", 0x87ceeb),
    ("slateblue", 0x6a5acd),
    ("slategray", 0x708090),
    ("slategrey", 0x708090),
    ("snow", 0xfffafa),
    ("springgreen", 0x00ff7f),
    ("steelblue", 0x4682b4),
    ("tan", 0xd2b48c),
    ("teal", 0x008080),
    ("thistle", 0xd8bfd8),
    ("tomato", 0xff6347),
    ("turquoise", 0x40e0d0),
    ("violet", 0xee82ee),
    ("wheat", 0xf5deb3),
    ("white", 0xffffff),
    ("whitesmoke", 0xf5f5f5),
    ("yellow", 0xffff00),
    ("yellowgreen", 0x9acd32),
];

fn nom_css(nom: &str) -> Option<Rvb> {
    NOMS_CSS.iter().find(|(n, _)| *n == nom).map(|(_, v)| {
        [
            u8::try_from((v >> 16) & 0xff).unwrap_or(0),
            u8::try_from((v >> 8) & 0xff).unwrap_or(0),
            u8::try_from(v & 0xff).unwrap_or(0),
        ]
    })
}

/// `rgb` d'une suite de chiffres hexadécimaux (sans le `#`) de 3, 4, 6 ou 8 caractères.
fn hex_vers_rvb(chiffres: &[char]) -> Option<Rvb> {
    let v: Vec<u8> = chiffres
        .iter()
        .map(|c| c.to_digit(16).and_then(|d| u8::try_from(d).ok()))
        .collect::<Option<_>>()?;
    match v.len() {
        3 | 4 => Some([v[0] * 17, v[1] * 17, v[2] * 17]),
        6 | 8 => Some([v[0] * 16 + v[1], v[2] * 16 + v[3], v[4] * 16 + v[5]]),
        _ => None,
    }
}

fn rvb_en_hex(c: Rvb) -> String {
    format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2])
}

fn canal(x: f64) -> u8 {
    // Borné entre 0 et 255 : la conversion ne tronque rien.
    x.clamp(0.0, 255.0).round() as u8
}

fn nombre(t: &str) -> Option<f64> {
    if t.eq_ignore_ascii_case("none") {
        return Some(0.0);
    }
    t.parse::<f64>().ok().filter(|x| x.is_finite())
}

fn pourcent_ou_nombre(t: &str, echelle: f64) -> Option<f64> {
    match t.strip_suffix('%') {
        Some(p) => nombre(p).map(|x| x * echelle / 100.0),
        None => nombre(t),
    }
}

/// Teinte en degrés, avec `deg`, `turn`, `rad` ou `grad` facultatifs.
fn teinte(t: &str) -> Option<f64> {
    let t = t.to_ascii_lowercase();
    let degres = if let Some(x) = t.strip_suffix("deg") {
        nombre(x)?
    } else if let Some(x) = t.strip_suffix("turn") {
        nombre(x)? * 360.0
    } else if let Some(x) = t.strip_suffix("grad") {
        nombre(x)? * 0.9
    } else if let Some(x) = t.strip_suffix("rad") {
        nombre(x)?.to_degrees()
    } else {
        nombre(&t)?
    };
    Some(degres.rem_euclid(360.0))
}

/// `rgb()`, `rgba()`, `hsl()` ou `hsla()` : virgules ou espaces, `/ alpha`, pourcentages.
fn fonction_vers_rvb(nom: &str, args: &str) -> Option<Rvb> {
    if args.contains("var(") {
        return None;
    }
    let jetons: Vec<&str> = args
        .split(|c: char| c == ',' || c == '/' || c.is_whitespace())
        .filter(|s| !s.is_empty())
        .collect();
    if jetons.len() < 3 {
        return None;
    }
    if nom.starts_with("rgb") {
        Some([
            canal(pourcent_ou_nombre(jetons[0], 255.0)?),
            canal(pourcent_ou_nombre(jetons[1], 255.0)?),
            canal(pourcent_ou_nombre(jetons[2], 255.0)?),
        ])
    } else {
        let h = teinte(jetons[0])?;
        let s = (pourcent_ou_nombre(jetons[1], 1.0)?
            / if jetons[1].ends_with('%') { 1.0 } else { 100.0 })
        .clamp(0.0, 1.0);
        let l = (pourcent_ou_nombre(jetons[2], 1.0)?
            / if jetons[2].ends_with('%') { 1.0 } else { 100.0 })
        .clamp(0.0, 1.0);
        let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
        let x = c * (1.0 - ((h / 60.0) % 2.0 - 1.0).abs());
        let m = l - c / 2.0;
        let (r, g, b) = match h {
            h if h < 60.0 => (c, x, 0.0),
            h if h < 120.0 => (x, c, 0.0),
            h if h < 180.0 => (0.0, c, x),
            h if h < 240.0 => (0.0, x, c),
            h if h < 300.0 => (x, 0.0, c),
            _ => (c, 0.0, x),
        };
        Some([
            canal((r + m) * 255.0),
            canal((g + m) * 255.0),
            canal((b + m) * 255.0),
        ])
    }
}

fn proche(a: Rvb, b: Rvb) -> bool {
    a.iter()
        .zip(b.iter())
        .all(|(x, y)| (i32::from(*x) - i32::from(*y)).abs() <= TOLERANCE)
}

fn distance2(a: Rvb, b: Rvb) -> i32 {
    a.iter()
        .zip(b.iter())
        .map(|(x, y)| (i32::from(*x) - i32::from(*y)).pow(2))
        .sum()
}

// ---------------------------------------------------------------------------------------------
// Scanneur
// ---------------------------------------------------------------------------------------------

fn est_ident(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_' || c == '-'
}

fn est_guillemet(c: char) -> bool {
    c == '"' || c == '\''
}

fn commence_par(texte: &[char], i: usize, motif: &str) -> bool {
    motif
        .chars()
        .enumerate()
        .all(|(k, c)| texte.get(i + k) == Some(&c))
}

fn chercher(texte: &[char], depuis: usize, motif: &str) -> Option<usize> {
    (depuis..texte.len()).find(|&i| commence_par(texte, i, motif))
}

fn blanchir(m: &mut [char], a: usize, b: usize) {
    for c in m.iter_mut().take(b).skip(a) {
        if *c != '\n' {
            *c = ' ';
        }
    }
}

/// Remplace par des espaces (les retours à la ligne restent) les commentaires et le contenu des URL,
/// pour garder les positions. Renvoie aussi les plages des attributs `style="…"`.
fn masquer(orig: &[char]) -> (Vec<char>, Vec<(usize, usize)>) {
    let n = orig.len();
    let mut m = orig.to_vec();
    let mut styles = Vec::new();
    let mut i = 0;
    while i < n {
        let c = orig[i];
        if commence_par(orig, i, "/*") {
            let fin = chercher(orig, i + 2, "*/").map_or(n, |p| p + 2);
            blanchir(&mut m, i, fin);
            i = fin;
        } else if commence_par(orig, i, "<!--") {
            let fin = chercher(orig, i + 4, "-->").map_or(n, |p| p + 3);
            blanchir(&mut m, i, fin);
            i = fin;
        } else if commence_par(orig, i, "//")
            && (i == 0
                || matches!(
                    orig[i - 1],
                    ' ' | '\t' | '\n' | '\r' | ';' | '{' | '}' | ','
                ))
        {
            let fin = (i..n).find(|&p| orig[p] == '\n').unwrap_or(n);
            blanchir(&mut m, i, fin);
            i = fin;
        } else if c.is_ascii_alphabetic() && (i == 0 || !est_ident(orig[i - 1])) {
            let mut e = i;
            while e < n && est_ident(orig[e]) {
                e += 1;
            }
            let mot: String = orig[i..e].iter().collect::<String>().to_ascii_lowercase();
            if mot == "url" && orig.get(e) == Some(&'(') {
                let fin = (e..n).find(|&p| orig[p] == ')').unwrap_or(n);
                blanchir(&mut m, e + 1, fin);
                i = fin;
                continue;
            }
            if matches!(
                mot.as_str(),
                "src" | "href" | "poster" | "action" | "srcset" | "data-src" | "style"
            ) {
                let mut k = e;
                while k < n && matches!(orig[k], ' ' | '\t') {
                    k += 1;
                }
                if orig.get(k) == Some(&'=') {
                    k += 1;
                    while k < n && matches!(orig[k], ' ' | '\t') {
                        k += 1;
                    }
                    if k < n && est_guillemet(orig[k]) {
                        let q = orig[k];
                        let fin = (k + 1..n).find(|&p| orig[p] == q).unwrap_or(n);
                        if mot == "style" {
                            styles.push((k + 1, fin));
                            i = k + 1;
                        } else {
                            blanchir(&mut m, k + 1, fin);
                            i = fin;
                        }
                        continue;
                    }
                }
            }
            i = e;
        } else {
            i += 1;
        }
    }
    (m, styles)
}

/// `backgroundColor` devient `background-color` ; les `--variables` restent telles quelles.
fn en_kebab(cle: &str) -> String {
    if cle.starts_with("--") {
        return cle.to_string();
    }
    let mut s = String::new();
    for (i, c) in cle.chars().enumerate() {
        if c.is_ascii_uppercase() {
            if i > 0 {
                s.push('-');
            }
            s.push(c.to_ascii_lowercase());
        } else {
            s.push(c);
        }
    }
    s
}

fn cle_couleur(k: &str) -> bool {
    k.starts_with("--")
        || k.ends_with("-color")
        || matches!(
            k,
            "color" | "fill" | "stroke" | "box-shadow" | "text-shadow" | "filter"
        )
        || [
            "background",
            "border",
            "outline",
            "text-decoration",
            "column-rule",
            "text-emphasis",
            "-webkit-text-stroke",
        ]
        .iter()
        .any(|p| k.starts_with(p))
}

/// Clés qu'on accepte aussi avec `=` (attributs SVG).
fn cle_attribut(k: &str) -> bool {
    matches!(
        k,
        "fill" | "stroke" | "color" | "stop-color" | "flood-color" | "lighting-color"
    )
}

/// Fin de la valeur CSS commencée en `debut` : `;`, `}`, `{`, `<`, fin d'attribut `style`, `)` en trop,
/// ou fin de ligne (sauf si la ligne finit par une virgule ou une parenthèse est ouverte).
fn fin_valeur_css(m: &[char], debut: usize, fin_region: Option<usize>) -> usize {
    let mut profondeur = 0usize;
    let mut dernier: Option<char> = None;
    let mut p = debut;
    while p < m.len() {
        if fin_region == Some(p) {
            return p;
        }
        let c = m[p];
        match c {
            ';' | '}' | '{' | '<' => return p,
            '"' | '\'' => match (p + 1..m.len()).find(|&q| m[q] == c || m[q] == '\n') {
                Some(q) if m[q] == c => {
                    p = q;
                    dernier = Some(c);
                }
                _ => return p,
            },
            '(' => profondeur += 1,
            ')' => {
                if profondeur == 0 {
                    return p;
                }
                profondeur -= 1;
            }
            '\n' if profondeur == 0 && dernier.is_some() && dernier != Some(',') => return p,
            _ => {}
        }
        if !c.is_whitespace() && c != '"' && c != '\'' {
            dernier = Some(c);
        }
        p += 1;
    }
    m.len()
}

struct Trouvee {
    debut: usize,
    ecrit: String,
    rvb: Rvb,
}

/// Couleurs d'une valeur. `en_chaine` : la valeur vient d'une chaîne JS ou d'un attribut ; sinon les
/// chaînes entre guillemets (CSS) sont sautées.
fn couleurs_dans(v: &[char], base: usize, en_chaine: bool) -> Vec<Trouvee> {
    let mut res = Vec::new();
    let mut k = 0;
    while k < v.len() {
        let c = v[k];
        if !en_chaine && est_guillemet(c) {
            k = v[k + 1..]
                .iter()
                .position(|&x| x == c)
                .map_or(v.len(), |p| k + p + 2);
            continue;
        }
        let apres_ident = k > 0 && (est_ident(v[k - 1]) || v[k - 1] == '.');
        if c == '#' && !apres_ident {
            let n = v[k + 1..]
                .iter()
                .take_while(|x| x.is_ascii_hexdigit())
                .count();
            let suite = v.get(k + 1 + n).copied();
            if matches!(n, 3 | 4 | 6 | 8) && !suite.is_some_and(est_ident) {
                if let Some(rvb) = hex_vers_rvb(&v[k + 1..k + 1 + n]) {
                    res.push(Trouvee {
                        debut: base + k,
                        ecrit: v[k..k + 1 + n].iter().collect(),
                        rvb,
                    });
                }
            }
            k += 1 + n;
        } else if c.is_ascii_alphabetic() && !apres_ident {
            let n = v[k..].iter().take_while(|&&x| est_ident(x)).count();
            let mot: String = v[k..k + n].iter().collect();
            let bas = mot.to_ascii_lowercase();
            if v.get(k + n) == Some(&'(') {
                if matches!(bas.as_str(), "rgb" | "rgba" | "hsl" | "hsla") {
                    if let Some(fin) = fermeture(v, k + n) {
                        let args: String = v[k + n + 1..fin].iter().collect();
                        if let Some(rvb) = fonction_vers_rvb(&bas, &args) {
                            res.push(Trouvee {
                                debut: base + k,
                                ecrit: v[k..=fin].iter().collect(),
                                rvb,
                            });
                        }
                        k = fin + 1;
                        continue;
                    }
                }
            } else if let Some(rvb) = nom_css(&bas) {
                res.push(Trouvee {
                    debut: base + k,
                    ecrit: mot,
                    rvb,
                });
            }
            k += n;
        } else {
            k += 1;
        }
    }
    res
}

/// Position de la parenthèse fermante qui correspond à celle ouverte en `ouvrante`.
fn fermeture(v: &[char], ouvrante: usize) -> Option<usize> {
    let mut profondeur = 0usize;
    for (i, &c) in v.iter().enumerate().skip(ouvrante) {
        match c {
            '(' => profondeur += 1,
            ')' => {
                profondeur -= 1;
                if profondeur == 0 {
                    return Some(i);
                }
            }
            _ => {}
        }
    }
    None
}

fn famille_generique(f: &str) -> bool {
    let f = f.to_lowercase();
    f.starts_with("ui-")
        || matches!(
            f.as_str(),
            "serif"
                | "sans-serif"
                | "monospace"
                | "cursive"
                | "fantasy"
                | "system-ui"
                | "emoji"
                | "math"
                | "fangsong"
                | "inherit"
                | "initial"
                | "unset"
                | "revert"
                | "revert-layer"
                | "-apple-system"
                | "blinkmacsystemfont"
        )
}

fn normaliser_famille(f: &str) -> String {
    let f = f.trim();
    let f = f
        .strip_prefix('"')
        .and_then(|x| x.strip_suffix('"'))
        .or_else(|| f.strip_prefix('\'').and_then(|x| x.strip_suffix('\'')))
        .unwrap_or(f);
    f.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Première famille non générique d'un `font-family` : (position dans la valeur, texte écrit).
fn premiere_famille(v: &[char]) -> Option<(usize, String)> {
    let mut elements: Vec<(usize, String)> = Vec::new();
    let mut debut = 0;
    let mut ouvert: Option<char> = None;
    for (i, &c) in v.iter().enumerate() {
        match ouvert {
            Some(q) if c == q => ouvert = None,
            Some(_) => {}
            None if est_guillemet(c) => ouvert = Some(c),
            None if c == ',' => {
                elements.push((debut, v[debut..i].iter().collect()));
                debut = i + 1;
            }
            None => {}
        }
    }
    elements.push((debut, v[debut..].iter().collect()));
    for (pos, texte) in elements {
        let texte = texte.replace("!important", "");
        let texte = texte.trim();
        if texte.contains("var(") {
            return None;
        }
        let propre = normaliser_famille(texte);
        if propre.is_empty() || famille_generique(&propre) {
            continue;
        }
        let decalage = v[pos..].iter().take_while(|c| c.is_whitespace()).count();
        return Some((pos + decalage, texte.to_string()));
    }
    None
}

struct Contexte<'a> {
    marque: &'a Marque,
    couleurs: Vec<(&'a Couleur, Rvb)>,
    familles: Vec<String>,
    lignes: Vec<usize>,
    fichier: &'a str,
    ecarts: Vec<Ecart>,
}

impl Contexte<'_> {
    fn position(&self, i: usize) -> (u32, u32) {
        let ligne = self.lignes.partition_point(|&s| s <= i).max(1);
        let colonne = i - self.lignes[ligne - 1] + 1;
        (
            u32::try_from(ligne).unwrap_or(u32::MAX),
            u32::try_from(colonne).unwrap_or(u32::MAX),
        )
    }

    fn couleur(&mut self, t: &Trouvee) {
        if self.couleurs.is_empty() || self.couleurs.iter().any(|(_, c)| proche(*c, t.rvb)) {
            return;
        }
        let suggestion = self
            .couleurs
            .iter()
            .min_by_key(|(_, c)| distance2(*c, t.rvb))
            .map(|(c, rvb)| format!("{} {}", c.nom, rvb_en_hex(*rvb)));
        let (ligne, colonne) = self.position(t.debut);
        self.ecarts.push(Ecart {
            genre: GenreEcart::Couleur,
            valeur: t.ecrit.clone(),
            valeur_normalisee: rvb_en_hex(t.rvb),
            fichier: self.fichier.to_string(),
            ligne,
            colonne: Some(colonne),
            suggestion,
        });
    }

    fn police(&mut self, valeur: &[char], base: usize) {
        if self.familles.is_empty() {
            return;
        }
        let Some((pos, ecrit)) = premiere_famille(valeur) else {
            return;
        };
        let propre = normaliser_famille(&ecrit);
        if self.familles.contains(&propre.to_lowercase()) {
            return;
        }
        let polices = &self.marque.polices;
        let suggestion = polices
            .iter()
            .find(|p| p.usage == UsagePolice::Texte)
            .or_else(|| polices.first())
            .map(|p| p.famille.clone());
        let (ligne, colonne) = self.position(base + pos);
        self.ecarts.push(Ecart {
            genre: GenreEcart::Police,
            valeur: ecrit,
            valeur_normalisee: propre,
            fichier: self.fichier.to_string(),
            ligne,
            colonne: Some(colonne),
            suggestion,
        });
    }
}

fn analyser(texte: &str, marque: &Marque, fichier: &str) -> Vec<Ecart> {
    let orig: Vec<char> = texte.chars().collect();
    let (m, styles) = masquer(&orig);
    let n = m.len();

    let mut lignes = vec![0];
    lignes.extend(
        orig.iter()
            .enumerate()
            .filter(|(_, c)| **c == '\n')
            .map(|(i, _)| i + 1),
    );
    let couleurs = marque
        .couleurs
        .iter()
        .filter_map(|c| {
            let chiffres: Vec<char> = c.hex.trim().strip_prefix('#')?.chars().collect();
            hex_vers_rvb(&chiffres).map(|rvb| (c, rvb))
        })
        .collect();
    let familles = marque
        .polices
        .iter()
        .map(|p| normaliser_famille(&p.famille).to_lowercase())
        .collect();
    let mut ctx = Contexte {
        marque,
        couleurs,
        familles,
        lignes,
        fichier,
        ecarts: Vec::new(),
    };

    let mut i = 0;
    while i < n {
        let c = m[i];
        let debut_cle = c.is_ascii_alphabetic() || c == '-' || c == '_';
        let avant_interdit = i > 0
            && (est_ident(m[i - 1]) || matches!(m[i - 1], '.' | '#' | '?' | '&' | '/' | '$' | '@'));
        if !debut_cle || avant_interdit {
            i += 1;
            continue;
        }
        let mut e = i;
        while e < n && est_ident(m[e]) {
            e += 1;
        }
        let brute: String = m[i..e].iter().collect();
        let mut j = e;
        if i > 0 && est_guillemet(m[i - 1]) && m.get(j) == Some(&m[i - 1]) {
            j += 1;
        }
        while j < n && matches!(m[j], ' ' | '\t') {
            j += 1;
        }
        let separateur = match (m.get(j), m.get(j + 1)) {
            (Some(':'), Some(':')) => None,
            (Some(':'), _) => Some(':'),
            (Some('='), Some('=' | '>')) => None,
            (Some('='), _) => Some('='),
            _ => None,
        };
        let cle = en_kebab(&brute);
        let est_couleur = cle_couleur(&cle);
        let est_police = cle == "font-family";
        let Some(sep) = separateur.filter(|_| est_couleur || est_police) else {
            i = e;
            continue;
        };
        if sep == '=' && !cle_attribut(&cle) {
            i = e;
            continue;
        }
        let mut v0 = j + 1;
        if sep == ':' {
            while v0 < n && m[v0].is_whitespace() {
                v0 += 1;
            }
        }
        let (debut, fin, en_chaine) = if v0 < n && est_guillemet(m[v0]) {
            let q = m[v0];
            let fin = (v0 + 1..n)
                .find(|&p| m[p] == q || m[p] == '\n')
                .unwrap_or(n);
            (v0 + 1, fin, true)
        } else if sep == ':' {
            let fin_region = styles
                .iter()
                .find(|(a, b)| *a <= v0 && v0 < *b)
                .map(|(_, b)| *b);
            (v0, fin_valeur_css(&m, v0, fin_region), false)
        } else {
            i = e;
            continue;
        };
        let valeur = &m[debut..fin];
        if est_couleur {
            for t in couleurs_dans(valeur, debut, en_chaine) {
                ctx.couleur(&t);
            }
        } else {
            ctx.police(valeur, debut);
        }
        i = e;
    }
    ctx.ecarts
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn marque(couleurs: &[(&str, &str)], polices: &[&str]) -> Marque {
        serde_json::from_value(json!({
            "nom": "Test",
            "couleurs": couleurs.iter().map(|(n, h)| json!({"nom": n, "hex": h, "role": "autre"})).collect::<Vec<_>>(),
            "polices": polices.iter().map(|f| json!({"famille": f, "usage": "texte"})).collect::<Vec<_>>(),
        }))
        .expect("marque de test")
    }

    fn marque_rouge() -> Marque {
        marque(&[("Brique", "#c0392b")], &[])
    }

    fn valeurs(texte: &str, m: &Marque) -> Vec<String> {
        controler(texte, m)
            .into_iter()
            .map(|e| e.valeur_normalisee)
            .collect()
    }

    #[test]
    fn la_table_des_noms_css_a_148_entrees_sans_doublon() {
        assert_eq!(NOMS_CSS.len(), 148);
        let mut noms: Vec<_> = NOMS_CSS.iter().map(|(n, _)| *n).collect();
        noms.sort_unstable();
        noms.dedup();
        assert_eq!(noms.len(), 148);
    }

    #[test]
    fn formes_hexadecimales() {
        let m = marque_rouge();
        let v = valeurs(
            "a { color: #f00; background: #f00a; border-color: #ff0000; fill: #ff0000aa; }",
            &m,
        );
        assert_eq!(v, ["#ff0000"; 4]);
    }

    #[test]
    fn hex_de_longueur_invalide_ignore() {
        let m = marque_rouge();
        assert!(valeurs("a { color: #ff00; background: #ff000; x: #fffffff }", &m).len() == 1);
        assert!(valeurs("a { color: #ff00f0f; }", &m).is_empty());
    }

    #[test]
    fn rgb_et_rgba_toutes_syntaxes() {
        let m = marque_rouge();
        let t = "a { color: rgb(255, 0, 0); color: rgba(255,0,0,.5); color: rgb(255 0 0 / 50%); color: rgb(100% 0% 0%); }";
        assert_eq!(valeurs(t, &m), ["#ff0000"; 4]);
    }

    #[test]
    fn hsl_converti() {
        let m = marque_rouge();
        let t = "a { color: hsl(0, 100%, 50%); color: hsla(120deg 100% 50% / .3); color: hsl(0.5turn 100% 50%); }";
        assert_eq!(valeurs(t, &m), ["#ff0000", "#00ff00", "#00ffff"]);
    }

    #[test]
    fn noms_css_dans_une_propriete() {
        let m = marque_rouge();
        let v = valeurs("a { color: Red; border: 1px solid tan; background: linear-gradient(to right, navy, white); }", &m);
        assert_eq!(v, ["#ff0000", "#d2b48c", "#000080", "#ffffff"]);
    }

    #[test]
    fn noms_css_dans_du_texte_ou_un_id_ignores() {
        let m = marque_rouge();
        let t = r##"<p id="red" class="tan">Le rouge, red, blue et gold</p>
<style>.red { margin: 0 } #red { width: 10px } a { font-weight: bold; content: "red"; }</style>"##;
        assert!(valeurs(t, &m).is_empty());
    }

    #[test]
    fn mots_cles_ignores() {
        let m = marque_rouge();
        let t = "a { color: currentColor; background: transparent; border: none; fill: inherit; stroke: initial; outline-color: unset; }";
        assert!(valeurs(t, &m).is_empty());
    }

    #[test]
    fn selecteurs_id_jamais_signales() {
        let m = marque_rouge();
        let t = "#add { margin: 0 }\n#moment-1, #fff { top: 1px }\na:hover #bad { left: 0 }\n.titre #abc:hover { x: 1 }";
        assert!(valeurs(t, &m).is_empty());
        // Mais `#add` dans une valeur est bien une couleur.
        assert_eq!(valeurs("a { color: #add }", &m), ["#aadddd"]);
    }

    #[test]
    fn url_et_ancres_ignorees() {
        let m = marque_rouge();
        let t = r##"<a href="#fff">x</a><video src="v.mp4#t=3"></video>
<div style="background: url(#abc); fill: url(#grad) none; background-image: url('a.png#fff')"></div>
<svg><rect fill="url(#ddd)"/></svg>"##;
        assert!(valeurs(t, &m).is_empty());
    }

    #[test]
    fn commentaires_ignores() {
        let m = marque_rouge();
        let t = "/* color: #fff */ a { color: #c0392b; /* background: red */ }\n<!-- <i style=\"color: blue\"> -->\n// color: \"#00f\"\nb { x: 1 }";
        assert!(valeurs(t, &m).is_empty());
    }

    #[test]
    fn tolerance_et_alpha() {
        let m = marque_rouge();
        // Charte : #c0392b. ±2 par canal accepté, ±3 refusé.
        assert!(valeurs(
            "a { color: #c23a2d; background: rgba(192, 57, 43, 0.2); }",
            &m
        )
        .is_empty());
        assert_eq!(valeurs("a { color: #c33b2b }", &m), ["#c33b2b"]);
    }

    #[test]
    fn noir_et_blanc_signales_sauf_dans_la_charte() {
        let m = marque_rouge();
        assert_eq!(
            valeurs("a { color: #000; background: white }", &m),
            ["#000000", "#ffffff"]
        );
        let m2 = marque(&[("Noir", "#000000"), ("Blanc", "#ffffff")], &[]);
        assert!(valeurs("a { color: #000; background: white }", &m2).is_empty());
    }

    #[test]
    fn marque_vide_aucun_ecart() {
        let m = marque(&[], &[]);
        assert!(controler("a { color: red; font-family: Arial }", &m).is_empty());
    }

    #[test]
    fn js_gsap_et_attributs_style() {
        let m = marque_rouge();
        let t = r##"<div style="color: #111111; font-size: 12px"></div>
<script>
tl.to("#x", { color: "#222222", backgroundColor: 'rgb(51, 51, 51)', "border-color": "red" }, 0);
gsap.set(".y", { boxShadow: "0 0 4px #444444", x: 10, duration: 1 });
</script>"##;
        let e = controler(t, &m);
        let v: Vec<_> = e
            .iter()
            .map(|e| (e.valeur_normalisee.as_str(), e.ligne))
            .collect();
        assert_eq!(
            v,
            [
                ("#111111", 1),
                ("#222222", 3),
                ("#333333", 3),
                ("#ff0000", 3),
                ("#444444", 4)
            ]
        );
    }

    #[test]
    fn variables_css_et_attributs_svg() {
        let m = marque_rouge();
        let t = "<svg><rect fill=\"#abcdef\" stroke='blue' width=\"3\"/></svg>\n:root { --accent: #123456; --duree: 4s; --x: 1px solid; }";
        assert_eq!(valeurs(t, &m), ["#abcdef", "#0000ff", "#123456"]);
    }

    #[test]
    fn numeros_de_ligne_et_colonne_exacts() {
        let m = marque_rouge();
        let t = "a {\n  margin: 0;\n\n  color: #123456;\n}\r\nb { background: #654321 }";
        let e = controler(t, &m);
        assert_eq!((e[0].ligne, e[0].colonne), (4, Some(10)));
        assert_eq!((e[1].ligne, e[1].colonne), (6, Some(17)));
        assert_eq!(e[0].valeur, "#123456");
        assert_eq!(e[0].fichier, "");
    }

    #[test]
    fn valeur_sur_plusieurs_lignes() {
        let m = marque_rouge();
        let t = "a {\n  box-shadow: 0 0 1px #111111,\n    0 0 2px #222222;\n  color: #333333\n}";
        let l: Vec<_> = controler(t, &m).iter().map(|e| e.ligne).collect();
        assert_eq!(l, [2, 3, 4]);
    }

    #[test]
    fn suggestion_couleur_la_plus_proche() {
        let m = marque(&[("Brique", "#c0392b"), ("Nuit", "#101010")], &[]);
        let e = controler("a { color: #ff0000 }", &m);
        assert_eq!(e[0].suggestion.as_deref(), Some("Brique #c0392b"));
        let e = controler("a { color: #222 }", &m);
        assert_eq!(e[0].suggestion.as_deref(), Some("Nuit #101010"));
    }

    #[test]
    fn polices_avec_repli_generique() {
        let m = marque(&[], &["IBM Plex Sans"]);
        let t = "a { font-family: \"IBM Plex Sans\", Arial, sans-serif }\n\
                 b { font-family: 'ibm  plex sans' }\n\
                 c { font-family: sans-serif, 'IBM Plex Sans' }\n\
                 d { font-family: system-ui, -apple-system, serif }\n\
                 e { font-family: var(--police), Arial }\n\
                 f { font-family: inherit }\n\
                 g { font-family: Arial, 'IBM Plex Sans', sans-serif }\n\
                 h { font-family: Helvetica Neue, sans-serif !important }";
        let e = controler(t, &m);
        let v: Vec<_> = e
            .iter()
            .map(|e| (e.valeur_normalisee.as_str(), e.ligne))
            .collect();
        assert_eq!(v, [("Arial", 7), ("Helvetica Neue", 8)]);
        assert_eq!(e[0].suggestion.as_deref(), Some("IBM Plex Sans"));
        assert_eq!(e[0].genre, GenreEcart::Police);
    }

    #[test]
    fn font_family_js_et_style_inline() {
        let m = marque(&[], &["Syne"]);
        let t = "<p style=\"font-family: 'Syne', serif\">a</p>\n<p style='font-family: \"Comic Sans MS\"'>b</p>\n<script>gsap.set(\"p\", { fontFamily: \"'Courier New', monospace\" }); gsap.set(\"q\", { fontFamily: \"Syne\" });</script>";
        let v: Vec<_> = controler(t, &m)
            .iter()
            .map(|e| (e.valeur_normalisee.clone(), e.ligne))
            .collect();
        assert_eq!(
            v,
            [
                ("Comic Sans MS".to_string(), 2),
                ("Courier New".to_string(), 3)
            ]
        );
    }

    #[test]
    fn resume_conforme() {
        assert_eq!(RapportControle::default().resume(), "Conforme à la charte.");
    }

    #[test]
    fn resume_regroupe_les_doublons() {
        let m = marque(&[("Rouge brique", "#c0392b")], &["IBM Plex Sans"]);
        let t = "a { color: #ff0000 }\nb { font-family: Arial }\nc { color: red; background: #abcdef }\nd { font-family: Arial }";
        let rapport = RapportControle {
            ecarts: analyser(t, &m, "scenes/16x9/index.html"),
            fichiers_controles: vec!["scenes/16x9/index.html".into()],
        };
        let r = rapport.resume();
        assert_eq!(
            r,
            "2 couleurs hors charte : #ff0000 (scenes/16x9/index.html, lignes 1 et 3 ; la plus proche : Rouge brique #c0392b), \
             #abcdef (scenes/16x9/index.html, ligne 3 ; la plus proche : Rouge brique #c0392b). \
             1 police hors charte : Arial (scenes/16x9/index.html, lignes 2 et 4 ; charte : IBM Plex Sans)."
        );
    }

    #[test]
    fn exemple_reel_conforme() {
        let m = marque(
            &[
                ("Graphite", "#141110"),
                ("Papier", "#efe7dd"),
                ("Tungstène", "#e9a23b"),
            ],
            &["IBM Plex Sans"],
        );
        let t = "<style>\n  html, body { margin: 0; width: 100%; height: 100%; background: #141110; }\n  .titre { font-family: \"IBM Plex Sans\", sans-serif; color: #EFE7DD; }\n</style>\n<script>tl.to(\".titre\", { color: \"rgba(233, 162, 59, 0.8)\" }, 0);</script>";
        assert!(controler(t, &m).is_empty());
    }

    #[test]
    fn fichiers_et_composition() {
        let racine = tempfile::tempdir().unwrap();
        let scene = racine.path().join("scenes/16x9");
        fs::create_dir_all(scene.join("node_modules/x")).unwrap();
        fs::create_dir_all(scene.join(".cache")).unwrap();
        fs::create_dir_all(scene.join("compositions")).unwrap();
        fs::write(
            scene.join("index.html"),
            "<style>a { color: #123456 }</style>",
        )
        .unwrap();
        fs::write(
            scene.join("style.css"),
            "a { color: #c0392b }\nb { fill: red }",
        )
        .unwrap();
        fs::write(scene.join("compositions/titre.html"), "<p>ok</p>").unwrap();
        fs::write(scene.join("node_modules/x/a.css"), "a { color: red }").unwrap();
        fs::write(scene.join(".cache/b.html"), "<i style=\"color: red\"></i>").unwrap();
        fs::write(scene.join(".cache.css"), "a { color: red }").unwrap();
        fs::write(scene.join("note.txt"), "color: red").unwrap();

        let trouves = fichiers_a_controler(&scene).unwrap();
        assert_eq!(trouves.len(), 3);
        assert!(fichiers_a_controler(&racine.path().join("absent"))
            .unwrap()
            .is_empty());

        let rapport =
            controler_composition(racine.path(), Path::new("scenes/16x9"), &marque_rouge())
                .unwrap();
        assert_eq!(
            rapport.fichiers_controles,
            [
                "scenes/16x9/compositions/titre.html",
                "scenes/16x9/index.html",
                "scenes/16x9/style.css"
            ]
        );
        let v: Vec<_> = rapport
            .ecarts
            .iter()
            .map(|e| (e.fichier.as_str(), e.ligne, e.valeur_normalisee.as_str()))
            .collect();
        assert_eq!(
            v,
            [
                ("scenes/16x9/index.html", 1, "#123456"),
                ("scenes/16x9/style.css", 2, "#ff0000")
            ]
        );

        let err = controler_fichiers(
            racine.path(),
            &[PathBuf::from("nexiste.html")],
            &marque_rouge(),
        );
        assert!(matches!(err, Err(ErreurControle::Lecture { .. })));
    }
}
