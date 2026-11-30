//! Outils de l'agent pour les fournisseurs : `fournisseurs_lire` et `generer`.
//!
//! Décodage validé des arguments (messages en français qui disent à l'agent quoi corriger), type de la
//! demande (il alimente la carte de coût) et textes de réponse réutilisables par l'app.
//!
//! Règles du produit : la clé n'est jamais donnée à l'agent ; une génération payante montre son prix et
//! attend un oui de la personne, quel que soit le niveau d'autonomie ; une voie gratuite est toujours
//! proposée.

use champ_core::budget::Montant;
use champ_core::projet::Format;
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};

use crate::outils::{
    inconnus, objet, texte_optionnel, texte_requis, LONGUEUR_MAX, LONGUEUR_NOTE_MAX,
};

pub const FOURNISSEURS_LIRE: &str = "fournisseurs_lire";
pub const GENERER: &str = "generer";
pub const GENERER_LOT: &str = "generer_lot";
pub const VOIX_PROPOSER: &str = "voix_proposer";

/// Longueur maximale de la demande ou du texte à dire, en caractères.
pub const TEXTE_GENERER_MAX: usize = 4000;
/// Durée maximale d'une vidéo générée, en secondes.
pub const DUREE_GENERER_MAX_S: f64 = 60.0;
/// Nombre maximal d'images de référence.
pub const IMAGES_REFERENCE_MAX: usize = 4;
/// Longueur maximale d'un nom de fichier souhaité, en caractères.
pub const NOM_FICHIER_MAX: usize = 80;
/// Dossier où arrivent les fichiers générés.
pub const DOSSIER_GENERE: &str = "sources/genere";
/// Dossier d'un storyboard : `sources/genere/storyboard/01.png`, `02.png`… (`storyboard-2` si le premier existe).
pub const DOSSIER_STORYBOARD: &str = "storyboard";
/// Nombre maximal d'images d'un lot.
pub const LOT_MAX: usize = 12;
/// Nombre maximal de voix proposées d'un coup.
pub const VOIX_PROPOSEES_MAX: usize = 5;
/// Longueur maximale du texte d'essai d'une voix, en caractères.
pub const TEXTE_ESSAI_MAX: usize = 300;

const USAGES: [&str; 3] = ["video", "image", "voix"];
const FORMATS: [&str; 4] = ["16:9", "9:16", "1:1", "4:5"];

/// Ce que l'agent veut générer. Local à l'outil : la transcription n'est pas une génération.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub enum UsageGeneration {
    Video,
    Image,
    Voix,
}

impl UsageGeneration {
    pub fn libelle(self) -> &'static str {
        match self {
            Self::Video => "vidéo",
            Self::Image => "image",
            Self::Voix => "voix",
        }
    }

    fn depuis(brut: &str) -> Option<Self> {
        match brut {
            "video" => Some(Self::Video),
            "image" => Some(Self::Image),
            "voix" => Some(Self::Voix),
            _ => None,
        }
    }
}

/// Une génération demandée par l'agent (données de la carte de coût).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct DemandeGenerer {
    pub usage: UsageGeneration,
    /// La demande (image, vidéo) ou le texte à dire (voix).
    pub texte: String,
    /// Sinon l'app choisit selon les préférences du projet et les clés présentes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub fournisseur: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub modele: Option<String>,
    /// Durée d'une vidéo, en secondes (> 0, 60 au plus).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub duree_s: Option<f64>,
    /// Vidéo avec le son du modèle (ambiance, bruitages, dialogues). Absent ou faux : sans son, moins cher.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub son: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub format: Option<Format>,
    /// Nom de la voix ; par défaut celle de la marque du projet.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub voix: Option<String>,
    /// Images de référence, chemins relatifs au dossier du projet.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub images: Vec<String>,
    /// Nom de fichier souhaité, sans extension.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub nom: Option<String>,
    /// Pourquoi cette génération : affiché sur la carte de coût.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub raison: Option<String>,
}

/// Une image d'un lot (une scène du storyboard).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct ImageLot {
    /// La demande de cette image.
    pub texte: String,
    /// Nom de fichier souhaité, sans extension ; sinon « 01 », « 02 »… selon le rang dans le lot.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub nom: Option<String>,
    /// Images de référence de cette image, chemins relatifs au dossier du projet.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub images: Vec<String>,
}

/// Plusieurs images d'un coup : le storyboard d'un script (une carte de coût pour tout le lot).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct DemandeLot {
    pub images: Vec<ImageLot>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub format: Option<Format>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub fournisseur: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub modele: Option<String>,
    /// Pourquoi ce lot : affiché sur la carte de coût.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub raison: Option<String>,
}

impl DemandeLot {
    /// La demande de l'image `i` comme une génération d'image seule (pour le choix du modèle, le devis,
    /// la fiche et le journal).
    pub fn demande(&self, i: usize) -> DemandeGenerer {
        let image = &self.images[i];
        DemandeGenerer {
            usage: UsageGeneration::Image,
            texte: image.texte.clone(),
            fournisseur: self.fournisseur.clone(),
            modele: self.modele.clone(),
            duree_s: None,
            son: None,
            format: self.format,
            voix: None,
            images: image.images.clone(),
            nom: image.nom.clone(),
            raison: self.raison.clone(),
        }
    }
}

/// Une voix proposée par l'agent.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct VoixProposee {
    /// Fournisseur (identifiant, ou nom : « gemini », « Google Gemini TTS »).
    pub fournisseur: String,
    /// Nom de la voix chez ce fournisseur (ex. « Algieba »).
    pub voix: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub modele: Option<String>,
    /// Pourquoi cette voix : affiché sous son nom.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub pourquoi: Option<String>,
}

/// Des voix à écouter et à choisir (aucune génération côté agent).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct PropositionVoix {
    pub voix: Vec<VoixProposee>,
    /// Phrase dite à l'écoute ; sinon une phrase d'essai par défaut.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub texte_essai: Option<String>,
}

/// Les quatre définitions d'outils, à la suite des autres dans `tools/list`.
pub fn definitions() -> Vec<Value> {
    vec![
        json!({
            "name": FOURNISSEURS_LIRE,
            "description": "Dit ce qu'on peut faire pour une vidéo, une image ou une voix : la voie gratuite \
                (composer en local, Whisper, offre gratuite Gemini TTS…), les fournisseurs et modèles avec \
                leur prix (ex. « ≈ 0,08 $/s » ; pour une vidéo, le prix sans son et le prix avec son quand le modèle sait \
                faire le son), si une clé est déjà enregistrée, et le budget restant du \
                projet et du mois. Les clés ne te sont jamais données. \
                À appeler avant de proposer une génération. Propose toujours aussi la voie gratuite. \
                Ne génère jamais sans que la personne ait vu le prix.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "usage": {"type": "string", "enum": USAGES, "description": "Un seul usage ; sans cet argument, tous."}
                },
                "additionalProperties": false
            }
        }),
        json!({
            "name": GENERER,
            "description": "Génère une vidéo, une image ou une voix avec un fournisseur payant ou gratuit, \
                et la range dans le projet. Le prix est montré à la personne avant l'appel : elle peut \
                refuser. Une génération payante attend toujours son oui, quel que soit son niveau \
                d'autonomie. \
                Appelle d'abord fournisseurs_lire pour connaître les prix, et propose toujours la voie \
                gratuite en parallèle. Si elle refuse, ou si la clé manque et qu'elle choisit « faire sans », \
                passe à la voie gratuite sans insister ni redemander. Si le plafond du projet ou du mois est \
                atteint, c'est bloqué : seule la personne peut le relever. \
                Vidéo : par défaut elle est générée sans son, c'est moins cher, et tu ajoutes d'ordinaire ta propre \
                voix et ta musique. Passe « son »: true seulement si la personne veut le son du modèle (ambiance, \
                bruitages, dialogues) ; seuls les modèles qui font le son sont alors proposés, et la personne peut \
                encore changer ce choix sur la carte de coût. \
                La génération peut durer plusieurs minutes : attends la réponse, la personne voit l'avancement \
                et peut arrêter. Le fichier arrive dans sources/genere/ et la réponse donne son chemin.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "usage": {"type": "string", "enum": USAGES, "description": "Ce qu'on génère."},
                    "texte": {"type": "string", "maxLength": TEXTE_GENERER_MAX, "description": "La demande pour une image ou une vidéo, ou le texte à dire pour une voix."},
                    "fournisseur": {"type": "string", "maxLength": LONGUEUR_MAX, "description": "Sinon, l'app choisit selon les préférences du projet et les clés présentes."},
                    "modele": {"type": "string", "maxLength": LONGUEUR_MAX, "description": "Modèle du fournisseur (tel que fournisseurs_lire le donne)."},
                    "duree_s": {"type": "number", "exclusiveMinimum": 0, "maximum": DUREE_GENERER_MAX_S, "description": "Durée de la vidéo, en secondes (vidéo seulement)."},
                    "son": {"type": "boolean", "description": "Vidéo seulement. Faux par défaut (sans son, moins cher). Vrai : le son du modèle (ambiance, bruitages, dialogues), plus cher, seulement les modèles qui en font."},
                    "format": {"type": "string", "enum": FORMATS, "description": "Format de l'image ou de la vidéo."},
                    "voix": {"type": "string", "maxLength": LONGUEUR_MAX, "description": "Nom de la voix (voix seulement). Par défaut, celle de la marque du projet."},
                    "images": {
                        "type": "array", "maxItems": IMAGES_REFERENCE_MAX,
                        "items": {"type": "string", "maxLength": LONGUEUR_MAX},
                        "description": "Images de référence (image ou vidéo), chemins relatifs au projet, sans « .. » (ex. « sources/visage.png »)."
                    },
                    "nom": {"type": "string", "maxLength": NOM_FICHIER_MAX, "description": "Nom de fichier souhaité, sans extension : lettres, chiffres, « - » et « _ »."},
                    "raison": {"type": "string", "maxLength": LONGUEUR_NOTE_MAX, "description": "Pourquoi cette génération : affichée sur la carte de coût."}
                },
                "required": ["usage", "texte"],
                "additionalProperties": false
            }
        }),
        json!({
            "name": GENERER_LOT,
            "description": "Génère plusieurs images d'un coup : le storyboard d'un script (une image par scène), \
                dans la direction artistique de la marque si le projet en a une. La personne voit UNE seule \
                carte de coût pour tout le lot : chaque image avec sa demande et son prix, le total ; elle \
                décoche les images qu'elle ne veut pas, puis valide. Une génération payante attend toujours \
                son oui, quel que soit son niveau d'autonomie. Même clé et même modèle pour tout le lot \
                (choisis comme pour « generer »). \
                Appelle d'abord fournisseurs_lire pour connaître les prix, et propose toujours la voie gratuite \
                en parallèle (images tirées de ses sources, composition locale). Si elle refuse ou décoche \
                tout, passe à la voie gratuite sans insister. Si le plafond du projet ou du mois est atteint, \
                c'est bloqué : seule la personne peut le relever. \
                Les images sont générées une à une, la personne voit l'avancement (« Image 2 sur 5 ») et peut \
                arrêter : le reste n'est alors ni généré ni payé. La réponse donne le chemin de chaque image \
                obtenue (sources/genere/storyboard/01.png, 02.png…, le numéro est le rang de la scène dans ta \
                liste), ce qui a été décoché, ce qui a échoué ou n'a pas été lancé. Écris dans chaque demande \
                ce qu'on voit (sujet, cadrage, lumière, ambiance) sans répéter la charte, et garde le même \
                style d'une image à l'autre. Pas de projet ouvert : pas de storyboard.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "images": {
                        "type": "array", "minItems": 1, "maxItems": LOT_MAX,
                        "description": "Une entrée par image, dans l'ordre des scènes (1 à 12).",
                        "items": {
                            "type": "object",
                            "properties": {
                                "texte": {"type": "string", "maxLength": TEXTE_GENERER_MAX, "description": "La demande de cette image."},
                                "nom": {"type": "string", "maxLength": NOM_FICHIER_MAX, "description": "Nom de fichier souhaité, sans extension (lettres, chiffres, « - » et « _ »). Sinon « 01 », « 02 »…"},
                                "images": {
                                    "type": "array", "maxItems": IMAGES_REFERENCE_MAX,
                                    "items": {"type": "string", "maxLength": LONGUEUR_MAX},
                                    "description": "Images de référence de cette image, chemins relatifs au projet, sans « .. » (ex. « sources/visage.png »)."
                                }
                            },
                            "required": ["texte"],
                            "additionalProperties": false
                        }
                    },
                    "format": {"type": "string", "enum": FORMATS, "description": "Format de toutes les images."},
                    "fournisseur": {"type": "string", "maxLength": LONGUEUR_MAX, "description": "Sinon, l'app choisit selon les préférences du projet et les clés présentes."},
                    "modele": {"type": "string", "maxLength": LONGUEUR_MAX, "description": "Modèle du fournisseur (tel que fournisseurs_lire le donne)."},
                    "raison": {"type": "string", "maxLength": LONGUEUR_NOTE_MAX, "description": "Pourquoi ce lot : affichée sur la carte de coût."}
                },
                "required": ["images"],
                "additionalProperties": false
            }
        }),
        json!({
            "name": VOIX_PROPOSER,
            "description": "Propose à la personne jusqu'à 5 voix à écouter, avant de générer une voix off. \
                Elle voit une carte « Choisis une voix » : chaque voix avec un bouton « Écouter » (environ \
                5 secondes ; l'écoute payante montre son prix et demande son accord, la gratuite ou déjà \
                entendue ne coûte rien), la voix de la marque présélectionnée si le projet en a une, puis \
                « Choisir cette voix » ou « Aucune, propose d'autres voix ». Rend la voix choisie \
                (fournisseur, voix, modèle) ou la demande d'autres voix ; attend la personne sans limite de \
                temps. Rien n'est généré par cet outil : après le choix, génère la voix off avec « generer » \
                (usage « voix », avec cette voix), qui montrera son propre prix. \
                Appelle d'abord fournisseurs_lire (usage « voix ») pour connaître les fournisseurs, leurs \
                voix et leurs prix ; mets une voix gratuite dans la liste quand il y en a une. Donne en \
                « pourquoi » une phrase courte par voix (ton, rythme). Pour le texte d'essai, prends par défaut \
                une phrase de ton script, la personne entend ainsi la voix sur ce qu'elle dira. Tu proposes, \
                la personne décide : si elle demande d'autres voix, propose-en d'autres, sans répéter celles \
                qu'elle a déjà écoutées.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "voix": {
                        "type": "array", "minItems": 1, "maxItems": VOIX_PROPOSEES_MAX,
                        "description": "Les voix à écouter (1 à 5).",
                        "items": {
                            "type": "object",
                            "properties": {
                                "fournisseur": {"type": "string", "maxLength": LONGUEUR_MAX, "description": "Fournisseur de la voix, tel que fournisseurs_lire le donne (ex. « gemini »)."},
                                "voix": {"type": "string", "maxLength": LONGUEUR_MAX, "description": "Nom de la voix chez ce fournisseur (ex. « Algieba »)."},
                                "modele": {"type": "string", "maxLength": LONGUEUR_MAX, "description": "Modèle de voix du fournisseur ; sinon le moins cher."},
                                "pourquoi": {"type": "string", "maxLength": LONGUEUR_NOTE_MAX, "description": "Pourquoi cette voix, en une phrase."}
                            },
                            "required": ["fournisseur", "voix"],
                            "additionalProperties": false
                        }
                    },
                    "texte_essai": {"type": "string", "maxLength": TEXTE_ESSAI_MAX, "description": "La phrase dite à l'écoute (300 caractères au plus). Par défaut, une phrase de ton script."}
                },
                "required": ["voix"],
                "additionalProperties": false
            }
        }),
    ]
}

/// Décode `fournisseurs_lire` : l'usage demandé, ou `None` pour tous.
pub fn decoder_lire(arguments: &Value) -> Result<Option<UsageGeneration>, String> {
    const C: &str = FOURNISSEURS_LIRE;
    let obj = objet(arguments, C)?;
    inconnus(obj, &["usage"], C)?;
    match obj.get("usage") {
        None | Some(Value::Null) => Ok(None),
        Some(v) => usage_de(v, C).map(Some),
    }
}

fn usage_de(v: &Value, contexte: &str) -> Result<UsageGeneration, String> {
    v.as_str().and_then(UsageGeneration::depuis).ok_or_else(|| {
        format!(
            "{contexte} : « usage » doit être l'un de {}.",
            USAGES.join(", ")
        )
    })
}

/// Chemin relatif au projet : ni `..`, ni chemin absolu, ni lecteur.
fn valider_chemin(chemin: &str, ctx: &str) -> Result<(), String> {
    let ok = !chemin.contains(['\\', '\0', ':'])
        && chemin
            .split('/')
            .all(|s| !s.is_empty() && s != "." && s != "..");
    if ok {
        Ok(())
    } else {
        Err(format!(
            "{ctx} : doit être un chemin relatif au projet, sans « .. » ni « / » au début \
             (ex. « sources/visage.png »). Reçu : « {chemin} »."
        ))
    }
}

const RESERVES: [&str; 6] = ["con", "prn", "aux", "nul", "com", "lpt"];

/// Nom de fichier portable (Mac, Windows, Linux) : lettres, chiffres, `-`, `_`, sans nom réservé.
fn nom_portable(nom: &str) -> bool {
    let reserve = {
        let bas = nom.to_lowercase();
        RESERVES.iter().any(|r| {
            bas == *r
                || (matches!(*r, "com" | "lpt")
                    && bas.len() == 4
                    && bas.starts_with(r)
                    && bas.ends_with(|c: char| c.is_ascii_digit() && c != '0'))
        })
    };
    !reserve
        && nom
            .chars()
            .all(|c| c.is_alphanumeric() || c == '-' || c == '_')
}

/// Les images de référence (`images`) : chemins relatifs au projet, sans doublon.
fn chemins_references(obj: &Map<String, Value>, ctx_outil: &str) -> Result<Vec<String>, String> {
    let mut images: Vec<String> = Vec::new();
    match obj.get("images") {
        None | Some(Value::Null) => {}
        Some(Value::Array(a)) if a.len() > IMAGES_REFERENCE_MAX => {
            return Err(format!(
            "{ctx_outil} : {} images de référence, c'est trop (au plus {IMAGES_REFERENCE_MAX}).",
            a.len()
        ))
        }
        Some(Value::Array(a)) => {
            for (i, v) in a.iter().enumerate() {
                let ctx = format!("{ctx_outil}, image {}", i + 1);
                let chemin = v
                    .as_str()
                    .map(str::trim)
                    .filter(|c| !c.is_empty() && c.chars().count() <= LONGUEUR_MAX)
                    .ok_or_else(|| {
                        format!(
                            "{ctx} : doit être un chemin (texte) d'au plus {LONGUEUR_MAX} caractères."
                        )
                    })?;
                valider_chemin(chemin, &ctx)?;
                if !images.iter().any(|x| x == chemin) {
                    images.push(chemin.to_string());
                }
            }
        }
        Some(_) => {
            return Err(format!(
                "{ctx_outil} : « images » doit être une liste de chemins."
            ))
        }
    }
    Ok(images)
}

fn duree(obj: &Map<String, Value>, ctx: &str) -> Result<Option<f64>, String> {
    match obj.get("duree_s") {
        None | Some(Value::Null) => Ok(None),
        Some(v) => v
            .as_f64()
            .filter(|d| d.is_finite() && *d > 0.0 && *d <= DUREE_GENERER_MAX_S)
            .map(Some)
            .ok_or_else(|| {
                format!(
                    "{ctx} : « duree_s » doit être un nombre de secondes supérieur à 0, \
                     {DUREE_GENERER_MAX_S} au plus."
                )
            }),
    }
}

/// Décode `generer`.
pub fn decoder_generer(arguments: &Value) -> Result<DemandeGenerer, String> {
    const C: &str = GENERER;
    let obj = objet(arguments, C)?;
    inconnus(
        obj,
        &[
            "usage",
            "texte",
            "fournisseur",
            "modele",
            "duree_s",
            "son",
            "format",
            "voix",
            "images",
            "nom",
            "raison",
        ],
        C,
    )?;
    let usage = match obj.get("usage") {
        None | Some(Value::Null) => {
            return Err(format!(
                "{C} : le champ « usage » est obligatoire ({}).",
                USAGES.join(", ")
            ))
        }
        Some(v) => usage_de(v, C)?,
    };
    let texte = texte_requis(obj, "texte", C, TEXTE_GENERER_MAX)?;
    let duree_s = duree(obj, C)?;
    if duree_s.is_some() && usage != UsageGeneration::Video {
        return Err(format!(
            "{C} : « duree_s » ne sert que pour une vidéo, retire-le."
        ));
    }
    let son = match obj.get("son") {
        None | Some(Value::Null) => None,
        Some(Value::Bool(b)) => Some(*b),
        Some(_) => {
            return Err(format!(
                "{C} : « son » doit être un booléen (true ou false)."
            ))
        }
    };
    if son.is_some() && usage != UsageGeneration::Video {
        return Err(format!(
            "{C} : « son » ne sert que pour une vidéo, retire-le."
        ));
    }
    let format = match obj.get("format") {
        None | Some(Value::Null) => None,
        Some(v) => Some(
            v.as_str()
                .filter(|t| FORMATS.contains(t))
                .and_then(|t| serde_json::from_value(Value::String(t.to_string())).ok())
                .ok_or_else(|| {
                    format!("{C} : « format » doit être l'un de {}.", FORMATS.join(", "))
                })?,
        ),
    };
    if format.is_some() && usage == UsageGeneration::Voix {
        return Err(format!(
            "{C} : « format » ne sert pas pour une voix, retire-le."
        ));
    }
    let voix = texte_optionnel(obj, "voix", C, LONGUEUR_MAX)?;
    if voix.is_some() && usage != UsageGeneration::Voix {
        return Err(format!(
            "{C} : « voix » ne sert que pour une voix, retire-le."
        ));
    }
    let images = chemins_references(obj, C)?;
    if !images.is_empty() && usage == UsageGeneration::Voix {
        return Err(format!(
            "{C} : « images » ne sert pas pour une voix, retire-le."
        ));
    }
    let nom = texte_optionnel(obj, "nom", C, NOM_FICHIER_MAX)?;
    if let Some(n) = &nom {
        if !nom_portable(n) {
            return Err(format!(
                "{C} : « nom » doit être un nom de fichier portable sans extension : lettres, chiffres, \
                 « - » et « _ » seulement, et pas un nom réservé de Windows (CON, NUL, COM1…). Reçu : « {n} »."
            ));
        }
    }
    Ok(DemandeGenerer {
        usage,
        texte,
        fournisseur: texte_optionnel(obj, "fournisseur", C, LONGUEUR_MAX)?,
        modele: texte_optionnel(obj, "modele", C, LONGUEUR_MAX)?,
        duree_s,
        son,
        format,
        voix,
        images,
        nom,
        raison: texte_optionnel(obj, "raison", C, LONGUEUR_NOTE_MAX)?,
    })
}

/// Décode `generer_lot`.
pub fn decoder_lot(arguments: &Value) -> Result<DemandeLot, String> {
    const C: &str = GENERER_LOT;
    let obj = objet(arguments, C)?;
    inconnus(
        obj,
        &["images", "format", "fournisseur", "modele", "raison"],
        C,
    )?;
    let liste = match obj.get("images") {
        None | Some(Value::Null) => {
            return Err(format!(
                "{C} : le champ « images » est obligatoire (1 à {LOT_MAX} images)."
            ))
        }
        Some(Value::Array(a)) => a,
        Some(_) => return Err(format!("{C} : « images » doit être une liste d'images.")),
    };
    if liste.is_empty() || liste.len() > LOT_MAX {
        return Err(format!(
            "{C} : {} images, il en faut de 1 à {LOT_MAX}. Pour un plus long storyboard, fais plusieurs lots.",
            liste.len()
        ));
    }
    let mut images: Vec<ImageLot> = Vec::with_capacity(liste.len());
    for (i, v) in liste.iter().enumerate() {
        let ctx = format!("{C}, image {}", i + 1);
        let o = objet(v, &ctx)?;
        inconnus(o, &["texte", "nom", "images"], &ctx)?;
        let texte = texte_requis(o, "texte", &ctx, TEXTE_GENERER_MAX)?;
        let nom = texte_optionnel(o, "nom", &ctx, NOM_FICHIER_MAX)?;
        if let Some(n) = &nom {
            if !nom_portable(n) {
                return Err(format!(
                    "{ctx} : « nom » doit être un nom de fichier portable sans extension : lettres, chiffres, \
                     « - » et « _ » seulement, et pas un nom réservé de Windows (CON, NUL, COM1…). Reçu : « {n} »."
                ));
            }
            if images
                .iter()
                .any(|x| x.nom.as_deref().is_some_and(|y| y.eq_ignore_ascii_case(n)))
            {
                return Err(format!(
                    "{ctx} : le nom « {n} » est déjà pris par une autre image du lot."
                ));
            }
        }
        images.push(ImageLot {
            texte,
            nom,
            images: chemins_references(o, &ctx)?,
        });
    }
    let format = match obj.get("format") {
        None | Some(Value::Null) => None,
        Some(v) => Some(
            v.as_str()
                .filter(|t| FORMATS.contains(t))
                .and_then(|t| serde_json::from_value(Value::String(t.to_string())).ok())
                .ok_or_else(|| {
                    format!("{C} : « format » doit être l'un de {}.", FORMATS.join(", "))
                })?,
        ),
    };
    Ok(DemandeLot {
        images,
        format,
        fournisseur: texte_optionnel(obj, "fournisseur", C, LONGUEUR_MAX)?,
        modele: texte_optionnel(obj, "modele", C, LONGUEUR_MAX)?,
        raison: texte_optionnel(obj, "raison", C, LONGUEUR_NOTE_MAX)?,
    })
}

/// Décode `voix_proposer`.
pub fn decoder_voix(arguments: &Value) -> Result<PropositionVoix, String> {
    const C: &str = VOIX_PROPOSER;
    let obj = objet(arguments, C)?;
    inconnus(obj, &["voix", "texte_essai"], C)?;
    let liste = match obj.get("voix") {
        None | Some(Value::Null) => {
            return Err(format!(
                "{C} : le champ « voix » est obligatoire (1 à {VOIX_PROPOSEES_MAX} voix)."
            ))
        }
        Some(Value::Array(a)) => a,
        Some(_) => return Err(format!("{C} : « voix » doit être une liste de voix.")),
    };
    if liste.is_empty() || liste.len() > VOIX_PROPOSEES_MAX {
        return Err(format!(
            "{C} : {} voix, il en faut de 1 à {VOIX_PROPOSEES_MAX}.",
            liste.len()
        ));
    }
    let mut voix: Vec<VoixProposee> = Vec::with_capacity(liste.len());
    for (i, v) in liste.iter().enumerate() {
        let ctx = format!("{C}, voix {}", i + 1);
        let o = objet(v, &ctx)?;
        inconnus(o, &["fournisseur", "voix", "modele", "pourquoi"], &ctx)?;
        let proposee = VoixProposee {
            fournisseur: texte_requis(o, "fournisseur", &ctx, LONGUEUR_MAX)?,
            voix: texte_requis(o, "voix", &ctx, LONGUEUR_MAX)?,
            modele: texte_optionnel(o, "modele", &ctx, LONGUEUR_MAX)?,
            pourquoi: texte_optionnel(o, "pourquoi", &ctx, LONGUEUR_NOTE_MAX)?,
        };
        let doublon = voix.iter().any(|x| {
            x.fournisseur.eq_ignore_ascii_case(&proposee.fournisseur)
                && x.voix.eq_ignore_ascii_case(&proposee.voix)
                && x.modele == proposee.modele
        });
        if doublon {
            return Err(format!(
                "{ctx} : « {} » ({}) est déjà dans la liste.",
                proposee.voix, proposee.fournisseur
            ));
        }
        voix.push(proposee);
    }
    Ok(PropositionVoix {
        voix,
        texte_essai: texte_optionnel(obj, "texte_essai", C, TEXTE_ESSAI_MAX)?,
    })
}

// --- Textes de réponse, pour l'app -------------------------------------------------------------

/// La personne a vu le prix et préfère ne pas payer.
pub fn texte_refus(montant: Montant, detail: &str) -> String {
    format!(
        "La personne a vu le prix ({}, {detail}) et a préféré ne pas payer : rien n'a été généré ni \
         dépensé. Propose la voie gratuite (composer en local, voix gratuite, image tirée de ses \
         sources) sans insister, et ne redemande pas cette génération.",
        montant.texte()
    )
}

/// La clé du fournisseur manque et la personne a choisi « faire sans ».
pub fn texte_faire_sans() -> String {
    "Aucune clé n'est enregistrée pour ce fournisseur et la personne a choisi de faire sans : rien n'a \
     été généré ni dépensé. Passe à la voie gratuite sans insister, et ne redemande pas de clé."
        .to_string()
}

/// Le plafond du projet ou du mois est atteint (`message` vient du contrôle du budget).
pub fn texte_bloque(message: &str) -> String {
    format!(
        "Génération bloquée : {} Rien n'a été dépensé. Seule la personne peut relever le plafond : ne \
         contourne pas, propose la voie gratuite ou dis-lui qu'elle peut le relever dans les réglages.",
        message.trim()
    )
}

/// La génération a réussi : le fichier est rangé dans le projet.
/// `son` : `Some` pour une vidéo (avec ou sans le son du modèle), `None` sinon.
pub fn texte_reussite(chemin: &str, montant: Montant, modele: &str, son: Option<bool>) -> String {
    let prix = if montant == Montant::ZERO {
        "gratuit".to_string()
    } else {
        format!("{} dépensés", montant.texte())
    };
    let son = match son {
        Some(true) => ", avec son",
        Some(false) => ", sans son",
        None => "",
    };
    format!(
        "Génération terminée avec {modele} ({prix}{son}). Le fichier est dans le projet : {chemin}. \
         Utilise ce chemin dans la composition."
    )
}

/// La personne a arrêté la génération en cours.
pub fn texte_annulee() -> String {
    "La personne a arrêté la génération : aucun fichier n'a été ajouté au projet. Ne la relance pas ; \
     demande-lui ce qu'elle préfère, ou propose la voie gratuite."
        .to_string()
}

/// La génération a échoué côté fournisseur.
pub fn texte_echec(message: &str) -> String {
    format!(
        "La génération a échoué : {} Aucun fichier n'a été ajouté. Dis-le à la personne et propose la \
         voie gratuite ; ne relance pas de génération payante sans son accord.",
        message.trim()
    )
}

/// Ce qu'un lot d'images a donné, pour la réponse à l'agent. Les rangs sont ceux de la liste de l'agent,
/// à partir de 1.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct BilanLot {
    /// Rang et chemin (relatif au projet) de chaque image obtenue.
    pub obtenues: Vec<(usize, String)>,
    /// Images que la personne a décochées.
    pub decochees: Vec<usize>,
    /// Rang et raison de chaque échec.
    pub echouees: Vec<(usize, String)>,
    /// Images gardées mais pas lancées parce que la personne a arrêté.
    pub non_lancees: Vec<usize>,
    /// La personne a arrêté le lot.
    pub arrete: bool,
    /// Nombre d'images de la demande.
    pub total: usize,
    /// Ce qui a été compté.
    pub depense: Montant,
    /// « Modèle (Fournisseur) ».
    pub modele: String,
}

fn rangs(r: &[usize]) -> String {
    r.iter()
        .map(usize::to_string)
        .collect::<Vec<_>>()
        .join(", ")
}

/// La réponse de `generer_lot` quand au moins une image a été tentée.
pub fn texte_lot(b: &BilanLot) -> String {
    let prix = if b.depense == Montant::ZERO {
        "gratuit".to_string()
    } else {
        format!("{} dépensés", b.depense.texte())
    };
    let mut t = format!(
        "Storyboard : {} image(s) sur {} générée(s) avec {} ({prix}).",
        b.obtenues.len(),
        b.total,
        b.modele
    );
    if !b.obtenues.is_empty() {
        t.push_str(" Fichiers :");
        for (rang, chemin) in &b.obtenues {
            t.push_str(&format!(" image {rang} : {chemin} ;"));
        }
        t.pop();
        t.push('.');
    }
    if !b.decochees.is_empty() {
        t.push_str(&format!(
            " La personne a décoché les images {} : elle ne les veut pas, ne les génère pas à sa place.",
            rangs(&b.decochees)
        ));
    }
    for (rang, message) in &b.echouees {
        let raison = message.trim().trim_end_matches('.');
        t.push_str(&format!(" L'image {rang} a échoué : {raison}."));
    }
    if b.arrete {
        t.push_str(" La personne a arrêté le lot");
        if b.non_lancees.is_empty() {
            t.push('.');
        } else {
            t.push_str(&format!(
                " : les images {} n'ont ni été générées ni payées. Ne les relance pas ; demande-lui ce qu'elle préfère.",
                rangs(&b.non_lancees)
            ));
        }
    }
    if !b.obtenues.is_empty() {
        t.push_str(" Utilise ces chemins dans la composition.");
    }
    if !b.echouees.is_empty() {
        t.push_str(
            " Dis-lui ce qui a échoué et propose la voie gratuite ; ne relance pas de génération payante sans son accord.",
        );
    }
    t
}

/// La personne a décoché toutes les images : rien n'est généré.
pub fn texte_lot_vide() -> String {
    "La personne a décoché toutes les images du storyboard : rien n'a été généré ni dépensé. Propose la \
     voie gratuite (images tirées de ses sources, composition locale) sans insister, et ne redemande pas \
     ce lot."
        .to_string()
}

/// La personne a choisi une voix.
pub fn texte_voix_choisie(
    nom_fournisseur: &str,
    fournisseur: &str,
    voix: &str,
    modele: Option<&str>,
) -> String {
    let modele_txt = modele.map(|m| format!(", modèle {m}")).unwrap_or_default();
    let appel = modele
        .map(|m| format!(", modele « {m} »"))
        .unwrap_or_default();
    format!(
        "La personne a choisi la voix « {voix} » ({nom_fournisseur}{modele_txt}). Rien n'a été généré. \
         Pour la voix off, appelle « generer » avec usage « voix », fournisseur « {fournisseur} », \
         voix « {voix} »{appel} : la carte de coût montrera le prix."
    )
}

/// La personne ne retient aucune des voix proposées.
pub fn texte_autres_voix() -> String {
    "La personne ne retient aucune de ces voix et demande d'autres propositions : rappelle « voix_proposer » \
     avec d'autres voix (pas celles-ci), éventuellement un autre ton ou un autre fournisseur, dont une \
     voix gratuite s'il y en a."
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::outils::AppelOutil;

    fn valide() -> Value {
        json!({
            "usage": "video",
            "texte": "Un phare sous la tempête, plan large.",
            "fournisseur": "fal",
            "modele": "veo-3",
            "duree_s": 8,
            "son": true,
            "format": "9:16",
            "images": ["sources/phare.png", "sources/phare.png", "refs/mer.jpg"],
            "nom": "phare_tempete-01",
            "raison": "Plan d'ouverture."
        })
    }

    fn erreur(args: Value) -> String {
        AppelOutil::decoder(GENERER, &args).unwrap_err()
    }

    #[test]
    fn definitions_presentes() {
        let d = definitions();
        let noms: Vec<_> = d.iter().map(|o| o["name"].as_str().unwrap()).collect();
        assert_eq!(
            noms,
            [FOURNISSEURS_LIRE, GENERER, GENERER_LOT, VOIX_PROPOSER]
        );
        assert_eq!(d[1]["inputSchema"]["required"], json!(["usage", "texte"]));
        assert_eq!(
            d[0]["inputSchema"]["properties"]["usage"]["enum"],
            json!(USAGES)
        );
    }

    #[test]
    fn fournisseurs_lire_usage_facultatif() {
        for vide in [Value::Null, json!({}), json!({"usage": null})] {
            let a = AppelOutil::decoder(FOURNISSEURS_LIRE, &vide).unwrap();
            assert_eq!(a, AppelOutil::FournisseursLire(None));
            assert_eq!(a.nom(), FOURNISSEURS_LIRE);
            assert_eq!(a.arguments(), json!({}));
        }
        let a = AppelOutil::decoder(FOURNISSEURS_LIRE, &json!({"usage": "voix"})).unwrap();
        assert_eq!(a, AppelOutil::FournisseursLire(Some(UsageGeneration::Voix)));
        assert_eq!(a.arguments(), json!({"usage": "voix"}));
        assert_eq!(AppelOutil::decoder(a.nom(), &a.arguments()).unwrap(), a);
        assert!(
            AppelOutil::decoder(FOURNISSEURS_LIRE, &json!({"usage": "transcription"})).is_err()
        );
        assert!(AppelOutil::decoder(FOURNISSEURS_LIRE, &json!({"x": 1})).is_err());
    }

    #[test]
    fn generer_valide_et_aller_retour() {
        let a = AppelOutil::decoder(GENERER, &valide()).unwrap();
        let AppelOutil::Generer(d) = &a else {
            panic!("mauvais outil")
        };
        assert_eq!(d.usage, UsageGeneration::Video);
        assert_eq!(d.duree_s, Some(8.0));
        assert_eq!(d.son, Some(true));
        assert_eq!(d.format, Some(Format::Vertical));
        assert_eq!(d.images, ["sources/phare.png", "refs/mer.jpg"]);
        assert_eq!(d.nom.as_deref(), Some("phare_tempete-01"));
        assert_eq!(a.nom(), GENERER);
        assert_eq!(AppelOutil::decoder(a.nom(), &a.arguments()).unwrap(), a);
    }

    #[test]
    fn generer_defauts() {
        let a =
            AppelOutil::decoder(GENERER, &json!({"usage": "voix", "texte": " Bonjour. "})).unwrap();
        let AppelOutil::Generer(d) = &a else {
            panic!("mauvais outil")
        };
        assert_eq!(d.texte, "Bonjour.");
        assert!(d.fournisseur.is_none() && d.modele.is_none() && d.duree_s.is_none());
        assert!(d.format.is_none() && d.voix.is_none() && d.nom.is_none() && d.raison.is_none());
        assert!(d.images.is_empty());
        assert_eq!(a.arguments(), json!({"usage": "voix", "texte": "Bonjour."}));
        assert_eq!(AppelOutil::decoder(a.nom(), &a.arguments()).unwrap(), a);
        let v = AppelOutil::decoder(
            GENERER,
            &json!({"usage": "voix", "texte": "t", "voix": "Ash"}),
        )
        .unwrap();
        assert_eq!(AppelOutil::decoder(v.nom(), &v.arguments()).unwrap(), v);
    }

    #[test]
    fn generer_champs_inconnus_et_obligatoires() {
        let mut a = valide();
        a["cle"] = json!("sk-123");
        assert!(erreur(a).contains("champ inconnu « cle »"));
        assert!(erreur(json!({"texte": "t"})).contains("« usage » est obligatoire"));
        assert!(erreur(json!({"usage": "image"})).contains("« texte » est obligatoire"));
        assert!(erreur(json!({"usage": "image", "texte": "  "})).contains("vide"));
        assert!(erreur(json!([1])).contains("objet JSON"));
    }

    #[test]
    fn generer_usage_invalide() {
        for u in [json!("audio"), json!("transcription"), json!(3), json!("")] {
            let e = erreur(json!({"usage": u, "texte": "t"}));
            assert!(e.contains("video, image, voix"), "{e}");
        }
    }

    #[test]
    fn generer_texte_trop_long() {
        let ok = "x".repeat(TEXTE_GENERER_MAX);
        assert!(AppelOutil::decoder(GENERER, &json!({"usage": "image", "texte": ok})).is_ok());
        let trop = "x".repeat(TEXTE_GENERER_MAX + 1);
        assert!(erreur(json!({"usage": "image", "texte": trop})).contains("dépasse"));
    }

    #[test]
    fn generer_duree_hors_bornes() {
        for d in [json!(0), json!(-1), json!(60.5), json!("8"), json!(1e9)] {
            let mut a = valide();
            a["duree_s"] = d;
            assert!(erreur(a).contains("duree_s"));
        }
        let mut a = valide();
        a["duree_s"] = json!(60);
        assert!(AppelOutil::decoder(GENERER, &a).is_ok());
        a["duree_s"] = json!(0.5);
        assert!(AppelOutil::decoder(GENERER, &a).is_ok());
    }

    #[test]
    fn generer_format_inconnu() {
        for f in [json!("2:1"), json!(""), json!(1)] {
            let mut a = valide();
            a["format"] = f;
            assert!(erreur(a).contains("16:9, 9:16, 1:1, 4:5"));
        }
        for f in FORMATS {
            let mut a = valide();
            a["format"] = json!(f);
            assert!(AppelOutil::decoder(GENERER, &a).is_ok(), "{f}");
        }
    }

    #[test]
    fn generer_chemins_images() {
        for chemin in [
            "../x.png",
            "a/../../b.png",
            "/etc/passwd",
            "a\\b.png",
            "C:/x.png",
            "./a.png",
            "a//b.png",
            "dossier/",
        ] {
            let mut a = valide();
            a["images"] = json!([chemin]);
            assert!(erreur(a).contains("chemin relatif"), "{chemin}");
        }
        let mut a = valide();
        a["images"] = json!([3]);
        assert!(erreur(a).contains("image 1"));
        let mut a = valide();
        a["images"] = json!("sources/a.png");
        assert!(erreur(a).contains("liste"));
    }

    #[test]
    fn generer_trop_d_images() {
        let mut a = valide();
        a["images"] = json!(vec!["a.png"; IMAGES_REFERENCE_MAX + 1]);
        assert!(erreur(a).contains("trop"));
        let mut a = valide();
        a["images"] = json!(["a.png", "b.png", "c.png", "d.png"]);
        assert!(AppelOutil::decoder(GENERER, &a).is_ok());
    }

    #[test]
    fn generer_nom_de_fichier_non_portable() {
        for n in [
            "a/b", "a\\b", "a.mp4", "a b", "a:b", "a?b", "CON", "nul", "COM1", "lpt9", "..", "a*",
        ] {
            let mut a = valide();
            a["nom"] = json!(n);
            assert!(erreur(a).contains("portable"), "{n}");
        }
        for n in ["phare", "Été_01", "com0", "console", "a-b"] {
            let mut a = valide();
            a["nom"] = json!(n);
            assert!(AppelOutil::decoder(GENERER, &a).is_ok(), "{n}");
        }
        let mut a = valide();
        a["nom"] = json!("x".repeat(NOM_FICHIER_MAX + 1));
        assert!(erreur(a).contains("dépasse"));
    }

    #[test]
    fn generer_arguments_hors_usage() {
        let mut a = valide();
        a["usage"] = json!("image");
        assert!(erreur(a).contains("« duree_s » ne sert que pour une vidéo"));
        let mut a = valide();
        a["voix"] = json!("Ash");
        assert!(erreur(a).contains("« voix » ne sert que pour une voix"));
        for usage in ["image", "voix"] {
            let a = json!({"usage": usage, "texte": "t", "son": true});
            assert!(erreur(a).contains("« son » ne sert que pour une vidéo"));
        }
        let a = json!({"usage": "video", "texte": "t", "son": "oui"});
        assert!(erreur(a).contains("« son » doit être un booléen"));
        let a = json!({"usage": "voix", "texte": "t", "format": "16:9"});
        assert!(erreur(a).contains("« format »"));
        let a = json!({"usage": "voix", "texte": "t", "images": ["a.png"]});
        assert!(erreur(a).contains("« images »"));
    }

    #[test]
    fn textes_de_reponse() {
        let prix = Montant::depuis_dollars(0.64);
        let t = texte_refus(prix, "8 s × 0,08 $/s");
        assert!(t.contains("0,64 $") && t.contains("8 s × 0,08 $/s"));
        assert!(t.contains("préféré ne pas payer") && t.contains("voie gratuite"));
        assert!(t.contains("sans insister"));
        let t = texte_faire_sans();
        assert!(
            t.contains("faire sans") && t.contains("voie gratuite") && t.contains("sans insister")
        );
        let t = texte_bloque("le plafond du mois (20 $) est atteint. ");
        assert!(t.starts_with("Génération bloquée : le plafond du mois (20 $) est atteint."));
        assert!(t.contains("Seule la personne peut relever le plafond"));
        let t = texte_reussite("sources/genere/phare.mp4", prix, "veo-3", Some(true));
        assert!(t.contains("avec son"), "{t}");
        let t = texte_reussite("sources/genere/phare.mp4", prix, "veo-3", Some(false));
        assert!(t.contains("sans son"), "{t}");
        assert!(
            t.contains("sources/genere/phare.mp4") && t.contains("0,64 $") && t.contains("veo-3")
        );
        assert!(
            texte_reussite("sources/genere/a.wav", Montant::ZERO, "gemini-tts", None)
                .contains("gratuit")
        );
        let t = texte_annulee();
        assert!(t.contains("arrêté") && t.contains("Ne la relance pas"));
        assert!(texte_echec("fournisseur indisponible.").contains("voie gratuite"));
    }
    // --- generer_lot et voix_proposer ---------------------------------------------------------------

    fn lot_valide() -> Value {
        json!({
            "images": [
                {"texte": "Scène 1 : le phare à l'aube.", "nom": "phare"},
                {"texte": "Scène 2 : la mer.", "images": ["sources/mer.png", "sources/mer.png"]},
                {"texte": "Scène 3 : le port."}
            ],
            "format": "16:9",
            "fournisseur": "fal",
            "modele": "flux",
            "raison": "Storyboard du script."
        })
    }

    fn erreur_lot(args: Value) -> String {
        AppelOutil::decoder(GENERER_LOT, &args).unwrap_err()
    }

    #[test]
    fn lot_valide_et_aller_retour() {
        let a = AppelOutil::decoder(GENERER_LOT, &lot_valide()).unwrap();
        let AppelOutil::GenererLot(l) = &a else {
            panic!("mauvais outil")
        };
        assert_eq!(l.images.len(), 3);
        assert_eq!(l.images[0].nom.as_deref(), Some("phare"));
        assert_eq!(l.images[1].images, ["sources/mer.png"]);
        assert_eq!(l.format, Some(Format::Paysage));
        assert_eq!(a.nom(), GENERER_LOT);
        assert_eq!(AppelOutil::decoder(a.nom(), &a.arguments()).unwrap(), a);
        let d = l.demande(1);
        assert_eq!(d.usage, UsageGeneration::Image);
        assert_eq!(d.texte, "Scène 2 : la mer.");
        assert_eq!(d.fournisseur.as_deref(), Some("fal"));
        assert_eq!(d.format, Some(Format::Paysage));
        assert_eq!(d.images, ["sources/mer.png"]);
        assert_eq!(d.raison.as_deref(), Some("Storyboard du script."));
    }

    #[test]
    fn lot_bornes_et_erreurs() {
        assert!(erreur_lot(json!({})).contains("« images » est obligatoire"));
        assert!(erreur_lot(json!({"images": []})).contains("de 1 à 12"));
        let trop: Vec<Value> = (0..=LOT_MAX)
            .map(|i| json!({"texte": format!("{i}")}))
            .collect();
        assert!(erreur_lot(json!({"images": trop})).contains("de 1 à 12"));
        let juste: Vec<Value> = (0..LOT_MAX)
            .map(|i| json!({"texte": format!("{i}")}))
            .collect();
        assert!(AppelOutil::decoder(GENERER_LOT, &json!({"images": juste})).is_ok());
        assert!(erreur_lot(json!({"images": "a"})).contains("liste"));
        assert!(erreur_lot(json!({"images": [{"nom": "a"}]})).contains("image 1"));
        assert!(erreur_lot(json!({"images": [{"texte": " "}]})).contains("vide"));
        assert!(
            erreur_lot(json!({"images": [{"texte": "a", "duree_s": 3}]})).contains("champ inconnu")
        );
        assert!(
            erreur_lot(json!({"images": [{"texte": "a", "nom": "a.png"}]})).contains("portable")
        );
        assert!(
            erreur_lot(json!({"images": [{"texte": "a", "images": ["../x.png"]}]}))
                .contains("chemin relatif")
        );
        assert!(erreur_lot(json!({"images": [{"texte": "a"}], "format": "2:1"})).contains("16:9"));
        assert!(
            erreur_lot(json!({"images": [{"texte": "a"}], "usage": "image"}))
                .contains("champ inconnu « usage »")
        );
        let doublon = json!({"images": [{"texte": "a", "nom": "x"}, {"texte": "b", "nom": "X"}]});
        assert!(erreur_lot(doublon).contains("déjà pris"));
    }

    fn voix_valide() -> Value {
        json!({
            "voix": [
                {"fournisseur": "gemini", "voix": "Algieba", "pourquoi": "Chaude et posée."},
                {"fournisseur": "gemini", "voix": "Puck", "modele": "gemini-tts"},
                {"fournisseur": "openai", "voix": "Ash"}
            ],
            "texte_essai": "Bienvenue dans cette formation."
        })
    }

    fn erreur_voix(args: Value) -> String {
        AppelOutil::decoder(VOIX_PROPOSER, &args).unwrap_err()
    }

    #[test]
    fn voix_valide_et_aller_retour() {
        let a = AppelOutil::decoder(VOIX_PROPOSER, &voix_valide()).unwrap();
        let AppelOutil::VoixProposer(p) = &a else {
            panic!("mauvais outil")
        };
        assert_eq!(p.voix.len(), 3);
        assert_eq!(p.voix[0].pourquoi.as_deref(), Some("Chaude et posée."));
        assert_eq!(p.voix[1].modele.as_deref(), Some("gemini-tts"));
        assert_eq!(
            p.texte_essai.as_deref(),
            Some("Bienvenue dans cette formation.")
        );
        assert_eq!(a.nom(), VOIX_PROPOSER);
        assert_eq!(AppelOutil::decoder(a.nom(), &a.arguments()).unwrap(), a);
        let seule = json!({"voix": [{"fournisseur": "gemini", "voix": "Algieba"}]});
        let a = AppelOutil::decoder(VOIX_PROPOSER, &seule).unwrap();
        assert_eq!(a.arguments(), seule);
    }

    #[test]
    fn voix_bornes_et_erreurs() {
        assert!(erreur_voix(json!({})).contains("« voix » est obligatoire"));
        assert!(erreur_voix(json!({"voix": []})).contains("de 1 à 5"));
        let six: Vec<Value> = (0..=VOIX_PROPOSEES_MAX)
            .map(|i| json!({"fournisseur": "g", "voix": format!("v{i}")}))
            .collect();
        assert!(erreur_voix(json!({"voix": six})).contains("de 1 à 5"));
        assert!(erreur_voix(json!({"voix": [{"voix": "A"}]}))
            .contains("« fournisseur » est obligatoire"));
        assert!(erreur_voix(json!({"voix": [{"fournisseur": "g"}]}))
            .contains("« voix » est obligatoire"));
        assert!(
            erreur_voix(json!({"voix": [{"fournisseur": "g", "voix": "A", "x": 1}]}))
                .contains("champ inconnu")
        );
        let doublon =
            json!({"voix": [{"fournisseur": "g", "voix": "A"}, {"fournisseur": "G", "voix": "a"}]});
        assert!(erreur_voix(doublon).contains("déjà dans la liste"));
        let long = "x".repeat(TEXTE_ESSAI_MAX + 1);
        let a = json!({"voix": [{"fournisseur": "g", "voix": "A"}], "texte_essai": long});
        assert!(erreur_voix(a).contains("dépasse"));
        let ok = "x".repeat(TEXTE_ESSAI_MAX);
        let a = json!({"voix": [{"fournisseur": "g", "voix": "A"}], "texte_essai": ok});
        assert!(AppelOutil::decoder(VOIX_PROPOSER, &a).is_ok());
    }

    #[test]
    fn textes_lot_et_voix() {
        let b = BilanLot {
            obtenues: vec![
                (1, "sources/genere/storyboard/01.png".into()),
                (3, "sources/genere/storyboard/03.png".into()),
            ],
            decochees: vec![2],
            echouees: vec![(4, "fournisseur indisponible.".into())],
            non_lancees: vec![5],
            arrete: true,
            total: 5,
            depense: Montant::depuis_dollars(0.16),
            modele: "Flux (fal)".into(),
        };
        let t = texte_lot(&b);
        assert!(
            t.contains("2 image(s) sur 5") && t.contains("0,16 $"),
            "{t}"
        );
        assert!(
            t.contains("image 1 : sources/genere/storyboard/01.png"),
            "{t}"
        );
        assert!(t.contains("décoché les images 2"), "{t}");
        assert!(
            t.contains("L'image 4 a échoué : fournisseur indisponible."),
            "{t}"
        );
        assert!(
            t.contains("arrêté le lot") && t.contains("images 5 n'ont ni été générées ni payées"),
            "{t}"
        );
        assert!(texte_lot_vide().contains("décoché toutes"));
        let t = texte_voix_choisie("Gemini", "gemini", "Algieba", Some("Gemini TTS"));
        assert!(
            t.contains("« Algieba »")
                && t.contains("fournisseur « gemini »")
                && t.contains("Rien n'a été généré"),
            "{t}"
        );
        assert!(texte_autres_voix().contains("d'autres voix"));
    }
}
