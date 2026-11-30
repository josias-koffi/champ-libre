//! Description d'un fournisseur : types et lecture d'un fichier `fournisseurs/<nom>.toml`.
//!
//! Exemple (le nom du fichier, sans `.toml`, devient l'identifiant du fournisseur) :
//!
//! ```toml
//! nom = "Exemple Vidéo"
//! description = "Fournisseur d'essai."
//! site = "https://exemple.test"
//! protocole = "ai-sdk"                       # les appels passent par le Vercel AI SDK
//! paquet = "fal"                             # fal, google ou openrouter
//! adresse_base = "https://api.exemple.test"  # https, ou http://127.0.0.1 / localhost pour les tests
//! prix_verifies_le = "2026-11-30"            # AAAA-MM-JJ
//!
//! [cle]
//! libelle = "Clé API Exemple"
//! lien = "https://exemple.test/cles"         # « Où trouver ma clé ? »
//! aide = "Copiez la clé qui commence par ex_."   # facultatif
//!
//! [[modeles]]
//! id = "ex/video-1"                          # identifiant que le SDK attend chez le fournisseur
//! nom = "Vidéo 1"
//! usage = "video"                            # video, image, voix ou transcription
//! prix = { regle = "par_seconde", dollars = 0.08 }
//! prix_avec_son = { regle = "par_seconde", dollars = 0.12 }   # facultatif, vidéo seulement
//! gratuit_jusqu_a = "offre gratuite, limitée par jour"   # facultatif
//! parametres = { duree_min_s = 2.0, duree_max_s = 10.0, durees = [4, 6, 8], formats = ["16:9", "9:16"] }
//! [modeles.options_fournisseur]              # passé tel quel en `providerOptions.<paquet>`
//! resolution = "720p"
//! duration = "{duree}"                       # remplacé par la durée de la demande
//! ```
//!
//! # `options_fournisseur`
//!
//! Table libre, passée au SDK sous `providerOptions.<paquet>` (voir la page du paquet pour les clés connues ;
//! les autres clés sont transmises telles quelles dans le corps de la requête). Une valeur qui est **exactement**
//! l'un de ces mots est remplacée par la valeur de la demande, et la clé est omise si la demande ne la donne pas :
//!
//! | mot | remplacé par |
//! |---|---|
//! | `"{duree}"` | la durée, en texte (`"5"`) |
//! | `"{duree_nombre}"` | la durée, en nombre (`5`) |
//! | `"{format}"` | le format d'image (`"16:9"`) |
//! | `"{texte}"` | le prompt ou le texte à dire |
//! | `"{voix}"` | la voix |
//! | `"{nb_images}"` | le nombre d'images (nombre) |
//! | `"{son}"` | le son demandé, en booléen (`false` si la demande n'en parle pas) |
//!
//! # Vidéo avec ou sans son
//!
//! Un modèle vidéo qui sait aussi faire le son déclare son prix avec son : `prix_avec_son = { regle =
//! "par_seconde", dollars = 0.15 }` (même règle que `prix`). Il écrit alors `generate_audio = "{son}"` dans
//! `options_fournisseur`. Un modèle sans `prix_avec_son` ne fait pas de son : la demande « avec son » est refusée.
//!
//! `parametres.durees` : liste fermée des durées permises (Veo : `[4, 6, 8]`) ; le devis refuse les autres.
//!
//! Les anciens fichiers (`protocole = "fal"`, `"gemini"` ou `"openrouter"`, avec `entrees` et `sortie`) se lisent
//! toujours, mais `entrees` et `sortie` ne servent plus : le SDK connaît les adresses et les formats.
//!
//! Règles de prix : `par_seconde`, `par_image`, `par_millier_caracteres`, `fixe` (par appel), toutes avec
//! `dollars`, et `gratuit`. Combinaisons admises : vidéo et transcription en `par_seconde`, image en
//! `par_image`, voix en `par_millier_caracteres` ou `par_seconde` ; `fixe` et `gratuit` partout. Les autres
//! sont refusées.
//!
//! **Pas de prix connu, pas d'appel** : un modèle sans `prix` rend tout le fichier invalide (il est listé
//! dans les avertissements du catalogue et le fournisseur n'est pas utilisable).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub enum Usage {
    Video,
    Image,
    Voix,
    Transcription,
}

impl Usage {
    pub const TOUS: [Usage; 4] = [
        Usage::Video,
        Usage::Image,
        Usage::Voix,
        Usage::Transcription,
    ];

    pub fn nom(self) -> &'static str {
        match self {
            Usage::Video => "video",
            Usage::Image => "image",
            Usage::Voix => "voix",
            Usage::Transcription => "transcription",
        }
    }

    fn depuis_nom(nom: &str) -> Option<Usage> {
        Usage::TOUS.into_iter().find(|u| u.nom() == nom)
    }
}

/// Le protocole que parle le fournisseur : tous passent par le Vercel AI SDK (script Node lancé par le cœur,
/// voir `crate::sdk`). Les anciens noms `fal`, `gemini` et `openrouter` sont encore lus : ils valent
/// `ai-sdk` avec le paquet du même nom (`gemini` donne `google`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub enum Protocole {
    AiSdk,
}

impl Protocole {
    pub const TOUS: [Protocole; 1] = [Protocole::AiSdk];

    pub fn nom(self) -> &'static str {
        match self {
            Protocole::AiSdk => "ai-sdk",
        }
    }
}

/// Le paquet du SDK qui parle au fournisseur.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub enum Paquet {
    /// `@ai-sdk/fal`.
    Fal,
    /// `@ai-sdk/google`.
    Google,
    /// `@openrouter/ai-sdk-provider`.
    Openrouter,
}

impl Paquet {
    pub const TOUS: [Paquet; 3] = [Paquet::Fal, Paquet::Google, Paquet::Openrouter];

    /// Nom dans les fichiers TOML, dans la requête du script et dans `providerOptions`.
    pub fn nom(self) -> &'static str {
        match self {
            Paquet::Fal => "fal",
            Paquet::Google => "google",
            Paquet::Openrouter => "openrouter",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "regle", rename_all = "snake_case")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub enum RegleDePrix {
    ParSeconde {
        dollars: f64,
    },
    ParImage {
        dollars: f64,
    },
    ParMillierCaracteres {
        dollars: f64,
    },
    /// Un prix par appel.
    Fixe {
        dollars: f64,
    },
    Gratuit,
}

impl RegleDePrix {
    fn dollars(&self) -> Option<f64> {
        match self {
            RegleDePrix::ParSeconde { dollars }
            | RegleDePrix::ParImage { dollars }
            | RegleDePrix::ParMillierCaracteres { dollars }
            | RegleDePrix::Fixe { dollars } => Some(*dollars),
            RegleDePrix::Gratuit => None,
        }
    }

    fn convient_a(&self, usage: Usage) -> bool {
        match self {
            RegleDePrix::Fixe { .. } | RegleDePrix::Gratuit => true,
            RegleDePrix::ParSeconde { .. } => {
                matches!(usage, Usage::Video | Usage::Voix | Usage::Transcription)
            }
            RegleDePrix::ParImage { .. } => usage == Usage::Image,
            RegleDePrix::ParMillierCaracteres { .. } => usage == Usage::Voix,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct Parametres {
    #[serde(default)]
    pub duree_min_s: Option<f64>,
    #[serde(default)]
    pub duree_max_s: Option<f64>,
    /// Formats d'image acceptés (`16:9`, `9:16`…).
    #[serde(default)]
    pub formats: Option<Vec<String>>,
    #[serde(default)]
    pub voix: Option<Vec<String>>,
    /// Liste **fermée** de durées permises, en secondes (ex. Veo : `[4, 6, 8]`). Le devis refuse les autres.
    #[serde(default)]
    pub durees: Option<Vec<f64>>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct Modele {
    /// Identifiant chez le fournisseur (ex. `fal-ai/veo3`).
    pub id: String,
    pub nom: String,
    pub usage: Usage,
    pub description: Option<String>,
    pub prix: RegleDePrix,
    /// Prix de la vidéo avec son, pour les modèles qui savent le faire (`None` : le modèle ne fait pas de son).
    /// Même règle que `prix` ; vidéo seulement.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub prix_avec_son: Option<RegleDePrix>,
    /// Texte libre, ex. « offre gratuite, limitée par jour ».
    pub gratuit_jusqu_a: Option<String>,
    pub parametres: Parametres,
    /// Comment remplir la requête (fal). Défauts par usage : voir `Entrees::pour`.
    #[serde(skip)]
    #[cfg_attr(feature = "ts", ts(skip))]
    pub entrees: Entrees,
    /// Où trouver le fichier dans la réponse (fal), ex. `video.url`. `None` : défaut de l'usage.
    #[serde(skip)]
    #[cfg_attr(feature = "ts", ts(skip))]
    pub sortie: Option<String>,
    /// Table libre passée telle quelle au SDK (`providerOptions.<paquet>`). Les valeurs `"{duree}"`,
    /// `"{duree_nombre}"`, `"{format}"`, `"{texte}"`, `"{voix}"`, `"{nb_images}"` et `"{son}"` sont remplacées par celles de
    /// la demande (la clé est omise si la demande ne les renseigne pas).
    #[serde(skip)]
    #[cfg_attr(feature = "ts", ts(skip))]
    pub options_fournisseur: serde_json::Map<String, serde_json::Value>,
}

/// Forme de la durée dans la requête.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FormeDuree {
    /// `5` (nombre JSON).
    Nombre,
    /// `"5"`.
    #[default]
    TexteSecondes,
    /// `"5s"`.
    TexteAvecS,
}

impl FormeDuree {
    pub fn valeur(self, secondes: f64) -> serde_json::Value {
        let nombre = if secondes.fract() == 0.0 && secondes.abs() < 1e9 {
            serde_json::Value::from(secondes as i64)
        } else {
            serde_json::Value::from(secondes)
        };
        match self {
            FormeDuree::Nombre => nombre,
            FormeDuree::TexteSecondes => serde_json::Value::String(nombre.to_string()),
            FormeDuree::TexteAvecS => serde_json::Value::String(format!("{nombre}s")),
        }
    }
}

#[derive(Deserialize)]
#[serde(untagged)]
enum DureeBrute {
    Nom(String),
    Complet {
        nom: String,
        #[serde(default)]
        forme: FormeDuree,
    },
}

/// Champ de la durée et sa forme.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(from = "DureeBrute")]
pub struct EntreeDuree {
    pub nom: String,
    pub forme: FormeDuree,
}

impl From<DureeBrute> for EntreeDuree {
    fn from(b: DureeBrute) -> Self {
        match b {
            DureeBrute::Nom(nom) => EntreeDuree {
                nom,
                forme: FormeDuree::default(),
            },
            DureeBrute::Complet { nom, forme } => EntreeDuree { nom, forme },
        }
    }
}

/// Table `[modeles.entrees]` : noms des champs de la requête (voir la doc du module).
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Entrees {
    #[serde(default)]
    pub prompt: Option<String>,
    #[serde(default)]
    pub duree: Option<EntreeDuree>,
    #[serde(default)]
    pub format: Option<String>,
    /// Champ d'**une** image de référence.
    #[serde(default)]
    pub image: Option<String>,
    /// Champ liste qui reçoit toutes les images de référence.
    #[serde(default)]
    pub images: Option<String>,
    #[serde(default)]
    pub voix: Option<String>,
    #[serde(default)]
    pub nb_images: Option<String>,
    /// Valeurs toujours envoyées.
    #[serde(default)]
    pub fixes: BTreeMap<String, serde_json::Value>,
}

impl Entrees {
    /// Les entrées complétées par les défauts de l'usage.
    pub fn pour(&self, usage: Usage) -> Entrees {
        let mut e = self.clone();
        let texte = |s: &str| Some(s.to_string());
        let pas_d_image = e.image.is_none() && e.images.is_none();
        match usage {
            Usage::Video => {
                e.prompt = e.prompt.or_else(|| texte("prompt"));
                e.duree = e.duree.or_else(|| {
                    Some(EntreeDuree {
                        nom: "duration".into(),
                        forme: FormeDuree::TexteSecondes,
                    })
                });
                e.format = e.format.or_else(|| texte("aspect_ratio"));
                if pas_d_image {
                    e.image = texte("image_url");
                }
            }
            Usage::Image => {
                e.prompt = e.prompt.or_else(|| texte("prompt"));
                e.format = e.format.or_else(|| texte("aspect_ratio"));
                e.nb_images = e.nb_images.or_else(|| texte("num_images"));
                if pas_d_image {
                    e.images = texte("image_urls");
                }
            }
            Usage::Voix => {
                e.prompt = e.prompt.or_else(|| texte("text"));
                e.voix = e.voix.or_else(|| texte("voice"));
            }
            Usage::Transcription => {}
        }
        e
    }
}

/// Chemin de sortie par défaut d'un usage.
pub fn sortie_par_defaut(usage: Usage) -> &'static str {
    match usage {
        Usage::Video => "video.url",
        Usage::Image => "images.0.url",
        Usage::Voix | Usage::Transcription => "audio.url",
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct Cle {
    pub libelle: String,
    /// « Où trouver ma clé ? »
    pub lien: String,
    pub aide: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct Fournisseur {
    /// Nom du fichier, sans `.toml`.
    pub id: String,
    pub nom: String,
    pub description: String,
    pub site: String,
    pub protocole: Protocole,
    /// Le paquet du SDK qui parle à ce fournisseur.
    pub paquet: Paquet,
    pub adresse_base: String,
    pub cle: Cle,
    /// Date (AAAA-MM-JJ) à laquelle les prix ont été relevés.
    pub prix_verifies_le: String,
    pub modeles: Vec<Modele>,
}

impl Fournisseur {
    pub fn modele(&self, id: &str) -> Option<&Modele> {
        self.modeles.iter().find(|m| m.id == id)
    }
}

#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum ErreurDescription {
    #[error("{fichier} : fichier illisible ({message})")]
    Lecture { fichier: String, message: String },
    #[error("{fichier} : {message}")]
    Toml { fichier: String, message: String },
    #[error("{fichier}, champ « {champ} » : {message}")]
    Champ {
        fichier: String,
        champ: String,
        message: String,
    },
}

// ---- Lecture : structures brutes (tout est facultatif pour dire précisément ce qui manque) ----

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CleBrute {
    libelle: Option<String>,
    lien: Option<String>,
    aide: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ModeleBrut {
    id: Option<String>,
    nom: Option<String>,
    usage: Option<String>,
    description: Option<String>,
    prix: Option<RegleDePrix>,
    #[serde(default)]
    prix_avec_son: Option<RegleDePrix>,
    gratuit_jusqu_a: Option<String>,
    #[serde(default)]
    parametres: Parametres,
    #[serde(default)]
    entrees: Entrees,
    #[serde(default)]
    sortie: Option<String>,
    #[serde(default)]
    options_fournisseur: serde_json::Map<String, serde_json::Value>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FournisseurBrut {
    nom: Option<String>,
    description: Option<String>,
    site: Option<String>,
    protocole: Option<String>,
    paquet: Option<String>,
    adresse_base: Option<String>,
    cle: Option<CleBrute>,
    prix_verifies_le: Option<String>,
    #[serde(default)]
    modeles: Vec<ModeleBrut>,
}

/// Lit et valide un fichier de description. `id` est le nom du fichier sans extension ; `fichier` sert aux
/// messages d'erreur.
pub fn lire_fournisseur(
    id: &str,
    fichier: &str,
    texte: &str,
) -> Result<Fournisseur, ErreurDescription> {
    let brut: FournisseurBrut = toml::from_str(texte).map_err(|e| ErreurDescription::Toml {
        fichier: fichier.to_string(),
        message: e.message().to_string(),
    })?;
    let err = |champ: &str, message: String| ErreurDescription::Champ {
        fichier: fichier.to_string(),
        champ: champ.to_string(),
        message,
    };
    let requis = |v: Option<String>, champ: &str| -> Result<String, ErreurDescription> {
        match v {
            Some(s) if !s.trim().is_empty() => Ok(s),
            _ => Err(err(champ, "obligatoire, à renseigner".to_string())),
        }
    };

    if id.is_empty() || id.chars().any(char::is_whitespace) {
        return Err(err(
            "id",
            "le nom du fichier doit être non vide et sans espace".to_string(),
        ));
    }
    let nom = requis(brut.nom, "nom")?;
    let description = brut.description.unwrap_or_default();
    let site = requis(brut.site, "site")?;
    verifier_url(&site).map_err(|m| err("site", m))?;
    let protocole_texte = requis(brut.protocole, "protocole")?;
    let (protocole, paquet) = lire_protocole(&protocole_texte, brut.paquet.as_deref(), &err)?;
    let adresse_base = requis(brut.adresse_base, "adresse_base")?;
    verifier_url(&adresse_base).map_err(|m| err("adresse_base", m))?;
    let cle_brute = brut
        .cle
        .ok_or_else(|| err("cle", "table [cle] obligatoire".to_string()))?;
    let cle = Cle {
        libelle: requis(cle_brute.libelle, "cle.libelle")?,
        lien: requis(cle_brute.lien, "cle.lien")?,
        aide: cle_brute.aide,
    };
    verifier_url(&cle.lien).map_err(|m| err("cle.lien", m))?;
    let prix_verifies_le = requis(brut.prix_verifies_le, "prix_verifies_le")?;
    verifier_date(&prix_verifies_le).map_err(|m| err("prix_verifies_le", m))?;

    if brut.modeles.is_empty() {
        return Err(err(
            "modeles",
            "au moins un modèle est obligatoire".to_string(),
        ));
    }
    let mut modeles: Vec<Modele> = Vec::new();
    for (i, m) in brut.modeles.into_iter().enumerate() {
        let id_modele = requis(m.id, &format!("modeles[{i}].id"))?;
        let champ = |c: &str| format!("modeles[{id_modele}].{c}");
        if id_modele.chars().any(char::is_whitespace) {
            return Err(err(&format!("modeles[{i}].id"), "sans espace".to_string()));
        }
        if modeles.iter().any(|x| x.id == id_modele) {
            return Err(err(
                &format!("modeles[{i}].id"),
                format!("identifiant « {id_modele} » en double"),
            ));
        }
        let nom_modele = requis(m.nom, &champ("nom"))?;
        let usage_texte = requis(m.usage, &champ("usage"))?;
        let usage = Usage::depuis_nom(&usage_texte).ok_or_else(|| {
            err(
                &champ("usage"),
                format!(
                    "usage « {usage_texte} » inconnu ; usages : video, image, voix, transcription"
                ),
            )
        })?;
        let prix = m.prix.ok_or_else(|| {
            err(
                &champ("prix"),
                "pas de prix connu, pas d'appel : le modèle doit avoir un prix (ou `regle = \"gratuit\"`)"
                    .to_string(),
            )
        })?;
        if let Some(d) = prix.dollars() {
            if !d.is_finite() || d < 0.0 {
                return Err(err(
                    &champ("prix.dollars"),
                    format!("doit être un nombre fini, supérieur ou égal à 0 (reçu {d})"),
                ));
            }
        }
        if !prix.convient_a(usage) {
            return Err(err(
                &champ("prix.regle"),
                format!(
                    "cette règle de prix ne convient pas à l'usage « {} »",
                    usage.nom()
                ),
            ));
        }
        if let Some(p) = &m.prix_avec_son {
            if usage != Usage::Video {
                return Err(err(
                    &champ("prix_avec_son"),
                    format!(
                        "seulement pour l'usage « video » (ce modèle sert à « {} »)",
                        usage.nom()
                    ),
                ));
            }
            if let Some(d) = p.dollars() {
                if !d.is_finite() || d < 0.0 {
                    return Err(err(
                        &champ("prix_avec_son.dollars"),
                        format!("doit être un nombre fini, supérieur ou égal à 0 (reçu {d})"),
                    ));
                }
            }
            if !p.convient_a(usage) {
                return Err(err(
                    &champ("prix_avec_son.regle"),
                    format!(
                        "cette règle de prix ne convient pas à l'usage « {} »",
                        usage.nom()
                    ),
                ));
            }
            if std::mem::discriminant(p) != std::mem::discriminant(&prix) {
                return Err(err(
                    &champ("prix_avec_son.regle"),
                    "doit être la même règle que `prix`".to_string(),
                ));
            }
        }
        verifier_parametres(&m.parametres).map_err(|(c, msg)| err(&champ(&c), msg))?;
        for (n, v) in [
            ("prompt", &m.entrees.prompt),
            ("format", &m.entrees.format),
            ("image", &m.entrees.image),
            ("images", &m.entrees.images),
            ("voix", &m.entrees.voix),
            ("nb_images", &m.entrees.nb_images),
        ] {
            if v.as_deref().is_some_and(|s| s.trim().is_empty()) {
                return Err(err(
                    &champ(&format!("entrees.{n}")),
                    "nom de champ vide".to_string(),
                ));
            }
        }
        if m.entrees
            .duree
            .as_ref()
            .is_some_and(|d| d.nom.trim().is_empty())
        {
            return Err(err(
                &champ("entrees.duree"),
                "nom de champ vide".to_string(),
            ));
        }
        if m.sortie.as_deref().is_some_and(|s| s.trim().is_empty()) {
            return Err(err(&champ("sortie"), "chemin vide".to_string()));
        }
        modeles.push(Modele {
            id: id_modele,
            nom: nom_modele,
            usage,
            description: m.description,
            prix,
            prix_avec_son: m.prix_avec_son,
            gratuit_jusqu_a: m.gratuit_jusqu_a,
            parametres: m.parametres,
            entrees: m.entrees,
            sortie: m.sortie,
            options_fournisseur: m.options_fournisseur,
        });
    }

    Ok(Fournisseur {
        id: id.to_string(),
        nom,
        description,
        site,
        protocole,
        paquet,
        adresse_base,
        cle,
        prix_verifies_le,
        modeles,
    })
}

/// `protocole = "ai-sdk"` avec `paquet = "fal" | "google" | "openrouter"`, ou un ancien nom de protocole.
fn lire_protocole(
    protocole: &str,
    paquet: Option<&str>,
    err: &dyn Fn(&str, String) -> ErreurDescription,
) -> Result<(Protocole, Paquet), ErreurDescription> {
    let par_nom = |nom: &str| Paquet::TOUS.into_iter().find(|p| p.nom() == nom);
    let connus = || {
        Paquet::TOUS
            .iter()
            .map(|p| p.nom())
            .collect::<Vec<_>>()
            .join(", ")
    };
    match protocole {
        "ai-sdk" => {
            let nom = paquet.ok_or_else(|| {
                err(
                    "paquet",
                    format!(
                        "obligatoire avec le protocole « ai-sdk » ; paquets connus : {}",
                        connus()
                    ),
                )
            })?;
            let p = par_nom(nom).ok_or_else(|| {
                err(
                    "paquet",
                    format!("paquet « {nom} » inconnu ; paquets connus : {}", connus()),
                )
            })?;
            Ok((Protocole::AiSdk, p))
        }
        // Anciens noms : le SDK fait désormais tous les appels.
        "fal" | "gemini" | "openrouter" => {
            let nom = if protocole == "gemini" {
                "google"
            } else {
                protocole
            };
            Ok((Protocole::AiSdk, par_nom(nom).expect("paquet connu")))
        }
        autre => Err(err(
            "protocole",
            format!(
                "protocole « {autre} » inconnu ; protocoles connus : ai-sdk (paquets : {})",
                connus()
            ),
        )),
    }
}

fn verifier_parametres(p: &Parametres) -> Result<(), (String, String)> {
    for (nom, v) in [
        ("duree_min_s", p.duree_min_s),
        ("duree_max_s", p.duree_max_s),
    ] {
        if let Some(v) = v {
            if !v.is_finite() || v <= 0.0 {
                return Err((
                    format!("parametres.{nom}"),
                    format!("doit être un nombre fini, supérieur à 0 (reçu {v})"),
                ));
            }
        }
    }
    if let (Some(min), Some(max)) = (p.duree_min_s, p.duree_max_s) {
        if min > max {
            return Err((
                "parametres.duree_min_s".to_string(),
                format!("la durée minimale ({min}) dépasse la durée maximale ({max})"),
            ));
        }
    }
    if let Some(d) = &p.durees {
        if d.is_empty() {
            return Err((
                "parametres.durees".to_string(),
                "la liste des durées permises ne peut pas être vide".to_string(),
            ));
        }
        if let Some(v) = d.iter().find(|v| !v.is_finite() || **v <= 0.0) {
            return Err((
                "parametres.durees".to_string(),
                format!("chaque durée doit être un nombre fini, supérieur à 0 (reçu {v})"),
            ));
        }
    }
    Ok(())
}

/// https, ou http en local (`127.0.0.1`, `localhost`) pour les tests.
fn verifier_url(url: &str) -> Result<(), String> {
    if url.chars().any(char::is_whitespace) {
        return Err(format!("adresse « {url} » invalide : pas d'espace permis"));
    }
    if let Some(reste) = url.strip_prefix("https://") {
        let hote = reste.split(['/', ':', '?', '#']).next().unwrap_or("");
        if hote.is_empty() {
            return Err(format!("adresse « {url} » invalide : nom d'hôte manquant"));
        }
        return Ok(());
    }
    if let Some(reste) = url.strip_prefix("http://") {
        let hote = reste.split(['/', ':', '?', '#']).next().unwrap_or("");
        if hote == "127.0.0.1" || hote == "localhost" {
            return Ok(());
        }
        return Err(format!(
            "adresse « {url} » refusée : http n'est permis qu'en local (127.0.0.1, localhost)"
        ));
    }
    Err(format!(
        "adresse « {url} » invalide : elle doit commencer par https://"
    ))
}

fn verifier_date(date: &str) -> Result<(), String> {
    let faux = || format!("date « {date} » invalide : format attendu AAAA-MM-JJ, jour existant");
    let parties: Vec<&str> = date.split('-').collect();
    if parties.len() != 3
        || parties[0].len() != 4
        || parties[1].len() != 2
        || parties[2].len() != 2
        || !parties
            .iter()
            .all(|p| p.chars().all(|c| c.is_ascii_digit()))
    {
        return Err(faux());
    }
    let (a, m, j): (u32, u32, u32) = (
        parties[0].parse().map_err(|_| faux())?,
        parties[1].parse().map_err(|_| faux())?,
        parties[2].parse().map_err(|_| faux())?,
    );
    let bissextile = (a % 4 == 0 && a % 100 != 0) || a % 400 == 0;
    let max = match m {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if bissextile => 29,
        2 => 28,
        _ => return Err(faux()),
    };
    if j == 0 || j > max {
        return Err(faux());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    pub(crate) const EXEMPLE: &str = include_str!("../tests/donnees/exemple.toml");

    fn sans(ligne_debut: &str) -> String {
        EXEMPLE
            .lines()
            .filter(|l| !l.starts_with(ligne_debut))
            .collect::<Vec<_>>()
            .join("\n")
    }

    fn erreur(texte: &str) -> String {
        lire_fournisseur("exemple", "exemple.toml", texte)
            .unwrap_err()
            .to_string()
    }

    #[test]
    fn lit_un_fichier_complet() {
        let f = lire_fournisseur("exemple", "exemple.toml", EXEMPLE).unwrap();
        assert_eq!(f.id, "exemple");
        assert_eq!(f.protocole, Protocole::AiSdk);
        assert_eq!(f.paquet, Paquet::Fal, "ancien nom `fal` lu");
        assert_eq!(f.modeles.len(), 4);
        let v = f.modele("ex/video-1").unwrap();
        assert_eq!(v.prix, RegleDePrix::ParSeconde { dollars: 0.08 });
        assert_eq!(v.parametres.duree_max_s, Some(10.0));
        assert_eq!(
            f.cle.aide.as_deref(),
            Some("Copiez la clé commençant par ex_.")
        );
        assert_eq!(
            f.modele("ex/transcription-1").unwrap().prix,
            RegleDePrix::Gratuit
        );
    }

    #[test]
    fn prix_avec_son_pour_la_video() {
        let texte = EXEMPLE.replace(
            "id = \"ex/video-1\"",
            "id = \"ex/video-1\"\nprix_avec_son = { regle = \"par_seconde\", dollars = 0.12 }",
        );
        let f = lire_fournisseur("e", "e.toml", &texte).unwrap();
        let v = f.modele("ex/video-1").unwrap();
        assert_eq!(
            v.prix_avec_son,
            Some(RegleDePrix::ParSeconde { dollars: 0.12 })
        );
        assert_eq!(f.modele("ex/image-1").unwrap().prix_avec_son, None);
    }

    #[test]
    fn prix_avec_son_refuse_hors_video_ou_incoherent() {
        let ligne = "prix_avec_son = { regle = \"par_image\", dollars = 0.1 }";
        let e = erreur(&EXEMPLE.replace(
            "id = \"ex/image-1\"",
            &format!("id = \"ex/image-1\"\n{ligne}"),
        ));
        assert!(e.contains("prix_avec_son") && e.contains("video"), "{e}");
        let avec = |ligne: &str| {
            erreur(&EXEMPLE.replace(
                "id = \"ex/video-1\"",
                &format!("id = \"ex/video-1\"\n{ligne}"),
            ))
        };
        let e = avec("prix_avec_son = { regle = \"par_seconde\", dollars = -1.0 }");
        assert!(e.contains("prix_avec_son.dollars"), "{e}");
        let e = avec("prix_avec_son = { regle = \"fixe\", dollars = 1.0 }");
        assert!(e.contains("prix_avec_son.regle"), "{e}");
        let e = avec("prix_avec_son = { regle = \"par_image\", dollars = 1.0 }");
        assert!(e.contains("prix_avec_son.regle"), "{e}");
    }

    #[test]
    fn protocole_inconnu_nomme_les_connus() {
        let e = erreur(&EXEMPLE.replace("\"fal\"", "\"zorglub\""));
        assert!(e.contains("protocole"), "{e}");
        assert!(
            e.contains("zorglub") && e.contains("ai-sdk") && e.contains("fal, google, openrouter"),
            "{e}"
        );
    }

    #[test]
    fn protocole_ai_sdk_avec_paquet_et_options() {
        let texte = EXEMPLE.replace(
            "protocole = \"fal\"",
            "protocole = \"ai-sdk\"\npaquet = \"google\"",
        ) + "\n[[modeles]]\nid = \"ex/video-2\"\nnom = \"V2\"\nusage = \"video\"\nprix = { regle = \"par_seconde\", dollars = 0.1 }\nparametres = { durees = [4, 6, 8] }\n[modeles.options_fournisseur]\nresolution = \"720p\"\nduration = \"{duree}\"\n";
        let f = lire_fournisseur("exemple", "exemple.toml", &texte).unwrap();
        assert_eq!((f.protocole, f.paquet), (Protocole::AiSdk, Paquet::Google));
        let m = f.modele("ex/video-2").unwrap();
        assert_eq!(m.parametres.durees, Some(vec![4.0, 6.0, 8.0]));
        assert_eq!(m.options_fournisseur["resolution"], "720p");
        assert_eq!(m.options_fournisseur["duration"], "{duree}");
        let sans_paquet = EXEMPLE.replace("protocole = \"fal\"", "protocole = \"ai-sdk\"");
        let e = erreur(&sans_paquet);
        assert!(
            e.contains("paquet") && e.contains("fal, google, openrouter"),
            "{e}"
        );
        let e = erreur(&texte.replace("\"google\"", "\"zorglub\""));
        assert!(e.contains("zorglub"), "{e}");
        let e = erreur(&texte.replace("durees = [4, 6, 8]", "durees = []"));
        assert!(e.contains("durees"), "{e}");
    }

    #[test]
    fn gemini_est_lu_comme_google() {
        let f = lire_fournisseur(
            "exemple",
            "exemple.toml",
            &EXEMPLE.replace("\"fal\"", "\"gemini\""),
        )
        .unwrap();
        assert_eq!(f.paquet, Paquet::Google);
    }

    #[test]
    fn modele_sans_prix_refuse() {
        let e = erreur(&sans("prix = { regle = \"par_image\""));
        assert!(
            e.contains("ex/image-1") && e.contains("pas de prix connu"),
            "{e}"
        );
    }

    #[test]
    fn ids_de_modeles_en_double() {
        let e = erreur(&EXEMPLE.replace("ex/image-1", "ex/video-1"));
        assert!(e.contains("en double"), "{e}");
    }

    #[test]
    fn urls_invalides() {
        assert!(
            erreur(&EXEMPLE.replace("https://api.exemple.test", "ftp://x"))
                .contains("adresse_base")
        );
        assert!(
            erreur(&EXEMPLE.replace("https://api.exemple.test", "http://exemple.test"))
                .contains("http n'est permis qu'en local")
        );
        let local = EXEMPLE.replace("https://api.exemple.test", "http://127.0.0.1:8080");
        assert!(lire_fournisseur("e", "e.toml", &local).is_ok());
        let local = EXEMPLE.replace("https://api.exemple.test", "http://localhost");
        assert!(lire_fournisseur("e", "e.toml", &local).is_ok());
    }

    #[test]
    fn dates_invalides() {
        for mauvaise in ["2026-13-01", "2026-02-30", "30/11/2026", "2026-1-1"] {
            let e = erreur(&EXEMPLE.replace("2026-11-30", mauvaise));
            assert!(e.contains("prix_verifies_le"), "{mauvaise} : {e}");
        }
        assert!(
            lire_fournisseur("e", "e.toml", &EXEMPLE.replace("2026-11-30", "2028-02-29")).is_ok()
        );
    }

    #[test]
    fn prix_et_durees_incoherents() {
        let e = erreur(&EXEMPLE.replace("dollars = 0.08", "dollars = -1.0"));
        assert!(e.contains("prix.dollars"), "{e}");
        let e = erreur(&EXEMPLE.replace("duree_min_s = 2.0", "duree_min_s = 20.0"));
        assert!(e.contains("durée minimale"), "{e}");
        let e = erreur(&EXEMPLE.replace(
            "regle = \"par_image\"",
            "regle = \"par_millier_caracteres\"",
        ));
        assert!(e.contains("ne convient pas"), "{e}");
    }

    #[test]
    fn champs_manquants_et_inconnus() {
        assert!(erreur(&sans("nom = \"Exemple")).contains("nom"));
        assert!(erreur(&format!("{EXEMPLE}\nbidule = 1")).contains("bidule"));
        assert!(erreur("nom = \"x\"\nmodeles = []").contains("site"));
        let sans_modeles = EXEMPLE.split("[[modeles]]").next().unwrap();
        assert!(erreur(sans_modeles).contains("au moins un modèle"));
    }

    #[test]
    fn entrees_et_sortie_facultatives_avec_defauts() {
        let f = lire_fournisseur("exemple", "exemple.toml", EXEMPLE).unwrap();
        let v = f.modele("ex/video-1").unwrap();
        assert_eq!(v.entrees, Entrees::default());
        assert_eq!(v.sortie, None);
        let e = v.entrees.pour(Usage::Video);
        assert_eq!(e.prompt.as_deref(), Some("prompt"));
        assert_eq!(e.duree.unwrap().nom, "duration");
        assert_eq!(e.image.as_deref(), Some("image_url"));
        let e = Entrees::default().pour(Usage::Image);
        assert_eq!(e.images.as_deref(), Some("image_urls"));
        let e = Entrees {
            image: Some("input_image".into()),
            ..Default::default()
        }
        .pour(Usage::Image);
        assert_eq!(e.images, None);
    }

    #[test]
    fn lit_entrees_et_sortie() {
        let texte = EXEMPLE.replace(
            "parametres = { duree_min_s = 2.0, duree_max_s = 10.0, formats = [\"16:9\", \"9:16\"] }",
            "sortie = \"data.video.url\"\n[modeles.entrees]\nprompt = \"text\"\nduree = { nom = \"length\", forme = \"texte_avec_s\" }\nformat = \"ratio\"\nfixes = { resolution = \"1080p\", audio = false }\n[[modeles]]\nid = \"ex/autre\"\nnom = \"Autre\"\nusage = \"video\"\nprix = { regle = \"gratuit\" }\n[modeles.entrees]\nduree = \"seconds\"",
        );
        let f = lire_fournisseur("exemple", "exemple.toml", &texte).unwrap();
        let v = f.modele("ex/video-1").unwrap();
        assert_eq!(v.sortie.as_deref(), Some("data.video.url"));
        assert_eq!(v.entrees.prompt.as_deref(), Some("text"));
        let d = v.entrees.duree.clone().unwrap();
        assert_eq!(
            (d.nom.as_str(), d.forme),
            ("length", FormeDuree::TexteAvecS)
        );
        assert_eq!(v.entrees.fixes["resolution"], "1080p");
        assert_eq!(v.entrees.fixes["audio"], false);
        let a = f.modele("ex/autre").unwrap().entrees.duree.clone().unwrap();
        assert_eq!(a.forme, FormeDuree::TexteSecondes);
        let mauvais = texte.replace("texte_avec_s", "en_lettres");
        assert!(lire_fournisseur("e", "e.toml", &mauvais).is_err());
    }

    #[test]
    fn formes_de_duree() {
        assert_eq!(FormeDuree::Nombre.valeur(5.0), serde_json::json!(5));
        assert_eq!(
            FormeDuree::TexteSecondes.valeur(5.0),
            serde_json::json!("5")
        );
        assert_eq!(FormeDuree::TexteAvecS.valeur(5.0), serde_json::json!("5s"));
        assert_eq!(FormeDuree::Nombre.valeur(2.5), serde_json::json!(2.5));
    }

    #[test]
    fn id_de_fichier_avec_espace() {
        let e = lire_fournisseur("a b", "a b.toml", EXEMPLE)
            .unwrap_err()
            .to_string();
        assert!(e.contains("sans espace"), "{e}");
    }
}
