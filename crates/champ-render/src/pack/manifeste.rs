//! Manifeste du pack d'exécution : ce qu'on télécharge, d'où, et avec quelle empreinte.
//!
//! Le manifeste est le fichier `manifeste.toml`, inclus dans le binaire. Il fige, par composant et par
//! plateforme, la version, l'URL, le SHA-256, le format d'archive, la taille et le chemin des
//! exécutables dans l'archive.
//!
//! Sources et licences (détail dans le fichier) :
//! - Node : nodejs.org, MIT, SHA-256 du `SHASUMS256.txt` officiel.
//! - FFmpeg et ffprobe : builds statiques **GPL v3** (libx264, libx265), lancés comme un programme
//!   séparé. Linux et Windows : BtbN/FFmpeg-Builds (lié depuis ffmpeg.org), tag mensuel figé.
//!   macOS : ffmpeg.martin-riedl.de, releases datées. Ces archives sont aussi republiées à
//!   l'identique sur notre release `pack-ffmpeg-9.0.2` (champ `miroirs`, essayé avant l'adresse
//!   d'origine), avec la licence et la source correspondante.
//! - Chrome : `chrome-headless-shell` de Chrome for Testing, chez Google, jamais redistribué par nous.
//!   La version est celle que fige `hyperframes` 0.9.104.

use std::collections::BTreeMap;
use std::sync::OnceLock;

use serde::Deserialize;

use super::Composant;

const TEXTE: &str = include_str!("manifeste.toml");

/// Format d'une archive téléchargée.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
pub enum FormatArchive {
    #[serde(rename = "tar.xz")]
    TarXz,
    #[serde(rename = "tar.gz")]
    TarGz,
    #[serde(rename = "zip")]
    Zip,
}

impl FormatArchive {
    /// Extension du fichier téléchargé.
    pub fn extension(self) -> &'static str {
        match self {
            Self::TarXz => "tar.xz",
            Self::TarGz => "tar.gz",
            Self::Zip => "zip",
        }
    }
}

/// Une archive à télécharger et à extraire.
#[derive(Debug, Clone, Deserialize)]
pub struct ArchiveManifeste {
    /// Adresse d'origine (hébergeur officiel ou tiers). Toujours essayée en dernier.
    pub url: String,
    /// Miroirs à nous, essayés avant `url`, dans l'ordre. Mêmes octets, donc même `sha256`.
    #[serde(default)]
    pub miroirs: Vec<String>,
    /// Empreinte SHA-256, en hexadécimal minuscule.
    pub sha256: String,
    pub format: FormatArchive,
    /// Taille en octets (0 si inconnue).
    pub taille: u64,
    /// Dossier de tête de l'archive, retiré à l'extraction.
    #[serde(default)]
    pub racine: Option<String>,
    /// Nom logique de l'exécutable (`node`, `npm`, `ffmpeg`, `ffprobe`, `chrome`) vers son chemin
    /// dans l'archive, une fois la racine retirée.
    #[serde(default)]
    pub executables: BTreeMap<String, String>,
}

impl ArchiveManifeste {
    /// Adresses à essayer dans l'ordre : les miroirs, puis l'adresse d'origine.
    pub fn adresses(&self) -> Vec<&str> {
        self.miroirs
            .iter()
            .map(String::as_str)
            .chain(std::iter::once(self.url.as_str()))
            .collect()
    }
}

/// Ce qu'il faut pour une plateforme : une ou plusieurs archives, ou une raison d'indisponibilité.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct PlateformeManifeste {
    /// Si présent, le composant n'existe pas sur cette plateforme (raison en français).
    #[serde(default)]
    pub indisponible: Option<String>,
    #[serde(default)]
    pub archives: Vec<ArchiveManifeste>,
}

impl PlateformeManifeste {
    /// Vrai si on peut installer le composant sur cette plateforme.
    pub fn disponible(&self) -> bool {
        self.indisponible.is_none() && !self.archives.is_empty()
    }

    /// Taille totale à télécharger (0 si une taille est inconnue).
    pub fn taille_totale(&self) -> u64 {
        self.archives.iter().map(|a| a.taille).sum()
    }
}

/// Un composant : version unique, une entrée par plateforme.
#[derive(Debug, Clone, Deserialize)]
pub struct ComposantManifeste {
    pub version: String,
    pub licence: String,
    pub source: String,
    #[serde(default)]
    pub plateformes: BTreeMap<String, PlateformeManifeste>,
}

/// Le manifeste complet.
#[derive(Debug, Clone, Deserialize)]
pub struct Manifeste {
    pub node: ComposantManifeste,
    pub ffmpeg: ComposantManifeste,
    pub chrome: ComposantManifeste,
}

impl Manifeste {
    pub fn composant(&self, c: Composant) -> &ComposantManifeste {
        match c {
            Composant::Node => &self.node,
            Composant::Ffmpeg => &self.ffmpeg,
            Composant::Chrome => &self.chrome,
        }
    }

    /// Lit un manifeste TOML.
    pub fn depuis_toml(texte: &str) -> Result<Self, toml::de::Error> {
        toml::from_str(texte)
    }
}

/// Le manifeste embarqué dans l'application.
pub fn manifeste() -> &'static Manifeste {
    static M: OnceLock<Manifeste> = OnceLock::new();
    M.get_or_init(|| Manifeste::depuis_toml(TEXTE).expect("manifeste.toml invalide"))
}

/// Nom de la plateforme courante dans le manifeste, `None` si elle n'est pas gérée.
pub fn plateforme_courante() -> Option<&'static str> {
    match (std::env::consts::OS, std::env::consts::ARCH) {
        ("linux", "x86_64") => Some("linux-x64"),
        ("macos", "aarch64") => Some("macos-arm64"),
        ("macos", "x86_64") => Some("macos-x64"),
        ("windows", "x86_64") => Some("windows-x64"),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn le_manifeste_est_complet() {
        let m = manifeste();
        for c in Composant::TOUS {
            let cm = m.composant(c);
            assert!(!cm.version.is_empty());
            for p in ["linux-x64", "macos-arm64", "macos-x64", "windows-x64"] {
                let plat = cm.plateformes.get(p).unwrap_or_else(|| panic!("{c:?} {p}"));
                assert!(plat.disponible(), "{c:?} {p}");
                for a in &plat.archives {
                    assert_eq!(a.sha256.len(), 64, "{}", a.url);
                    assert!(a
                        .sha256
                        .bytes()
                        .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')));
                    assert!(a.url.starts_with("https://"));
                    assert!(a.miroirs.iter().all(|m| m.starts_with("https://")));
                    assert!(a.taille > 0, "{}", a.url);
                    assert!(!a.executables.is_empty());
                }
            }
        }
    }

    #[test]
    fn chaque_plateforme_expose_les_bons_executables() {
        let m = manifeste();
        let noms = |c: Composant, p: &str| -> Vec<String> {
            let mut v: Vec<String> = m.composant(c).plateformes[p]
                .archives
                .iter()
                .flat_map(|a| a.executables.keys().cloned())
                .collect();
            v.sort();
            v
        };
        for p in ["linux-x64", "macos-arm64", "macos-x64", "windows-x64"] {
            assert_eq!(noms(Composant::Node, p), ["node", "npm"]);
            assert_eq!(noms(Composant::Ffmpeg, p), ["ffmpeg", "ffprobe"]);
            assert_eq!(noms(Composant::Chrome, p), ["chrome"]);
        }
    }

    #[test]
    fn ffmpeg_a_un_miroir_avant_l_origine_et_chrome_n_en_a_pas() {
        const BASE: &str =
            "https://github.com/josias-koffi/champ-libre/releases/download/pack-ffmpeg-9.0.2/";
        let m = manifeste();
        let mut noms = std::collections::BTreeSet::new();
        for plat in m.ffmpeg.plateformes.values() {
            for a in &plat.archives {
                assert_eq!(a.miroirs.len(), 1, "{}", a.url);
                assert!(a.miroirs[0].starts_with(BASE), "{}", a.miroirs[0]);
                assert!(noms.insert(a.miroirs[0].clone()), "nom de miroir en double");
                let adresses = a.adresses();
                assert_eq!(adresses, [a.miroirs[0].as_str(), a.url.as_str()]);
            }
        }
        for c in [Composant::Node, Composant::Chrome] {
            for plat in m.composant(c).plateformes.values() {
                for a in &plat.archives {
                    assert!(a.miroirs.is_empty(), "{c:?} ne doit pas être republié");
                    assert_eq!(a.adresses(), [a.url.as_str()]);
                }
            }
        }
    }
}
