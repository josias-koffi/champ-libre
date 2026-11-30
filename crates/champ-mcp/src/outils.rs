//! Les outils Champ vus par l'agent : définitions, décodage validé des arguments, réponses en texte.
//!
//! Règle produit rappelée à l'agent dans chaque description : **proposer, jamais imposer**.

use crate::campagne;
use crate::fournisseurs::{self, DemandeGenerer, DemandeLot, PropositionVoix, UsageGeneration};
use crate::marques::{self, DemandeRegle, PropositionMarque};
use crate::templates::{self, DemandeTemplateLire, PropositionTemplate};
use champ_core::projet::Format;
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};

/// Longueur maximale d'un libellé, d'un titre ou d'une question (en caractères).
pub const LONGUEUR_MAX: usize = 200;
/// Longueur maximale d'une note ou d'un détail (en caractères).
pub const LONGUEUR_NOTE_MAX: usize = 1000;
/// Longueur maximale du texte dit en voix off d'une scène.
pub const VOIX_OFF_MAX: usize = 2000;
/// Longueur maximale de la description de ce qu'on voit à l'écran dans une scène.
pub const VISUEL_MAX: usize = 500;
/// Nombre maximal d'étapes d'un plan.
pub const ETAPES_MAX: usize = 30;
/// Nombre minimal d'options d'un choix.
pub const OPTIONS_MIN: usize = 2;
/// Nombre maximal d'options d'un choix.
pub const OPTIONS_MAX: usize = 8;

pub const PROJET_LIRE: &str = "projet_lire";
pub const PROPOSER_PLAN: &str = "proposer_plan";
pub const DEMANDER_CHOIX: &str = "demander_choix";
pub const APERCU_AFFICHER: &str = "apercu_afficher";
pub const RENDRE: &str = "rendre";
pub const TRANSCRIRE: &str = "transcrire";
pub const TRANSCRIPTION_LIRE: &str = "transcription_lire";
pub use crate::campagne::PROPOSER_CAMPAGNE;
pub use crate::fournisseurs::{FOURNISSEURS_LIRE, GENERER, GENERER_LOT, VOIX_PROPOSER};
pub use crate::marques::{MARQUE_LIRE, MARQUE_PROPOSER, REGLE_PROPOSER};
pub use crate::templates::{TEMPLATE_LIRE, TEMPLATE_PROPOSER};

/// Durée d'un essai par défaut, en secondes.
pub const ESSAI_DEFAUT_S: u32 = 10;
/// Durée maximale d'un essai, en secondes.
pub const ESSAI_MAX_S: u32 = 60;
/// Nombre de formats possibles.
const FORMATS_MAX: usize = 4;
const CLIPS_MAX: usize = 50;

fn vrai() -> bool {
    true
}

/// Un plan que la personne relit et coche (données de la carte de plan).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct PropositionPlan {
    pub titre: String,
    pub etapes: Vec<EtapePlan>,
    pub note: Option<String>,
    /// Durée visée du résultat, en secondes (ex. 180 pour un résumé de 3 minutes).
    #[serde(default)]
    #[cfg_attr(feature = "ts", ts(optional = nullable))]
    pub cible_s: Option<u32>,
}

/// Une étape du plan, cochée par défaut.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct EtapePlan {
    pub libelle: String,
    pub duree_s: Option<u32>,
    #[serde(default = "vrai")]
    pub cochee: bool,
    /// Timecode de début dans la source, en secondes.
    #[serde(default)]
    #[cfg_attr(feature = "ts", ts(optional = nullable))]
    pub debut_s: Option<f64>,
    /// Chemin relatif de la source dans le dossier du projet (ex. `sources/formation.mp4`).
    #[serde(default)]
    #[cfg_attr(feature = "ts", ts(optional = nullable))]
    pub source: Option<String>,
    /// Pour un script : le texte dit en voix off pendant cette scène.
    #[serde(default)]
    #[cfg_attr(feature = "ts", ts(optional = nullable))]
    pub voix_off: Option<String>,
    /// Pour un script : ce qu'on voit à l'écran pendant cette scène (sert au storyboard).
    #[serde(default)]
    #[cfg_attr(feature = "ts", ts(optional = nullable))]
    pub visuel: Option<String>,
}

/// Une vraie question à la personne (données de la carte de choix).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct DemandeChoix {
    pub question: String,
    pub options: Vec<OptionChoix>,
    /// Propose toujours une sortie « autre chose » (vrai par défaut).
    #[serde(default = "vrai")]
    pub autre_chose: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct OptionChoix {
    pub libelle: String,
    pub detail: Option<String>,
}

/// Réponse de la personne à un plan. Les indices commencent à 0 (ordre des étapes proposées).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct ReponsePlan {
    pub validee: bool,
    pub etapes_gardees: Vec<usize>,
    pub remarque: Option<String>,
    /// Textes retouchés par la personne avant de valider (scènes d'un script).
    #[serde(default)]
    pub retouches: Vec<RetoucheEtape>,
}

/// Le texte d'une scène retouché par la personne. Un champ absent n'a pas été retouché.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct RetoucheEtape {
    /// Indice de l'étape, à partir de 0.
    pub indice: usize,
    #[serde(default)]
    #[cfg_attr(feature = "ts", ts(optional = nullable))]
    pub voix_off: Option<String>,
    #[serde(default)]
    #[cfg_attr(feature = "ts", ts(optional = nullable))]
    pub visuel: Option<String>,
}

/// Réponse de la personne à un choix. `choix` est l'indice (à partir de 0) de l'option retenue ;
/// `autre` porte le texte libre quand elle choisit « autre chose ».
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct ReponseChoix {
    pub choix: Option<usize>,
    pub autre: Option<String>,
}

/// Ce que l'agent demande à l'aperçu (`apercu_afficher`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DemandeApercu {
    /// Recharge la composition depuis le disque (vrai par défaut).
    pub recharger: bool,
    /// Place la tête de lecture à cet instant, en secondes (≥ 0).
    pub temps_s: Option<f64>,
    /// Montre le cadre de ce format.
    pub format: Option<Format>,
}

/// Qualité d'un rendu complet.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum QualiteDemandee {
    /// Taille de la composition.
    #[serde(rename = "1080p")]
    Hd1080,
    /// 4K (16:9, 9:16 et 1:1 seulement).
    #[serde(rename = "4k")]
    Uhd4k,
}

impl QualiteDemandee {
    /// Comme l'agent et la personne la lisent.
    pub fn libelle(self) -> &'static str {
        match self {
            Self::Hd1080 => "1080p",
            Self::Uhd4k => "4K",
        }
    }
}

/// Essai court ou rendu complet.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum GenreDemande {
    /// Les premières secondes, en brouillon. Pas une version.
    Essai { secondes: u32 },
    /// Le film entier : une nouvelle version.
    Complet { qualite: QualiteDemandee },
}

/// Comment livrer les sous-titres d'un rendu complet.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SousTitresDemandes {
    /// Gravés dans la vidéo.
    Incrustes,
    /// Un fichier `.srt` à côté de chaque vidéo.
    Fichier,
    /// Les deux.
    LesDeux,
}

/// Ce que l'agent demande au rendu (`rendre`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DemandeRendre {
    pub genre: GenreDemande,
    /// Formats demandés, sans doublon ; `None` : ceux du projet (l'essai : le format principal seul).
    pub formats: Option<Vec<Format>>,
    /// Note gardée avec la version (rendu complet seulement).
    pub note: Option<String>,
    /// Sous-titres tirés de la transcription (rendu complet seulement).
    #[serde(default)]
    pub sous_titres: Option<SousTitresDemandes>,
    /// Clips à rendre en plus des formats : noms des dossiers de `scenes/clips/` (rendu complet seulement).
    #[serde(default)]
    pub clips: Vec<String>,
    /// Tirer une image de `scenes/image/` (rendu complet seulement).
    #[serde(default)]
    pub image: bool,
    /// Tirer un carrousel de `scenes/carrousel/` (rendu complet seulement).
    #[serde(default)]
    pub carrousel: bool,
}

/// Ce que l'agent demande à `transcrire`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DemandeTranscrire {
    /// Chemin relatif de la source, sous `sources/`.
    pub source: String,
}

/// Forme de la réponse de `transcription_lire`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FormatLecture {
    /// Des lignes « [mm:ss] texte » d'environ 10 à 15 s.
    #[default]
    Lignes,
    /// Les mots horodatés, en JSON.
    Mots,
}

/// Ce que l'agent demande à `transcription_lire`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DemandeLecture {
    /// Chemin relatif de la source, sous `sources/`.
    pub source: String,
    /// Début de la plage, en secondes (0 par défaut).
    pub debut_s: Option<f64>,
    /// Fin de la plage, en secondes (la fin de la source par défaut).
    pub fin_s: Option<f64>,
    pub format: FormatLecture,
}

/// Un appel d'outil décodé et validé.
#[derive(Debug, Clone, PartialEq)]
pub enum AppelOutil {
    ProjetLire,
    ProposerPlan(PropositionPlan),
    DemanderChoix(DemandeChoix),
    ApercuAfficher(DemandeApercu),
    Rendre(DemandeRendre),
    Transcrire(DemandeTranscrire),
    TranscriptionLire(DemandeLecture),
    MarqueLire,
    MarqueProposer(PropositionMarque),
    RegleProposer(DemandeRegle),
    TemplateLire(DemandeTemplateLire),
    TemplateProposer(PropositionTemplate),
    /// Usage demandé, ou `None` pour tous.
    FournisseursLire(Option<UsageGeneration>),
    Generer(DemandeGenerer),
    GenererLot(DemandeLot),
    VoixProposer(PropositionVoix),
    ProposerCampagne(campagne::PropositionCampagne),
}

/// Définition d'un outil telle que la liste MCP la donne (`tools/list`).
pub fn definitions() -> Vec<Value> {
    vec![
        json!({
            "name": PROJET_LIRE,
            "description": "Lit les formats, l'autonomie et les fichiers du projet ouvert. \
                À appeler pour te repérer avant de proposer quoi que ce soit. \
                Règle du produit : tu proposes, tu n'imposes jamais ; la personne décide.",
            "inputSchema": {"type": "object", "properties": {}, "additionalProperties": false}
        }),
        json!({
            "name": PROPOSER_PLAN,
            "description": "À appeler avant tout travail long : montre à la personne un plan, \
                elle coche ce qu'elle garde, puis rend sa réponse (plan validé ou refusé, étapes gardées, remarque). \
                Attend la personne sans limite de temps. Règle du produit : tu proposes, tu n'imposes jamais ; \
                si elle refuse, propose autre chose au lieu d'insister. \
                Pour un résumé de vidéo, remplis « cible_s » (durée visée) et, pour chaque étape, \
                « duree_s » (durée), « debut_s » (timecode dans la source) et « source » (chemin relatif de la source). \
                Pour un script, mets le texte dit dans voix_off et ce qu'on voit dans visuel, une étape par scène ; \
                la durée estimée de chaque scène dans duree_s. La personne peut retoucher ces textes : \
                sa réponse les rend, et le plan validé est écrit dans plan.md.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "titre": {"type": "string", "maxLength": LONGUEUR_MAX, "description": "Titre court du plan."},
                    "etapes": {
                        "type": "array", "minItems": 1, "maxItems": ETAPES_MAX,
                        "description": "Les étapes, dans l'ordre. Chacune est cochée par défaut.",
                        "items": {
                            "type": "object",
                            "properties": {
                                "libelle": {"type": "string", "maxLength": LONGUEUR_MAX},
                                "duree_s": {"type": "integer", "minimum": 0, "description": "Durée estimée, en secondes."},
                                "cochee": {"type": "boolean", "default": true},
                                "debut_s": {"type": "number", "minimum": 0, "description": "Timecode de début du passage dans la source, en secondes (ex. 724 pour 12:04). À remplir pour un résumé de vidéo."},
                                "source": {"type": "string", "maxLength": LONGUEUR_MAX, "description": "Chemin relatif de la source du passage, ex. « sources/formation.mp4 ». À remplir pour un résumé de vidéo."},
                                "voix_off": {"type": "string", "maxLength": VOIX_OFF_MAX, "description": "Script : le texte dit en voix off pendant cette scène."},
                                "visuel": {"type": "string", "maxLength": VISUEL_MAX, "description": "Script : ce qu'on voit à l'écran pendant cette scène (pour le storyboard)."}
                            },
                            "required": ["libelle"],
                            "additionalProperties": false
                        }
                    },
                    "note": {"type": "string", "maxLength": LONGUEUR_NOTE_MAX, "description": "Précision facultative sous le plan."},
                    "cible_s": {"type": "integer", "minimum": 1, "description": "Durée visée du résultat, en secondes (ex. 180 pour 3 minutes). À remplir pour un résumé de vidéo : la carte affiche le total des étapes gardées face à cette cible."}
                },
                "required": ["titre", "etapes"],
                "additionalProperties": false
            }
        }),
        json!({
            "name": DEMANDER_CHOIX,
            "description": "Pour un vrai choix (template ou mise en page libre, format…) : \
                montre des options à la personne et attend sa réponse. Il y a toujours une sortie « autre chose ». \
                Règle du produit : tu proposes, tu n'imposes jamais un template ou un bloc.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "question": {"type": "string", "maxLength": LONGUEUR_MAX},
                    "options": {
                        "type": "array", "minItems": OPTIONS_MIN, "maxItems": OPTIONS_MAX,
                        "items": {
                            "type": "object",
                            "properties": {
                                "libelle": {"type": "string", "maxLength": LONGUEUR_MAX},
                                "detail": {"type": "string", "maxLength": LONGUEUR_NOTE_MAX}
                            },
                            "required": ["libelle"],
                            "additionalProperties": false
                        }
                    },
                    "autre_chose": {"type": "boolean", "default": true, "description": "Garde la sortie « autre chose »."}
                },
                "required": ["question", "options"],
                "additionalProperties": false
            }
        }),
        json!({
            "name": APERCU_AFFICHER,
            "description": "À appeler après chaque changement de la composition : l'aperçu de la personne \
                se recharge, la tête de lecture se place où tu veux et le cadre du format demandé s'affiche. \
                Réponds-lui ensuite en lui disant ce qu'elle voit. Rend tout de suite. \
                Erreur si le format demandé n'a pas de composition (scenes/<format>/index.html).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "recharger": {"type": "boolean", "default": true, "description": "Recharge la composition depuis le disque."},
                    "temps_s": {"type": "number", "minimum": 0, "description": "Place la tête de lecture à cet instant, en secondes."},
                    "format": {"type": "string", "enum": FORMATS, "description": "Montre le cadre de ce format."}
                },
                "additionalProperties": false
            }
        }),
        json!({
            "name": RENDRE,
            "description": "Fait un rendu MP4 sur l'ordinateur de la personne, puis rend le résultat quand il est fini \
                (ça peut durer plusieurs minutes : attends). `essai` : les premières secondes en brouillon, \
                gratuit, lancé sans demander, à faire avant tout rendu complet ; ce n'est pas une version. \
                `complet` : le film entier, une nouvelle version dans rendus/ ; selon son niveau d'autonomie, \
                la personne peut être consultée d'abord, et si elle préfère attendre, ne relance pas. \
                Si le projet a une marque, relis ses règles actives (marque_lire) avant un rendu et vérifie-les ; \
                Champ contrôle aussi les couleurs et les polices, et peut signaler des écarts. \
                Rendu complet seulement : `image` tire un PNG de scenes/image/index.html (capturé à 0,5 s) et \
                `carrousel` un PNG par diapositive de scenes/carrousel/index.html. Ces compositions sont en \
                1:1 (1080×1080) ou 4:5 (1080×1350) ; un carrousel dure une seconde par diapositive (20 au plus) \
                et l'état posé de chaque diapositive doit être atteint vers le milieu de sa seconde. \
                Pour une campagne, un seul rendu complet : `formats` plus `image` / `carrousel` ; sans `formats`, \
                `image` et/ou `carrousel` suffisent pour ne rendre que ces pièces. \
                Règle du produit : tu proposes, tu n'imposes jamais.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "genre": {"type": "string", "enum": ["essai", "complet"]},
                    "formats": {
                        "type": "array", "minItems": 1, "maxItems": FORMATS_MAX, "uniqueItems": true,
                        "items": {"type": "string", "enum": FORMATS},
                        "description": "Formats à rendre. Par défaut : ceux de projet.json (essai : le format principal seul)."
                    },
                    "secondes": {
                        "type": "integer", "minimum": 1, "maximum": ESSAI_MAX_S, "default": ESSAI_DEFAUT_S,
                        "description": "Durée de l'essai. Essai seulement."
                    },
                    "qualite": {"type": "string", "enum": ["1080p", "4k"], "default": "1080p", "description": "Rendu complet seulement."},
                    "note": {"type": "string", "maxLength": LONGUEUR_NOTE_MAX, "description": "Gardée avec la version. Rendu complet seulement."},
                    "sous_titres": {
                        "type": "string", "enum": ["incrustes", "fichier", "les_deux"],
                        "description": "Sous-titres tirés de la transcription corrigée : gravés dans la vidéo, en fichier .srt, ou les deux. Rendu complet seulement ; à proposer, pas à imposer."
                    },
                    "clips": {
                        "type": "array", "maxItems": CLIPS_MAX, "uniqueItems": true,
                        "items": {"type": "string", "maxLength": 100},
                        "description": "Noms des clips à rendre en plus des formats : dossiers de scenes/clips/<nom>/ (chacun avec son index.html). Rendu complet seulement."
                    },
                    "image": {"type": "boolean", "description": "Tirer une image PNG de scenes/image/. Rendu complet seulement."},
                    "carrousel": {"type": "boolean", "description": "Tirer un carrousel (un PNG par diapositive) de scenes/carrousel/. Rendu complet seulement."}
                },
                "required": ["genre"],
                "additionalProperties": false
            }
        }),
        json!({
            "name": TRANSCRIRE,
            "description": "Demande la transcription d'une vidéo ou d'un son déposé dans sources/, \
                puis attend qu'elle soit finie. D'habitude elle est déjà lancée toute seule au dépôt : \
                appelle d'abord transcription_lire, et ne te sers de cet outil que si elle manque ou \
                si elle n'est pas finie. Rend un court résumé (durée, langue, nombre de mots). \
                Tout se passe sur l'ordinateur de la personne, sans fournisseur ni coût.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "source": {"type": "string", "maxLength": LONGUEUR_MAX, "description": "Chemin relatif de la source, sous sources/ (ex. « sources/formation.mp4 »)."}
                },
                "required": ["source"],
                "additionalProperties": false
            }
        }),
        json!({
            "name": TRANSCRIPTION_LIRE,
            "description": "Lit la transcription d'une source, par plage de temps. Par défaut (format « lignes »), \
                rend des lignes « [mm:ss] texte » d'environ 10 à 15 secondes. Le format « mots » rend les mots \
                horodatés en JSON (pour caler une coupe au mot près). Chaque appel est limité à 20 minutes \
                ou 6000 mots : pour une longue source, pagine avec debut_s et fin_s ; la réponse finit par \
                « Suite : rappelle avec debut_s = … » quand il reste du texte. Lis par morceaux plutôt que \
                tout d'un coup.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "source": {"type": "string", "maxLength": LONGUEUR_MAX, "description": "Chemin relatif de la source, sous sources/ (ex. « sources/formation.mp4 »)."},
                    "debut_s": {"type": "number", "minimum": 0, "description": "Début de la plage, en secondes. 0 par défaut."},
                    "fin_s": {"type": "number", "minimum": 0, "description": "Fin de la plage, en secondes. Par défaut : la fin de la source, dans la limite de 20 minutes."},
                    "format": {"type": "string", "enum": ["lignes", "mots"], "default": "lignes"}
                },
                "required": ["source"],
                "additionalProperties": false
            }
        }),
    ]
    .into_iter()
    .chain(marques::definitions())
    .chain(templates::definitions())
    .chain(fournisseurs::definitions())
    .chain(campagne::definitions())
    .collect()
}

const FORMATS: [&str; 4] = ["16:9", "9:16", "1:1", "4:5"];

fn noms() -> String {
    [
        PROJET_LIRE,
        PROPOSER_PLAN,
        DEMANDER_CHOIX,
        APERCU_AFFICHER,
        RENDRE,
        TRANSCRIRE,
        TRANSCRIPTION_LIRE,
        MARQUE_LIRE,
        MARQUE_PROPOSER,
        REGLE_PROPOSER,
        TEMPLATE_LIRE,
        TEMPLATE_PROPOSER,
        FOURNISSEURS_LIRE,
        GENERER,
        GENERER_LOT,
        VOIX_PROPOSER,
        PROPOSER_CAMPAGNE,
    ]
    .join(", ")
}

impl AppelOutil {
    /// Nom de l'outil appelé.
    pub fn nom(&self) -> &'static str {
        match self {
            Self::ProjetLire => PROJET_LIRE,
            Self::ProposerPlan(_) => PROPOSER_PLAN,
            Self::DemanderChoix(_) => DEMANDER_CHOIX,
            Self::ApercuAfficher(_) => APERCU_AFFICHER,
            Self::Rendre(_) => RENDRE,
            Self::Transcrire(_) => TRANSCRIRE,
            Self::TranscriptionLire(_) => TRANSCRIPTION_LIRE,
            Self::MarqueLire => MARQUE_LIRE,
            Self::MarqueProposer(_) => MARQUE_PROPOSER,
            Self::RegleProposer(_) => REGLE_PROPOSER,
            Self::TemplateLire(_) => TEMPLATE_LIRE,
            Self::TemplateProposer(_) => TEMPLATE_PROPOSER,
            Self::FournisseursLire(_) => FOURNISSEURS_LIRE,
            Self::Generer(_) => GENERER,
            Self::GenererLot(_) => GENERER_LOT,
            Self::VoixProposer(_) => VOIX_PROPOSER,
            Self::ProposerCampagne(_) => PROPOSER_CAMPAGNE,
        }
    }

    /// Décode et valide les arguments d'un outil. L'erreur est un message en français qui dit à
    /// l'agent quoi corriger.
    pub fn decoder(nom: &str, arguments: &Value) -> Result<Self, String> {
        match nom {
            PROJET_LIRE => {
                let obj = objet(arguments, PROJET_LIRE)?;
                inconnus(obj, &[], PROJET_LIRE)?;
                Ok(Self::ProjetLire)
            }
            PROPOSER_PLAN => decoder_plan(arguments).map(Self::ProposerPlan),
            DEMANDER_CHOIX => decoder_choix(arguments).map(Self::DemanderChoix),
            APERCU_AFFICHER => decoder_apercu(arguments).map(Self::ApercuAfficher),
            RENDRE => decoder_rendre(arguments).map(Self::Rendre),
            TRANSCRIRE => decoder_transcrire(arguments).map(Self::Transcrire),
            TRANSCRIPTION_LIRE => decoder_lecture(arguments).map(Self::TranscriptionLire),
            MARQUE_LIRE => {
                let obj = objet(arguments, MARQUE_LIRE)?;
                inconnus(obj, &[], MARQUE_LIRE)?;
                Ok(Self::MarqueLire)
            }
            MARQUE_PROPOSER => marques::decoder_marque(arguments).map(Self::MarqueProposer),
            REGLE_PROPOSER => marques::decoder_regle(arguments).map(Self::RegleProposer),
            TEMPLATE_LIRE => templates::decoder_lire(arguments).map(Self::TemplateLire),
            TEMPLATE_PROPOSER => templates::decoder_proposer(arguments).map(Self::TemplateProposer),
            FOURNISSEURS_LIRE => fournisseurs::decoder_lire(arguments).map(Self::FournisseursLire),
            GENERER => fournisseurs::decoder_generer(arguments).map(Self::Generer),
            GENERER_LOT => fournisseurs::decoder_lot(arguments).map(Self::GenererLot),
            VOIX_PROPOSER => fournisseurs::decoder_voix(arguments).map(Self::VoixProposer),
            PROPOSER_CAMPAGNE => campagne::decoder(arguments).map(Self::ProposerCampagne),
            autre => Err(format!(
                "Outil inconnu : « {autre} ». Outils disponibles : {}.",
                noms()
            )),
        }
    }

    /// Les arguments à envoyer au cœur pour cet appel (inverse de [`AppelOutil::decoder`]).
    pub fn arguments(&self) -> Value {
        match self {
            Self::ProjetLire => json!({}),
            Self::ProposerPlan(p) => serde_json::to_value(p).unwrap_or(Value::Null),
            Self::DemanderChoix(d) => serde_json::to_value(d).unwrap_or(Value::Null),
            Self::ApercuAfficher(a) => serde_json::to_value(a).unwrap_or(Value::Null),
            Self::Rendre(r) => r.arguments(),
            Self::Transcrire(d) => serde_json::to_value(d).unwrap_or(Value::Null),
            Self::TranscriptionLire(d) => d.arguments(),
            Self::MarqueLire => json!({}),
            Self::MarqueProposer(m) => serde_json::to_value(m).unwrap_or(Value::Null),
            Self::RegleProposer(r) => serde_json::to_value(r).unwrap_or(Value::Null),
            Self::TemplateLire(d) => match &d.template {
                Some(t) => json!({"template": t}),
                None => json!({}),
            },
            Self::TemplateProposer(p) => serde_json::to_value(p).unwrap_or(Value::Null),
            Self::FournisseursLire(None) => json!({}),
            Self::FournisseursLire(Some(u)) => json!({"usage": u}),
            Self::Generer(d) => serde_json::to_value(d).unwrap_or(Value::Null),
            Self::GenererLot(d) => serde_json::to_value(d).unwrap_or(Value::Null),
            Self::VoixProposer(d) => serde_json::to_value(d).unwrap_or(Value::Null),
            Self::ProposerCampagne(d) => serde_json::to_value(d).unwrap_or(Value::Null),
        }
    }
}

pub(crate) fn objet<'a>(v: &'a Value, outil: &str) -> Result<&'a Map<String, Value>, String> {
    // Certains clients n'envoient rien quand il n'y a pas d'arguments.
    static VIDE: std::sync::OnceLock<Map<String, Value>> = std::sync::OnceLock::new();
    match v {
        Value::Object(o) => Ok(o),
        Value::Null => Ok(VIDE.get_or_init(Map::new)),
        _ => Err(format!(
            "Les arguments de « {outil} » doivent être un objet JSON."
        )),
    }
}

pub(crate) fn inconnus(
    obj: &Map<String, Value>,
    permis: &[&str],
    contexte: &str,
) -> Result<(), String> {
    match obj.keys().find(|k| !permis.contains(&k.as_str())) {
        None => Ok(()),
        Some(k) if permis.is_empty() => Err(format!(
            "{contexte} : n'accepte aucun argument, retire « {k} »."
        )),
        Some(k) => Err(format!(
            "{contexte} : champ inconnu « {k} ». Champs permis : {}.",
            permis.join(", ")
        )),
    }
}

pub(crate) fn texte_requis(
    obj: &Map<String, Value>,
    champ: &str,
    contexte: &str,
    max: usize,
) -> Result<String, String> {
    match obj.get(champ) {
        None | Some(Value::Null) => Err(format!(
            "{contexte} : le champ « {champ} » est obligatoire."
        )),
        Some(Value::String(s)) => {
            let s = s.trim();
            if s.is_empty() {
                Err(format!("{contexte} : « {champ} » ne doit pas être vide."))
            } else if s.chars().count() > max {
                Err(format!(
                    "{contexte} : « {champ} » dépasse {max} caractères, raccourcis-le."
                ))
            } else {
                Ok(s.to_string())
            }
        }
        Some(_) => Err(format!("{contexte} : « {champ} » doit être un texte.")),
    }
}

pub(crate) fn texte_optionnel(
    obj: &Map<String, Value>,
    champ: &str,
    contexte: &str,
    max: usize,
) -> Result<Option<String>, String> {
    match obj.get(champ) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) if s.trim().is_empty() => Ok(None),
        Some(Value::String(_)) => texte_requis(obj, champ, contexte, max).map(Some),
        Some(_) => Err(format!("{contexte} : « {champ} » doit être un texte.")),
    }
}

fn booleen(obj: &Map<String, Value>, champ: &str, contexte: &str) -> Result<bool, String> {
    match obj.get(champ) {
        None | Some(Value::Null) => Ok(true),
        Some(Value::Bool(b)) => Ok(*b),
        Some(_) => Err(format!(
            "{contexte} : « {champ} » doit valoir true ou false."
        )),
    }
}

/// Un booléen facultatif : faux s'il est absent.
fn booleen_facultatif(
    obj: &Map<String, Value>,
    champ: &str,
    contexte: &str,
) -> Result<bool, String> {
    match obj.get(champ) {
        None | Some(Value::Null) => Ok(false),
        Some(Value::Bool(b)) => Ok(*b),
        Some(_) => Err(format!(
            "{contexte} : « {champ} » doit valoir true ou false."
        )),
    }
}

/// Un élément de liste : un objet, ou un simple texte pris comme libellé (tolérance pour l'agent).
fn element(v: &Value, contexte: &str) -> Result<Map<String, Value>, String> {
    match v {
        Value::Object(o) => Ok(o.clone()),
        Value::String(s) => Ok(Map::from_iter([(
            "libelle".to_string(),
            Value::String(s.clone()),
        )])),
        _ => Err(format!(
            "{contexte} doit être un objet avec un « libelle »."
        )),
    }
}

fn decoder_plan(arguments: &Value) -> Result<PropositionPlan, String> {
    const C: &str = "proposer_plan";
    let obj = objet(arguments, C)?;
    inconnus(obj, &["titre", "etapes", "note", "cible_s"], C)?;
    let titre = texte_requis(obj, "titre", C, LONGUEUR_MAX)?;
    let liste = match obj.get("etapes") {
        None | Some(Value::Null) => {
            return Err(format!("{C} : le champ « etapes » est obligatoire."))
        }
        Some(Value::Array(a)) => a,
        Some(_) => return Err(format!("{C} : « etapes » doit être une liste.")),
    };
    if liste.is_empty() {
        return Err(format!(
            "{C} : « etapes » ne doit pas être vide, ajoute au moins une étape."
        ));
    }
    if liste.len() > ETAPES_MAX {
        return Err(format!(
            "{C} : {} étapes, c'est trop (au plus {ETAPES_MAX}). Regroupe les étapes proches.",
            liste.len()
        ));
    }
    let mut etapes = Vec::with_capacity(liste.len());
    for (i, v) in liste.iter().enumerate() {
        let ctx = format!("{C}, étape {}", i + 1);
        let o = element(v, &ctx)?;
        inconnus(
            &o,
            &[
                "libelle", "duree_s", "cochee", "debut_s", "source", "voix_off", "visuel",
            ],
            &ctx,
        )?;
        let duree_s =
            match o.get("duree_s") {
                None | Some(Value::Null) => None,
                Some(v) => Some(v.as_u64().and_then(|n| u32::try_from(n).ok()).ok_or_else(
                    || {
                        format!(
                            "{ctx} : « duree_s » doit être un nombre entier de secondes, positif."
                        )
                    },
                )?),
            };
        let debut_s = match o.get("debut_s") {
            None | Some(Value::Null) => None,
            Some(v) => Some(
                v.as_f64()
                    .filter(|n| n.is_finite() && *n >= 0.0)
                    .ok_or_else(|| {
                        format!(
                            "{ctx} : « debut_s » doit être un nombre de secondes, positif ou nul."
                        )
                    })?,
            ),
        };
        etapes.push(EtapePlan {
            libelle: texte_requis(&o, "libelle", &ctx, LONGUEUR_MAX)?,
            duree_s,
            cochee: booleen(&o, "cochee", &ctx)?,
            debut_s,
            source: texte_optionnel(&o, "source", &ctx, LONGUEUR_MAX)?,
            voix_off: texte_optionnel(&o, "voix_off", &ctx, VOIX_OFF_MAX)?,
            visuel: texte_optionnel(&o, "visuel", &ctx, VISUEL_MAX)?,
        });
    }
    let cible_s = match obj.get("cible_s") {
        None | Some(Value::Null) => None,
        Some(v) => Some(
            v.as_u64()
                .and_then(|n| u32::try_from(n).ok())
                .filter(|n| *n > 0)
                .ok_or_else(|| {
                    format!("{C} : « cible_s » doit être un nombre entier de secondes, positif.")
                })?,
        ),
    };
    Ok(PropositionPlan {
        titre,
        etapes,
        note: texte_optionnel(obj, "note", C, LONGUEUR_NOTE_MAX)?,
        cible_s,
    })
}

fn decoder_choix(arguments: &Value) -> Result<DemandeChoix, String> {
    const C: &str = "demander_choix";
    let obj = objet(arguments, C)?;
    inconnus(obj, &["question", "options", "autre_chose"], C)?;
    let question = texte_requis(obj, "question", C, LONGUEUR_MAX)?;
    let liste = match obj.get("options") {
        None | Some(Value::Null) => {
            return Err(format!("{C} : le champ « options » est obligatoire."))
        }
        Some(Value::Array(a)) => a,
        Some(_) => return Err(format!("{C} : « options » doit être une liste.")),
    };
    if !(OPTIONS_MIN..=OPTIONS_MAX).contains(&liste.len()) {
        return Err(format!(
            "{C} : {} option(s) ; il en faut entre {OPTIONS_MIN} et {OPTIONS_MAX}. \
             Pour une simple information, écris-la dans ta réponse plutôt que de poser une question.",
            liste.len()
        ));
    }
    let mut options = Vec::with_capacity(liste.len());
    for (i, v) in liste.iter().enumerate() {
        let ctx = format!("{C}, option {}", i + 1);
        let o = element(v, &ctx)?;
        inconnus(&o, &["libelle", "detail"], &ctx)?;
        options.push(OptionChoix {
            libelle: texte_requis(&o, "libelle", &ctx, LONGUEUR_MAX)?,
            detail: texte_optionnel(&o, "detail", &ctx, LONGUEUR_NOTE_MAX)?,
        });
    }
    Ok(DemandeChoix {
        question,
        options,
        autre_chose: booleen(obj, "autre_chose", C)?,
    })
}

/// Un format écrit comme la personne le lit : `16:9`, `9:16`, `1:1` ou `4:5`.
fn format_de(v: &Value, champ: &str, contexte: &str) -> Result<Format, String> {
    v.as_str()
        .filter(|t| FORMATS.contains(t))
        .and_then(|t| serde_json::from_value(Value::String(t.to_string())).ok())
        .ok_or_else(|| {
            format!(
                "{contexte} : « {champ} » doit être l'un de {}.",
                FORMATS.join(", ")
            )
        })
}

fn decoder_apercu(arguments: &Value) -> Result<DemandeApercu, String> {
    const C: &str = "apercu_afficher";
    let obj = objet(arguments, C)?;
    inconnus(obj, &["recharger", "temps_s", "format"], C)?;
    let temps_s = match obj.get("temps_s") {
        None | Some(Value::Null) => None,
        Some(v) => match v.as_f64() {
            Some(t) if t.is_finite() && t >= 0.0 => Some(t),
            Some(_) => {
                return Err(format!(
                    "{C} : « temps_s » doit être un nombre de secondes, 0 ou plus."
                ))
            }
            None => {
                return Err(format!(
                    "{C} : « temps_s » doit être un nombre de secondes."
                ))
            }
        },
    };
    let format = match obj.get("format") {
        None | Some(Value::Null) => None,
        Some(v) => Some(format_de(v, "format", C)?),
    };
    Ok(DemandeApercu {
        recharger: booleen(obj, "recharger", C)?,
        temps_s,
        format,
    })
}

fn decoder_rendre(arguments: &Value) -> Result<DemandeRendre, String> {
    const C: &str = "rendre";
    let obj = objet(arguments, C)?;
    inconnus(
        obj,
        &[
            "genre",
            "formats",
            "secondes",
            "qualite",
            "note",
            "sous_titres",
            "clips",
            "image",
            "carrousel",
        ],
        C,
    )?;
    let present = |champ: &str| !matches!(obj.get(champ), None | Some(Value::Null));
    let genre = match obj.get("genre") {
        None | Some(Value::Null) => {
            return Err(format!(
                "{C} : le champ « genre » est obligatoire (« essai » ou « complet »)."
            ))
        }
        Some(Value::String(g)) if g == "essai" || g == "complet" => g.as_str(),
        Some(_) => {
            return Err(format!(
                "{C} : « genre » doit être « essai » ou « complet »."
            ))
        }
    };
    let formats = match obj.get("formats") {
        None | Some(Value::Null) => None,
        Some(Value::Array(liste)) => {
            if liste.is_empty() {
                return Err(format!(
                    "{C} : « formats » ne doit pas être vide. Retire-le pour prendre ceux du projet."
                ));
            }
            let mut formats: Vec<Format> = Vec::new();
            for v in liste {
                let f = format_de(v, "formats", C)?;
                if !formats.contains(&f) {
                    formats.push(f);
                }
            }
            Some(formats)
        }
        Some(_) => return Err(format!("{C} : « formats » doit être une liste de formats.")),
    };
    let note = texte_optionnel(obj, "note", C, LONGUEUR_NOTE_MAX)?;
    let genre = if genre == "essai" {
        for champ in [
            "qualite",
            "note",
            "sous_titres",
            "clips",
            "image",
            "carrousel",
        ] {
            if present(champ) {
                return Err(format!(
                    "{C} : « {champ} » ne s'applique qu'au rendu complet. Retire-le de l'essai."
                ));
            }
        }
        let secondes = match obj.get("secondes") {
            None | Some(Value::Null) => ESSAI_DEFAUT_S,
            Some(v) => v
                .as_u64()
                .and_then(|n| u32::try_from(n).ok())
                .filter(|n| (1..=ESSAI_MAX_S).contains(n))
                .ok_or_else(|| {
                    format!("{C} : « secondes » doit être un entier entre 1 et {ESSAI_MAX_S}.")
                })?,
        };
        GenreDemande::Essai { secondes }
    } else {
        if present("secondes") {
            return Err(format!(
                "{C} : « secondes » ne s'applique qu'à l'essai. Retire-le du rendu complet."
            ));
        }
        let qualite = match obj.get("qualite") {
            None | Some(Value::Null) => QualiteDemandee::Hd1080,
            Some(Value::String(q)) if q == "1080p" => QualiteDemandee::Hd1080,
            Some(Value::String(q)) if q == "4k" => QualiteDemandee::Uhd4k,
            Some(_) => return Err(format!("{C} : « qualite » doit être « 1080p » ou « 4k ».")),
        };
        GenreDemande::Complet { qualite }
    };
    let sous_titres = match obj.get("sous_titres") {
        None | Some(Value::Null) => None,
        Some(Value::String(m)) if m == "incrustes" => Some(SousTitresDemandes::Incrustes),
        Some(Value::String(m)) if m == "fichier" => Some(SousTitresDemandes::Fichier),
        Some(Value::String(m)) if m == "les_deux" => Some(SousTitresDemandes::LesDeux),
        Some(_) => {
            return Err(format!(
                "{C} : « sous_titres » doit être « incrustes », « fichier » ou « les_deux »."
            ))
        }
    };
    let clips = match obj.get("clips") {
        None | Some(Value::Null) => Vec::new(),
        Some(Value::Array(liste)) => {
            if liste.len() > CLIPS_MAX {
                return Err(format!("{C} : « clips » : {CLIPS_MAX} clips au plus."));
            }
            let mut clips: Vec<String> = Vec::new();
            for v in liste {
                let nom = v
                    .as_str()
                    .map(str::trim)
                    .filter(|n| !n.is_empty() && n.len() <= 100)
                    .ok_or_else(|| {
                        format!("{C} : « clips » doit être une liste de noms de clips (texte).")
                    })?;
                if !clips.iter().any(|c| c == nom) {
                    clips.push(nom.to_string());
                }
            }
            clips
        }
        Some(_) => {
            return Err(format!(
                "{C} : « clips » doit être une liste de noms de clips."
            ))
        }
    };
    let image = booleen_facultatif(obj, "image", C)?;
    let carrousel = booleen_facultatif(obj, "carrousel", C)?;
    Ok(DemandeRendre {
        genre,
        formats,
        note,
        sous_titres,
        clips,
        image,
        carrousel,
    })
}

/// Un chemin sous `sources/`, relatif, sans `..` : on ne sort jamais du dossier du projet.
fn chemin_source(obj: &Map<String, Value>, contexte: &str) -> Result<String, String> {
    let chemin = texte_requis(obj, "source", contexte, LONGUEUR_MAX)?;
    let ok = chemin.starts_with("sources/")
        && chemin.len() > "sources/".len()
        && !chemin.contains(['\\', '\0'])
        && !chemin.ends_with('/')
        && chemin
            .split('/')
            .all(|segment| !segment.is_empty() && segment != "." && segment != "..");
    if ok {
        Ok(chemin)
    } else {
        Err(format!(
            "{contexte} : « source » doit être un chemin relatif sous sources/, sans « .. » \
             (ex. « sources/formation.mp4 »). Reçu : « {chemin} »."
        ))
    }
}

fn decoder_transcrire(arguments: &Value) -> Result<DemandeTranscrire, String> {
    const C: &str = "transcrire";
    let obj = objet(arguments, C)?;
    inconnus(obj, &["source"], C)?;
    Ok(DemandeTranscrire {
        source: chemin_source(obj, C)?,
    })
}

fn secondes_optionnelles(
    obj: &Map<String, Value>,
    champ: &str,
    contexte: &str,
) -> Result<Option<f64>, String> {
    match obj.get(champ) {
        None | Some(Value::Null) => Ok(None),
        Some(v) => v
            .as_f64()
            .filter(|n| n.is_finite() && *n >= 0.0)
            .map(Some)
            .ok_or_else(|| {
                format!("{contexte} : « {champ} » doit être un nombre de secondes, 0 ou plus.")
            }),
    }
}

fn decoder_lecture(arguments: &Value) -> Result<DemandeLecture, String> {
    const C: &str = "transcription_lire";
    let obj = objet(arguments, C)?;
    inconnus(obj, &["source", "debut_s", "fin_s", "format"], C)?;
    let source = chemin_source(obj, C)?;
    let debut_s = secondes_optionnelles(obj, "debut_s", C)?;
    let fin_s = secondes_optionnelles(obj, "fin_s", C)?;
    if let Some(fin) = fin_s {
        if fin <= debut_s.unwrap_or(0.0) {
            return Err(format!("{C} : « fin_s » doit être après « debut_s »."));
        }
    }
    let format = match obj.get("format") {
        None | Some(Value::Null) => FormatLecture::Lignes,
        Some(Value::String(f)) if f == "lignes" => FormatLecture::Lignes,
        Some(Value::String(f)) if f == "mots" => FormatLecture::Mots,
        Some(_) => {
            return Err(format!(
                "{C} : « format » doit être « lignes » ou « mots »."
            ))
        }
    };
    Ok(DemandeLecture {
        source,
        debut_s,
        fin_s,
        format,
    })
}

impl DemandeLecture {
    /// Les arguments tels que l'agent les écrit (inverse de [`AppelOutil::decoder`]).
    fn arguments(&self) -> Value {
        let mut o = Map::new();
        o.insert("source".into(), json!(self.source));
        if let Some(d) = self.debut_s {
            o.insert("debut_s".into(), json!(d));
        }
        if let Some(f) = self.fin_s {
            o.insert("fin_s".into(), json!(f));
        }
        o.insert(
            "format".into(),
            serde_json::to_value(self.format).unwrap_or(Value::Null),
        );
        Value::Object(o)
    }
}

impl DemandeRendre {
    /// Les arguments tels que l'agent les écrit (inverse de [`AppelOutil::decoder`]).
    fn arguments(&self) -> Value {
        let mut o = Map::new();
        match self.genre {
            GenreDemande::Essai { secondes } => {
                o.insert("genre".into(), json!("essai"));
                o.insert("secondes".into(), json!(secondes));
            }
            GenreDemande::Complet { qualite } => {
                o.insert("genre".into(), json!("complet"));
                o.insert(
                    "qualite".into(),
                    serde_json::to_value(qualite).unwrap_or(Value::Null),
                );
            }
        }
        if let Some(f) = &self.formats {
            o.insert(
                "formats".into(),
                serde_json::to_value(f).unwrap_or(Value::Null),
            );
        }
        if let Some(n) = &self.note {
            o.insert("note".into(), json!(n));
        }
        if let Some(m) = self.sous_titres {
            o.insert(
                "sous_titres".into(),
                serde_json::to_value(m).unwrap_or(Value::Null),
            );
        }
        if !self.clips.is_empty() {
            o.insert("clips".into(), json!(self.clips));
        }
        if self.image {
            o.insert("image".into(), json!(true));
        }
        if self.carrousel {
            o.insert("carrousel".into(), json!(true));
        }
        Value::Object(o)
    }
}

fn numeros(indices: &[usize]) -> String {
    indices
        .iter()
        .map(|i| (i + 1).to_string())
        .collect::<Vec<_>>()
        .join(", ")
}

impl ReponsePlan {
    /// Le texte rendu à l'agent. Les étapes sont numérotées à partir de 1, comme dans la carte.
    pub fn texte(&self) -> String {
        let mut t = if self.validee {
            if self.etapes_gardees.is_empty() {
                "La personne valide le plan mais ne garde aucune étape.".to_string()
            } else {
                format!(
                    "La personne valide le plan. Étapes gardées : {}.",
                    numeros(&self.etapes_gardees)
                )
            }
        } else {
            "La personne refuse ce plan : propose autre chose.".to_string()
        };
        if let Some(r) = self.remarque.as_deref().filter(|r| !r.trim().is_empty()) {
            t.push_str(&format!(" Remarque : {}", r.trim()));
        }
        if self.validee && !self.retouches.is_empty() {
            let scenes: Vec<String> = self
                .retouches
                .iter()
                .map(|r| {
                    let mut morceaux = Vec::new();
                    if let Some(v) = &r.voix_off {
                        morceaux.push(format!("voix off : « {} »", v.trim()));
                    }
                    if let Some(v) = &r.visuel {
                        morceaux.push(format!("visuel : « {} »", v.trim()));
                    }
                    format!("étape {} ({})", r.indice + 1, morceaux.join(" ; "))
                })
                .collect();
            t.push_str(&format!(
                " La personne a retouché le texte de : {}. Utilise ces versions, pas les tiennes.",
                scenes.join(", ")
            ));
        }
        t
    }
}

impl ReponseChoix {
    /// Le texte rendu à l'agent. L'option est numérotée à partir de 1, comme dans la carte.
    pub fn texte(&self) -> String {
        self.formater(None)
    }

    /// Comme [`ReponseChoix::texte`], avec le libellé de l'option retenue.
    pub fn texte_pour(&self, demande: &DemandeChoix) -> String {
        self.formater(Some(demande))
    }

    fn formater(&self, demande: Option<&DemandeChoix>) -> String {
        let autre = self
            .autre
            .as_deref()
            .map(str::trim)
            .filter(|a| !a.is_empty());
        match (self.choix, autre) {
            (Some(i), _) => {
                let libelle = demande
                    .and_then(|d| d.options.get(i))
                    .map(|o| format!(" (« {} »)", o.libelle))
                    .unwrap_or_default();
                format!("La personne choisit l'option {}{libelle}.", i + 1)
            }
            (None, Some(a)) => format!("La personne choisit autre chose : {a}"),
            (None, None) => {
                "La personne n'a retenu aucune option : propose autre chose ou pose la question autrement."
                    .to_string()
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn definitions_contiennent_tous_les_outils() {
        let d = definitions();
        let noms: Vec<_> = d.iter().map(|o| o["name"].as_str().unwrap()).collect();
        assert_eq!(
            noms,
            [
                PROJET_LIRE,
                PROPOSER_PLAN,
                DEMANDER_CHOIX,
                APERCU_AFFICHER,
                RENDRE,
                TRANSCRIRE,
                TRANSCRIPTION_LIRE,
                MARQUE_LIRE,
                MARQUE_PROPOSER,
                REGLE_PROPOSER,
                TEMPLATE_LIRE,
                TEMPLATE_PROPOSER,
                FOURNISSEURS_LIRE,
                GENERER,
                GENERER_LOT,
                VOIX_PROPOSER,
                PROPOSER_CAMPAGNE
            ]
        );
        assert!(d.iter().all(|o| o["inputSchema"]["type"] == "object"));
    }

    #[test]
    fn transcrire_valide() {
        let a = AppelOutil::decoder(TRANSCRIRE, &json!({"source": "sources/a/b.mp4"})).unwrap();
        assert_eq!(
            a,
            AppelOutil::Transcrire(DemandeTranscrire {
                source: "sources/a/b.mp4".into()
            })
        );
        assert_eq!(AppelOutil::decoder(TRANSCRIRE, &a.arguments()).unwrap(), a);
        assert_eq!(a.nom(), TRANSCRIRE);
    }

    #[test]
    fn transcrire_refuse_champs_inconnus_et_chemins_hors_sources() {
        let e = AppelOutil::decoder(TRANSCRIRE, &json!({"source": "sources/a.mp4", "x": 1}))
            .unwrap_err();
        assert!(e.contains("champ inconnu « x »"), "{e}");
        assert!(AppelOutil::decoder(TRANSCRIRE, &json!({}))
            .unwrap_err()
            .contains("obligatoire"));
        for mauvais in [
            "a.mp4",
            "/sources/a.mp4",
            "sources/../projet.json",
            "sources/a/../../x",
            "../sources/a.mp4",
            "sources/",
            "sources",
            "sources//a.mp4",
            "sources/./a.mp4",
            "sources\\a.mp4",
            "proxys/a.mp4",
            "scenes/index.html",
            "C:/sources/a.mp4",
        ] {
            let e = AppelOutil::decoder(TRANSCRIRE, &json!({ "source": mauvais })).unwrap_err();
            assert!(e.contains("sous sources/"), "{mauvais} : {e}");
        }
    }

    #[test]
    fn lecture_valide_avec_defauts() {
        let a =
            AppelOutil::decoder(TRANSCRIPTION_LIRE, &json!({"source": "sources/a.mp4"})).unwrap();
        let AppelOutil::TranscriptionLire(d) = &a else {
            panic!()
        };
        assert_eq!(d.format, FormatLecture::Lignes);
        assert_eq!((d.debut_s, d.fin_s), (None, None));
        let b = AppelOutil::decoder(
            TRANSCRIPTION_LIRE,
            &json!({"source": "sources/a.mp4", "debut_s": 60, "fin_s": 120.5, "format": "mots"}),
        )
        .unwrap();
        assert_eq!(
            AppelOutil::decoder(TRANSCRIPTION_LIRE, &b.arguments()).unwrap(),
            b
        );
        assert_eq!(
            AppelOutil::decoder(TRANSCRIPTION_LIRE, &a.arguments()).unwrap(),
            a
        );
    }

    #[test]
    fn lecture_refuse_le_mauvais() {
        let ok = json!({"source": "sources/a.mp4"});
        let essais = [
            (json!({"source": "sources/a.mp4", "x": 1}), "champ inconnu"),
            (json!({"source": "sources/../a.mp4"}), "sous sources/"),
            (json!({"source": "a.mp4"}), "sous sources/"),
            (json!({"source": "sources/a.mp4", "debut_s": -1}), "debut_s"),
            (json!({"source": "sources/a.mp4", "fin_s": "x"}), "fin_s"),
            (
                json!({"source": "sources/a.mp4", "debut_s": 10, "fin_s": 10}),
                "après",
            ),
            (json!({"source": "sources/a.mp4", "fin_s": 0}), "après"),
            (
                json!({"source": "sources/a.mp4", "format": "srt"}),
                "format",
            ),
        ];
        assert!(AppelOutil::decoder(TRANSCRIPTION_LIRE, &ok).is_ok());
        for (args, attendu) in essais {
            let e = AppelOutil::decoder(TRANSCRIPTION_LIRE, &args).unwrap_err();
            assert!(e.contains(attendu), "{args} : {e}");
        }
    }

    #[test]
    fn plan_valide_avec_defauts() {
        let a = AppelOutil::decoder(
            PROPOSER_PLAN,
            &json!({"titre": "Teaser", "etapes": ["Couper", {"libelle": "Sous-titres", "duree_s": 30, "cochee": false}]}),
        )
        .unwrap();
        let AppelOutil::ProposerPlan(p) = a else {
            panic!()
        };
        assert!(p.etapes[0].cochee);
        assert!(!p.etapes[1].cochee);
        assert_eq!(p.etapes[1].duree_s, Some(30));
    }

    #[test]
    fn plan_avec_cible_et_timecodes() {
        let a = AppelOutil::decoder(
            PROPOSER_PLAN,
            &json!({"titre": "Résumé", "cible_s": 180, "etapes": [
                {"libelle": "Intro", "duree_s": 32, "debut_s": 724.5, "source": "sources/formation.mp4"},
                "Sans timecode"]}),
        )
        .unwrap();
        let AppelOutil::ProposerPlan(p) = a else {
            panic!()
        };
        assert_eq!(p.cible_s, Some(180));
        assert_eq!(p.etapes[0].debut_s, Some(724.5));
        assert_eq!(p.etapes[0].source.as_deref(), Some("sources/formation.mp4"));
        assert_eq!(p.etapes[1].debut_s, None);
        assert_eq!(p.etapes[1].source, None);
        // Ancien appel : tout reste facultatif.
        let a =
            AppelOutil::decoder(PROPOSER_PLAN, &json!({"titre": "T", "etapes": ["a"]})).unwrap();
        let AppelOutil::ProposerPlan(p) = a else {
            panic!()
        };
        assert_eq!(p.cible_s, None);
    }

    #[test]
    fn plan_cible_et_timecode_invalides() {
        let essai = |v: Value| AppelOutil::decoder(PROPOSER_PLAN, &v).unwrap_err();
        assert!(essai(json!({"titre": "t", "etapes": ["a"], "cible_s": -3})).contains("cible_s"));
        assert!(essai(json!({"titre": "t", "etapes": ["a"], "cible_s": 0})).contains("cible_s"));
        assert!(
            essai(json!({"titre": "t", "etapes": [{"libelle": "a", "debut_s": -1}]}))
                .contains("debut_s")
        );
        assert!(
            essai(json!({"titre": "t", "etapes": [{"libelle": "a", "source": 3}]}))
                .contains("source")
        );
    }

    #[test]
    fn plan_invalide() {
        let essai = |v: Value| AppelOutil::decoder(PROPOSER_PLAN, &v).unwrap_err();
        assert!(essai(json!({"etapes": []})).contains("« titre » est obligatoire"));
        assert!(essai(json!({"titre": " ", "etapes": ["a"]})).contains("ne doit pas être vide"));
        assert!(essai(json!({"titre": "t", "etapes": []})).contains("au moins une étape"));
        let trop: Vec<_> = (0..31).map(|i| format!("é{i}")).collect();
        assert!(essai(json!({"titre": "t", "etapes": trop})).contains("trop"));
        assert!(
            essai(json!({"titre": "t", "etapes": [{"libelle": "x".repeat(201)}]}))
                .contains("étape 1")
        );
        assert!(essai(json!({"titre": "t", "etapes": ["a"], "zzz": 1}))
            .contains("champ inconnu « zzz »"));
        assert!(
            essai(json!({"titre": "t", "etapes": [{"libelle": "a", "duree_s": -1}]}))
                .contains("duree_s")
        );
    }

    #[test]
    fn choix_bornes() {
        let opts = |n: usize| {
            (0..n)
                .map(|i| json!({"libelle": format!("o{i}")}))
                .collect::<Vec<_>>()
        };
        let essai = |n| {
            AppelOutil::decoder(
                DEMANDER_CHOIX,
                &json!({"question": "q", "options": opts(n)}),
            )
        };
        assert!(essai(1).unwrap_err().contains("entre 2 et 8"));
        assert!(essai(9).is_err());
        let AppelOutil::DemanderChoix(d) = essai(2).unwrap() else {
            panic!()
        };
        assert!(d.autre_chose);
        assert!(essai(8).is_ok());
    }

    #[test]
    fn projet_lire_sans_argument() {
        assert_eq!(
            AppelOutil::decoder(PROJET_LIRE, &Value::Null),
            Ok(AppelOutil::ProjetLire)
        );
        assert_eq!(
            AppelOutil::decoder(PROJET_LIRE, &json!({})),
            Ok(AppelOutil::ProjetLire)
        );
        assert!(AppelOutil::decoder(PROJET_LIRE, &json!({"x": 1})).is_err());
        assert!(AppelOutil::decoder("autre", &json!({}))
            .unwrap_err()
            .contains("Outil inconnu"));
    }

    #[test]
    fn arguments_aller_retour() {
        let a = AppelOutil::decoder(
            DEMANDER_CHOIX,
            &json!({"question": "q", "options": ["a", {"libelle": "b", "detail": "d"}], "autre_chose": false}),
        )
        .unwrap();
        assert_eq!(AppelOutil::decoder(a.nom(), &a.arguments()).unwrap(), a);
    }

    #[test]
    fn texte_reponse_plan() {
        let r = ReponsePlan {
            validee: true,
            etapes_gardees: vec![0, 1, 3],
            remarque: Some("Plus court".into()),
            retouches: vec![],
        };
        assert_eq!(
            r.texte(),
            "La personne valide le plan. Étapes gardées : 1, 2, 4. Remarque : Plus court"
        );
        let r = ReponsePlan {
            validee: false,
            etapes_gardees: vec![],
            remarque: Some("Trop long".into()),
            retouches: vec![RetoucheEtape {
                indice: 0,
                voix_off: Some("ignoré".into()),
                visuel: None,
            }],
        };
        assert_eq!(
            r.texte(),
            "La personne refuse ce plan : propose autre chose. Remarque : Trop long"
        );
        let r = ReponsePlan {
            validee: true,
            etapes_gardees: vec![0, 1],
            remarque: None,
            retouches: vec![
                RetoucheEtape {
                    indice: 1,
                    voix_off: Some(" Bonjour à tous ".into()),
                    visuel: Some("Un bureau".into()),
                },
                RetoucheEtape {
                    indice: 0,
                    voix_off: None,
                    visuel: Some("Logo".into()),
                },
            ],
        };
        assert_eq!(
            r.texte(),
            "La personne valide le plan. Étapes gardées : 1, 2. La personne a retouché le texte de : \
             étape 2 (voix off : « Bonjour à tous » ; visuel : « Un bureau »), étape 1 (visuel : « Logo »). \
             Utilise ces versions, pas les tiennes."
        );
    }

    #[test]
    fn plan_script_voix_off_et_visuel() {
        let a = AppelOutil::decoder(
            PROPOSER_PLAN,
            &json!({"titre": "Script", "etapes": [
                {"libelle": "Scène 1", "duree_s": 8, "voix_off": "Bonjour.", "visuel": "Plan large"},
                "Scène 2"]}),
        )
        .unwrap();
        let AppelOutil::ProposerPlan(p) = a.clone() else {
            panic!()
        };
        assert_eq!(p.etapes[0].voix_off.as_deref(), Some("Bonjour."));
        assert_eq!(p.etapes[0].visuel.as_deref(), Some("Plan large"));
        assert_eq!(p.etapes[1].voix_off, None);
        assert_eq!(AppelOutil::decoder(a.nom(), &a.arguments()).unwrap(), a);
        let essai = |v: Value| AppelOutil::decoder(PROPOSER_PLAN, &v);
        let plan = |champ: &str, n: usize| json!({"titre": "t", "etapes": [{"libelle": "a", champ: "x".repeat(n)}]});
        assert!(essai(plan("voix_off", 2000)).is_ok());
        assert!(essai(plan("voix_off", 2001))
            .unwrap_err()
            .contains("voix_off"));
        assert!(essai(plan("visuel", 500)).is_ok());
        assert!(essai(plan("visuel", 501)).unwrap_err().contains("visuel"));
        assert!(
            essai(json!({"titre": "t", "etapes": [{"libelle": "a", "voix_off": 3}]}))
                .unwrap_err()
                .contains("voix_off")
        );
    }

    #[test]
    fn texte_reponse_choix() {
        let d = DemandeChoix {
            question: "q".into(),
            options: vec![
                OptionChoix {
                    libelle: "A".into(),
                    detail: None,
                },
                OptionChoix {
                    libelle: "B".into(),
                    detail: None,
                },
            ],
            autre_chose: true,
        };
        let r = ReponseChoix {
            choix: Some(1),
            autre: None,
        };
        assert_eq!(r.texte(), "La personne choisit l'option 2.");
        assert_eq!(r.texte_pour(&d), "La personne choisit l'option 2 (« B »).");
        let r = ReponseChoix {
            choix: None,
            autre: Some("Un fond uni".into()),
        };
        assert_eq!(r.texte(), "La personne choisit autre chose : Un fond uni");
        assert!(ReponseChoix {
            choix: None,
            autre: None
        }
        .texte()
        .contains("aucune option"));
    }

    #[test]
    fn apercu_defauts_et_valeurs() {
        let defaut = AppelOutil::decoder(APERCU_AFFICHER, &Value::Null).unwrap();
        assert_eq!(
            defaut,
            AppelOutil::ApercuAfficher(DemandeApercu {
                recharger: true,
                temps_s: None,
                format: None
            })
        );
        let a = AppelOutil::decoder(
            APERCU_AFFICHER,
            &json!({"recharger": false, "temps_s": 12.5, "format": "9:16"}),
        )
        .unwrap();
        assert_eq!(
            a,
            AppelOutil::ApercuAfficher(DemandeApercu {
                recharger: false,
                temps_s: Some(12.5),
                format: Some(Format::Vertical)
            })
        );
        assert_eq!(AppelOutil::decoder(a.nom(), &a.arguments()).unwrap(), a);
        // La limite basse est permise.
        assert!(AppelOutil::decoder(APERCU_AFFICHER, &json!({"temps_s": 0})).is_ok());
    }

    #[test]
    fn apercu_invalide() {
        let essai = |v: Value| AppelOutil::decoder(APERCU_AFFICHER, &v).unwrap_err();
        assert!(essai(json!({"temps_s": -0.1})).contains("0 ou plus"));
        assert!(essai(json!({"temps_s": "12"})).contains("temps_s"));
        assert!(essai(json!({"format": "2:1"})).contains("16:9, 9:16, 1:1, 4:5"));
        assert!(essai(json!({"format": 169})).contains("format"));
        assert!(essai(json!({"recharger": "oui"})).contains("true ou false"));
        assert!(essai(json!({"zzz": 1})).contains("champ inconnu « zzz »"));
    }

    #[test]
    fn rendre_essai_defauts() {
        let a = AppelOutil::decoder(RENDRE, &json!({"genre": "essai"})).unwrap();
        assert_eq!(
            a,
            AppelOutil::Rendre(DemandeRendre {
                genre: GenreDemande::Essai { secondes: 10 },
                formats: None,
                note: None,
                sous_titres: None,
                clips: vec![],
                image: false,
                carrousel: false,
            })
        );
        assert_eq!(AppelOutil::decoder(a.nom(), &a.arguments()).unwrap(), a);
        for s in [1, 60] {
            assert!(AppelOutil::decoder(RENDRE, &json!({"genre": "essai", "secondes": s})).is_ok());
        }
    }

    #[test]
    fn rendre_complet_et_formats() {
        let a = AppelOutil::decoder(
            RENDRE,
            &json!({"genre": "complet", "formats": ["16:9", "9:16", "16:9"], "qualite": "4k", "note": " V3 "}),
        )
        .unwrap();
        assert_eq!(
            a,
            AppelOutil::Rendre(DemandeRendre {
                genre: GenreDemande::Complet {
                    qualite: QualiteDemandee::Uhd4k
                },
                formats: Some(vec![Format::Paysage, Format::Vertical]),
                note: Some("V3".into()),
                sous_titres: None,
                clips: vec![],
                image: false,
                carrousel: false,
            })
        );
        assert_eq!(AppelOutil::decoder(a.nom(), &a.arguments()).unwrap(), a);
        let AppelOutil::Rendre(d) =
            AppelOutil::decoder(RENDRE, &json!({"genre": "complet"})).unwrap()
        else {
            panic!()
        };
        assert_eq!(
            d.genre,
            GenreDemande::Complet {
                qualite: QualiteDemandee::Hd1080
            }
        );
    }

    #[test]
    fn rendre_sous_titres_et_clips() {
        let a = AppelOutil::decoder(
            RENDRE,
            &json!({"genre": "complet", "sous_titres": "les_deux", "clips": [" teaser ", "teaser", "bande"]}),
        )
        .unwrap();
        let AppelOutil::Rendre(d) = &a else { panic!() };
        assert_eq!(d.sous_titres, Some(SousTitresDemandes::LesDeux));
        assert_eq!(d.clips, ["teaser", "bande"]);
        assert_eq!(AppelOutil::decoder(a.nom(), &a.arguments()).unwrap(), a);
        let essai = |v: Value| AppelOutil::decoder(RENDRE, &v).unwrap_err();
        assert!(essai(json!({"genre": "complet", "sous_titres": "oui"})).contains("incrustes"));
        assert!(essai(json!({"genre": "complet", "clips": "a"})).contains("liste"));
        assert!(essai(json!({"genre": "complet", "clips": [1]})).contains("noms"));
        assert!(essai(json!({"genre": "essai", "sous_titres": "fichier"}))
            .contains("qu'au rendu complet"));
        assert!(essai(json!({"genre": "essai", "clips": ["a"]})).contains("qu'au rendu complet"));
    }

    #[test]
    fn rendre_image_et_carrousel() {
        // Un rendu complet sans formats, avec une image : permis.
        let a = AppelOutil::decoder(RENDRE, &json!({"genre": "complet", "image": true})).unwrap();
        let AppelOutil::Rendre(d) = &a else { panic!() };
        assert!(d.image && !d.carrousel && d.formats.is_none());
        assert_eq!(AppelOutil::decoder(a.nom(), &a.arguments()).unwrap(), a);
        let a = AppelOutil::decoder(
            RENDRE,
            &json!({"genre": "complet", "formats": ["16:9"], "image": true, "carrousel": true}),
        )
        .unwrap();
        let AppelOutil::Rendre(d) = &a else { panic!() };
        assert!(d.image && d.carrousel);
        assert_eq!(AppelOutil::decoder(a.nom(), &a.arguments()).unwrap(), a);
        // Faux : comme absent.
        let AppelOutil::Rendre(d) =
            AppelOutil::decoder(RENDRE, &json!({"genre": "complet", "image": false})).unwrap()
        else {
            panic!()
        };
        assert!(!d.image);
        let essai = |v: Value| AppelOutil::decoder(RENDRE, &v).unwrap_err();
        assert!(essai(json!({"genre": "essai", "image": true})).contains("qu'au rendu complet"));
        assert!(essai(json!({"genre": "essai", "carrousel": true})).contains("qu'au rendu complet"));
        assert!(essai(json!({"genre": "complet", "image": "oui"})).contains("true ou false"));
    }

    #[test]
    fn rendre_invalide() {
        let essai = |v: Value| AppelOutil::decoder(RENDRE, &v).unwrap_err();
        assert!(essai(json!({})).contains("« genre » est obligatoire"));
        assert!(essai(json!({"genre": "brouillon"})).contains("« essai » ou « complet »"));
        assert!(essai(json!({"genre": "essai", "secondes": 0})).contains("entre 1 et 60"));
        assert!(essai(json!({"genre": "essai", "secondes": 61})).contains("entre 1 et 60"));
        assert!(essai(json!({"genre": "essai", "secondes": 2.5})).contains("entier"));
        // Un champ du mauvais genre est refusé, pas ignoré : l'agent se corrige.
        assert!(essai(json!({"genre": "essai", "qualite": "4k"})).contains("qu'au rendu complet"));
        assert!(essai(json!({"genre": "essai", "note": "x"})).contains("qu'au rendu complet"));
        assert!(essai(json!({"genre": "complet", "secondes": 10})).contains("qu'à l'essai"));
        assert!(essai(json!({"genre": "complet", "qualite": "8k"})).contains("1080p"));
        assert!(essai(json!({"genre": "complet", "formats": []})).contains("pas être vide"));
        assert!(essai(json!({"genre": "complet", "formats": ["3:2"]})).contains("formats"));
        assert!(essai(json!({"genre": "complet", "formats": "16:9"})).contains("liste"));
        assert!(essai(json!({"genre": "complet", "note": "x".repeat(1001)})).contains("note"));
        assert!(essai(json!({"genre": "complet", "zzz": 1})).contains("champ inconnu « zzz »"));
    }
}
