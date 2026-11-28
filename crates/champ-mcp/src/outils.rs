//! Les outils Champ vus par l'agent : définitions, décodage validé des arguments, réponses en texte.
//!
//! Règle produit rappelée à l'agent dans chaque description : **proposer, jamais imposer**.

use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};

/// Longueur maximale d'un libellé, d'un titre ou d'une question (en caractères).
pub const LONGUEUR_MAX: usize = 200;
/// Longueur maximale d'une note ou d'un détail (en caractères).
pub const LONGUEUR_NOTE_MAX: usize = 1000;
/// Nombre maximal d'étapes d'un plan.
pub const ETAPES_MAX: usize = 30;
/// Nombre minimal d'options d'un choix.
pub const OPTIONS_MIN: usize = 2;
/// Nombre maximal d'options d'un choix.
pub const OPTIONS_MAX: usize = 8;

pub const PROJET_LIRE: &str = "projet_lire";
pub const PROPOSER_PLAN: &str = "proposer_plan";
pub const DEMANDER_CHOIX: &str = "demander_choix";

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
}

/// Une étape du plan, cochée par défaut.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct EtapePlan {
    pub libelle: String,
    pub duree_s: Option<u32>,
    #[serde(default = "vrai")]
    pub cochee: bool,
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
}

/// Réponse de la personne à un choix. `choix` est l'indice (à partir de 0) de l'option retenue ;
/// `autre` porte le texte libre quand elle choisit « autre chose ».
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct ReponseChoix {
    pub choix: Option<usize>,
    pub autre: Option<String>,
}

/// Un appel d'outil décodé et validé.
#[derive(Debug, Clone, PartialEq)]
pub enum AppelOutil {
    ProjetLire,
    ProposerPlan(PropositionPlan),
    DemanderChoix(DemandeChoix),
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
                si elle refuse, propose autre chose au lieu d'insister.",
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
                                "cochee": {"type": "boolean", "default": true}
                            },
                            "required": ["libelle"],
                            "additionalProperties": false
                        }
                    },
                    "note": {"type": "string", "maxLength": LONGUEUR_NOTE_MAX, "description": "Précision facultative sous le plan."}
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
    ]
}

fn noms() -> String {
    [PROJET_LIRE, PROPOSER_PLAN, DEMANDER_CHOIX].join(", ")
}

impl AppelOutil {
    /// Nom de l'outil appelé.
    pub fn nom(&self) -> &'static str {
        match self {
            Self::ProjetLire => PROJET_LIRE,
            Self::ProposerPlan(_) => PROPOSER_PLAN,
            Self::DemanderChoix(_) => DEMANDER_CHOIX,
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
        }
    }
}

fn objet<'a>(v: &'a Value, outil: &str) -> Result<&'a Map<String, Value>, String> {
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

fn inconnus(obj: &Map<String, Value>, permis: &[&str], contexte: &str) -> Result<(), String> {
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

fn texte_requis(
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

fn texte_optionnel(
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
    inconnus(obj, &["titre", "etapes", "note"], C)?;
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
        inconnus(&o, &["libelle", "duree_s", "cochee"], &ctx)?;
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
        etapes.push(EtapePlan {
            libelle: texte_requis(&o, "libelle", &ctx, LONGUEUR_MAX)?,
            duree_s,
            cochee: booleen(&o, "cochee", &ctx)?,
        });
    }
    Ok(PropositionPlan {
        titre,
        etapes,
        note: texte_optionnel(obj, "note", C, LONGUEUR_NOTE_MAX)?,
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
    fn definitions_contiennent_les_trois_outils() {
        let d = definitions();
        let noms: Vec<_> = d.iter().map(|o| o["name"].as_str().unwrap()).collect();
        assert_eq!(noms, [PROJET_LIRE, PROPOSER_PLAN, DEMANDER_CHOIX]);
        assert!(d.iter().all(|o| o["inputSchema"]["type"] == "object"));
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
        };
        assert_eq!(
            r.texte(),
            "La personne valide le plan. Étapes gardées : 1, 2, 4. Remarque : Plus court"
        );
        let r = ReponsePlan {
            validee: false,
            etapes_gardees: vec![],
            remarque: Some("Trop long".into()),
        };
        assert_eq!(
            r.texte(),
            "La personne refuse ce plan : propose autre chose. Remarque : Trop long"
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
}
