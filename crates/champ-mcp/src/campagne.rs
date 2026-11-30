//! Outil de l'agent pour une campagne : `proposer_campagne`.
//!
//! Un seul brief, un lot de pièces cohérentes (la vidéo, ses formats réseaux, un carrousel, une image),
//! toutes dans la même charte. L'agent propose, la personne coche pièce par pièce ou d'un bloc, quel que
//! soit le niveau d'autonomie. Une campagne reste **un seul projet** : la vidéo principale et les formats
//! réseaux sont des compositions `scenes/<format>/`, le carrousel est dans `scenes/carrousel/`, l'image
//! dans `scenes/image/`.

use champ_core::projet::Format;
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};

use crate::outils::{
    inconnus, objet, texte_optionnel, texte_requis, LONGUEUR_MAX, LONGUEUR_NOTE_MAX,
};

pub const PROPOSER_CAMPAGNE: &str = "proposer_campagne";

/// Nombre minimal de pièces d'une campagne.
pub const PIECES_MIN: usize = 1;
/// Nombre maximal de pièces d'une campagne.
pub const PIECES_MAX: usize = 12;
/// Nombre maximal de diapositives d'un carrousel (celui du rendu).
pub const DIAPOSITIVES_MAX: u32 = 20;

const FORMATS: [&str; 4] = ["16:9", "9:16", "1:1", "4:5"];

/// Le genre d'une pièce de la campagne.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub enum GenrePiece {
    /// La vidéo principale.
    Video,
    /// Un format réseau de la vidéo (une autre composition du projet).
    Format,
    /// Un carrousel de diapositives (PNG).
    Carrousel,
    /// Une image fixe (PNG).
    Image,
}

impl GenrePiece {
    fn nom(self) -> &'static str {
        match self {
            Self::Video => "video",
            Self::Format => "format",
            Self::Carrousel => "carrousel",
            Self::Image => "image",
        }
    }
}

/// Une pièce proposée.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct PieceCampagne {
    pub genre: GenrePiece,
    pub libelle: String,
    /// Format de la pièce (obligatoire pour un format réseau ; 1:1 ou 4:5 pour un carrousel ou une image).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional = nullable))]
    pub format: Option<Format>,
    /// Durée visée, en secondes (vidéo et formats réseaux).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional = nullable))]
    pub duree_s: Option<u32>,
    /// Nombre de diapositives (carrousel).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional = nullable))]
    pub diapositives: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional = nullable))]
    pub detail: Option<String>,
}

/// Une campagne que la personne relit et coche (données de la carte).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct PropositionCampagne {
    pub titre: String,
    /// Le brief, résumé.
    pub brief: String,
    pub pieces: Vec<PieceCampagne>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional = nullable))]
    pub note: Option<String>,
}

/// Réponse de la personne. Les indices commencent à 0 (ordre des pièces proposées).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct ReponseCampagne {
    pub validee: bool,
    pub gardees: Vec<usize>,
    #[serde(default)]
    #[cfg_attr(feature = "ts", ts(optional = nullable))]
    pub remarque: Option<String>,
}

/// La définition de l'outil, à la suite des autres dans `tools/list`.
pub fn definitions() -> Vec<Value> {
    vec![json!({
        "name": PROPOSER_CAMPAGNE,
        "description": "Un seul brief, un lot cohérent dans la même charte : propose à la personne une campagne \
            (la vidéo, ses formats réseaux, un carrousel et une image). Elle coche les pièces qu'elle garde, \
            une à une ou d'un bloc, puis rend sa réponse. Attend la personne sans limite de temps. \
            Règle du produit : tu proposes, tu n'imposes jamais ; si elle refuse, propose autre chose. \
            Une campagne reste un seul projet : la vidéo principale est dans scenes/<format>/, chaque format \
            réseau est un autre format du projet (scenes/<format>/), le carrousel est dans scenes/carrousel/ \
            et l'image dans scenes/image/ (1:1 ou 4:5 pour les deux). Au plus une vidéo, un carrousel et une \
            image ; un carrousel a 20 diapositives au plus. Les images et les carrousels sont faits par \
            HyperFrames : gratuits. Ensuite : compose chaque pièce gardée (même charte, mêmes couleurs et polices), \
            montre l'aperçu, puis fais un seul `rendre` complet avec `formats` (formats des pièces vidéo et format \
            gardées) et `image` / `carrousel` à true selon les pièces gardées. Champ ajoute les formats gardés \
            à projet.json et note la campagne dans plan.md.",
        "inputSchema": {
            "type": "object",
            "properties": {
                "titre": {"type": "string", "maxLength": LONGUEUR_MAX, "description": "Titre court de la campagne."},
                "brief": {"type": "string", "maxLength": LONGUEUR_NOTE_MAX, "description": "Le brief en deux ou trois phrases : message, cible, ton."},
                "pieces": {
                    "type": "array", "minItems": PIECES_MIN, "maxItems": PIECES_MAX,
                    "description": "Les pièces du lot. Chacune est cochée par défaut.",
                    "items": {
                        "type": "object",
                        "properties": {
                            "genre": {"type": "string", "enum": ["video", "format", "carrousel", "image"], "description": "video : la vidéo principale ; format : un format réseau de la vidéo ; carrousel ; image."},
                            "libelle": {"type": "string", "maxLength": LONGUEUR_MAX},
                            "format": {"type": "string", "enum": FORMATS, "description": "Obligatoire pour un format réseau. Carrousel et image : 1:1 ou 4:5."},
                            "duree_s": {"type": "integer", "minimum": 1, "description": "Durée visée, en secondes. Vidéo et format réseau seulement."},
                            "diapositives": {"type": "integer", "minimum": 1, "maximum": DIAPOSITIVES_MAX, "description": "Nombre de diapositives. Carrousel seulement."},
                            "detail": {"type": "string", "maxLength": LONGUEUR_NOTE_MAX, "description": "Ce que montre cette pièce, en une ou deux phrases."}
                        },
                        "required": ["genre", "libelle"],
                        "additionalProperties": false
                    }
                },
                "note": {"type": "string", "maxLength": LONGUEUR_NOTE_MAX, "description": "Un mot à la personne. Facultatif."}
            },
            "required": ["titre", "brief", "pieces"],
            "additionalProperties": false
        }
    })]
}

fn format_de(v: &Value, ctx: &str) -> Result<Format, String> {
    v.as_str()
        .filter(|t| FORMATS.contains(t))
        .and_then(|t| serde_json::from_value(Value::String(t.to_string())).ok())
        .ok_or_else(|| {
            format!(
                "{ctx} : « format » doit être l'un de {}.",
                FORMATS.join(", ")
            )
        })
}

fn entier(
    obj: &Map<String, Value>,
    champ: &str,
    ctx: &str,
    max: u32,
) -> Result<Option<u32>, String> {
    match obj.get(champ) {
        None | Some(Value::Null) => Ok(None),
        Some(v) => v
            .as_u64()
            .and_then(|n| u32::try_from(n).ok())
            .filter(|n| (1..=max).contains(n))
            .map(Some)
            .ok_or_else(|| format!("{ctx} : « {champ} » doit être un entier entre 1 et {max}.")),
    }
}

fn decoder_piece(v: &Value, ctx: &str) -> Result<PieceCampagne, String> {
    let Value::Object(o) = v else {
        return Err(format!("{ctx} doit être un objet."));
    };
    inconnus(
        o,
        &[
            "genre",
            "libelle",
            "format",
            "duree_s",
            "diapositives",
            "detail",
        ],
        ctx,
    )?;
    let genre = match texte_requis(o, "genre", ctx, LONGUEUR_MAX)?.as_str() {
        "video" => GenrePiece::Video,
        "format" => GenrePiece::Format,
        "carrousel" => GenrePiece::Carrousel,
        "image" => GenrePiece::Image,
        autre => {
            return Err(format!(
                "{ctx} : « genre » doit être video, format, carrousel ou image. Reçu : « {autre} »."
            ))
        }
    };
    let format = match o.get("format") {
        None | Some(Value::Null) => None,
        Some(v) => Some(format_de(v, ctx)?),
    };
    let duree_s = entier(o, "duree_s", ctx, 36_000)?;
    let diapositives = entier(o, "diapositives", ctx, DIAPOSITIVES_MAX)?;
    let nom = genre.nom();
    match genre {
        GenrePiece::Format if format.is_none() => {
            return Err(format!(
                "{ctx} : un format réseau demande son « format » ({}).",
                FORMATS.join(", ")
            ))
        }
        GenrePiece::Carrousel | GenrePiece::Image
            if matches!(format, Some(Format::Paysage | Format::Vertical)) =>
        {
            return Err(format!(
                "{ctx} : {nom} : « format » doit être 1:1 ou 4:5 (1080×1080 ou 1080×1350)."
            ))
        }
        _ => {}
    }
    if duree_s.is_some() && matches!(genre, GenrePiece::Carrousel | GenrePiece::Image) {
        return Err(format!(
            "{ctx} : « duree_s » ne s'applique qu'à une vidéo ou un format réseau. Retire-le du {nom} \
             (un carrousel se compte en diapositives)."
        ));
    }
    if diapositives.is_some() && genre != GenrePiece::Carrousel {
        return Err(format!(
            "{ctx} : « diapositives » ne s'applique qu'à un carrousel. Retire-le de {nom}."
        ));
    }
    Ok(PieceCampagne {
        genre,
        libelle: texte_requis(o, "libelle", ctx, LONGUEUR_MAX)?,
        format,
        duree_s,
        diapositives,
        detail: texte_optionnel(o, "detail", ctx, LONGUEUR_NOTE_MAX)?,
    })
}

/// Décode `proposer_campagne`.
pub fn decoder(arguments: &Value) -> Result<PropositionCampagne, String> {
    const C: &str = PROPOSER_CAMPAGNE;
    let obj = objet(arguments, C)?;
    inconnus(obj, &["titre", "brief", "pieces", "note"], C)?;
    let titre = texte_requis(obj, "titre", C, LONGUEUR_MAX)?;
    let brief = texte_requis(obj, "brief", C, LONGUEUR_NOTE_MAX)?;
    let liste = match obj.get("pieces") {
        None | Some(Value::Null) => {
            return Err(format!("{C} : le champ « pieces » est obligatoire."))
        }
        Some(Value::Array(a)) if a.len() < PIECES_MIN => {
            return Err(format!("{C} : « pieces » ne doit pas être vide."))
        }
        Some(Value::Array(a)) if a.len() > PIECES_MAX => {
            return Err(format!(
                "{C} : {} pièces, c'est trop (au plus {PIECES_MAX}).",
                a.len()
            ))
        }
        Some(Value::Array(a)) => a,
        Some(_) => return Err(format!("{C} : « pieces » doit être une liste.")),
    };
    let mut pieces = Vec::new();
    for (i, p) in liste.iter().enumerate() {
        pieces.push(decoder_piece(p, &format!("{C}, pièce {}", i + 1))?);
    }
    for genre in [GenrePiece::Video, GenrePiece::Carrousel, GenrePiece::Image] {
        if pieces.iter().filter(|p| p.genre == genre).count() > 1 {
            return Err(format!(
                "{C} : une campagne n'a qu'une pièce « {} » (une seule composition par genre dans le projet).",
                genre.nom()
            ));
        }
    }
    let mut vus: Vec<Format> = Vec::new();
    for p in pieces
        .iter()
        .filter(|p| matches!(p.genre, GenrePiece::Video | GenrePiece::Format))
    {
        if let Some(f) = p.format {
            if vus.contains(&f) {
                return Err(format!(
                    "{C} : deux pièces vidéo dans le même format (« {} ») : un format n'a qu'une composition.",
                    p.libelle
                ));
            }
            vus.push(f);
        }
    }
    Ok(PropositionCampagne {
        titre,
        brief,
        pieces,
        note: texte_optionnel(obj, "note", C, LONGUEUR_NOTE_MAX)?,
    })
}

impl PropositionCampagne {
    /// Les indices valides et sans doublon d'une réponse, triés.
    pub fn gardees_valides(&self, reponse: &ReponseCampagne) -> Vec<usize> {
        let mut g: Vec<usize> = reponse
            .gardees
            .iter()
            .copied()
            .filter(|i| *i < self.pieces.len())
            .collect();
        g.sort_unstable();
        g.dedup();
        g
    }
}

impl ReponseCampagne {
    /// Le texte rendu à l'agent. Les pièces sont numérotées à partir de 1, comme dans la carte.
    pub fn texte_pour(&self, campagne: &PropositionCampagne) -> String {
        let mut t = if self.validee {
            let gardees = campagne.gardees_valides(self);
            if gardees.is_empty() {
                "La personne valide la campagne mais ne garde aucune pièce.".to_string()
            } else {
                let liste = |indices: &[usize]| {
                    indices
                        .iter()
                        .map(|i| format!("{} ({})", i + 1, campagne.pieces[*i].libelle))
                        .collect::<Vec<_>>()
                        .join(", ")
                };
                let retirees: Vec<usize> = (0..campagne.pieces.len())
                    .filter(|i| !gardees.contains(i))
                    .collect();
                let mut t = format!("La personne garde : {}", liste(&gardees));
                if retirees.is_empty() {
                    t.push_str(" ; elle n'a rien retiré.");
                } else {
                    t.push_str(&format!(" ; elle a retiré : {}.", liste(&retirees)));
                }
                t
            }
        } else {
            "La personne refuse cette campagne : propose autre chose.".to_string()
        };
        if let Some(r) = self.remarque.as_deref().filter(|r| !r.trim().is_empty()) {
            t.push_str(&format!(" Remarque : {}", r.trim()));
        }
        t
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn valide() -> Value {
        json!({
            "titre": "Lancement", "brief": "Annoncer l'offre.",
            "pieces": [
                {"genre": "video", "libelle": "Film", "format": "16:9", "duree_s": 45},
                {"genre": "format", "libelle": "Version story", "format": "9:16", "duree_s": 30},
                {"genre": "carrousel", "libelle": "Les 5 points", "format": "4:5", "diapositives": 5},
                {"genre": "image", "libelle": "Visuel", "format": "1:1"}
            ],
            "note": "À ajuster."
        })
    }

    #[test]
    fn decode_une_campagne() {
        let p = decoder(&valide()).unwrap();
        assert_eq!(p.pieces.len(), 4);
        assert_eq!(p.pieces[1].format, Some(Format::Vertical));
        assert_eq!(p.pieces[2].diapositives, Some(5));
        let a = crate::outils::AppelOutil::decoder(PROPOSER_CAMPAGNE, &valide()).unwrap();
        assert_eq!(a.nom(), PROPOSER_CAMPAGNE);
        assert_eq!(
            crate::outils::AppelOutil::decoder(a.nom(), &a.arguments()).unwrap(),
            a
        );
    }

    #[test]
    fn refuse_les_pieces_incoherentes() {
        let essai = |mutation: &dyn Fn(&mut Value)| {
            let mut v = valide();
            mutation(&mut v);
            decoder(&v).unwrap_err()
        };
        assert!(essai(&|v| v["pieces"] = json!([])).contains("pas être vide"));
        assert!(essai(
            &|v| v["pieces"] = json!(vec![json!({"genre": "image", "libelle": "x"}); 13])
        )
        .contains("trop"));
        assert!(essai(&|v| {
            v["pieces"][1].as_object_mut().unwrap().remove("format");
        })
        .contains("demande son « format »"));
        assert!(essai(&|v| v["pieces"][2]["format"] = json!("16:9")).contains("1:1 ou 4:5"));
        assert!(essai(&|v| v["pieces"][2]["diapositives"] = json!(21)).contains("entre 1 et 20"));
        assert!(essai(&|v| v["pieces"][3]["diapositives"] = json!(3)).contains("qu'à un carrousel"));
        assert!(essai(&|v| v["pieces"][2]["duree_s"] = json!(3)).contains("qu'à une vidéo"));
        assert!(essai(&|v| v["pieces"][0]["genre"] = json!("gif")).contains("video, format"));
        assert!(essai(&|v| v["pieces"][1]["format"] = json!("16:9")).contains("même format"));
        assert!(essai(&|v| v["pieces"][1]["genre"] = json!("video")).contains("qu'une pièce"));
        assert!(essai(&|v| v["zzz"] = json!(1)).contains("champ inconnu"));
        assert!(essai(&|v| v["brief"] = json!(" ")).contains("brief"));
    }

    #[test]
    fn texte_de_la_reponse() {
        let c = decoder(&valide()).unwrap();
        let r = ReponseCampagne {
            validee: true,
            gardees: vec![0, 2, 9, 2],
            remarque: Some(" Plus court ".into()),
        };
        assert_eq!(
            r.texte_pour(&c),
            "La personne garde : 1 (Film), 3 (Les 5 points) ; elle a retiré : 2 (Version story), 4 (Visuel). Remarque : Plus court"
        );
        let tout = ReponseCampagne {
            validee: true,
            gardees: vec![0, 1, 2, 3],
            remarque: None,
        };
        assert!(tout.texte_pour(&c).contains("n'a rien retiré"));
        let vide = ReponseCampagne {
            validee: true,
            gardees: vec![],
            remarque: None,
        };
        assert!(vide.texte_pour(&c).contains("aucune pièce"));
        let non = ReponseCampagne {
            validee: false,
            gardees: vec![],
            remarque: None,
        };
        assert!(non.texte_pour(&c).contains("refuse"));
    }
}
