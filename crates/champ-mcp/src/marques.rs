//! Outils de l'agent pour les marques : `marque_lire`, `marque_proposer`, `regle_proposer`.
//!
//! Décodage validé des arguments (messages en français qui disent à l'agent quoi corriger), types des
//! cartes de l'interface et textes de réponse.

use champ_core::marques::{
    Couleur, Police, RoleCouleur, UsagePolice, Voix, COULEURS_MAX, POLICES_MAX, REGLES_MAX,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};

use crate::outils::{
    inconnus, objet, texte_optionnel, texte_requis, LONGUEUR_MAX, LONGUEUR_NOTE_MAX,
};

pub const MARQUE_LIRE: &str = "marque_lire";
pub const MARQUE_PROPOSER: &str = "marque_proposer";
pub const REGLE_PROPOSER: &str = "regle_proposer";

/// Nombre maximal de fichiers par police.
pub const FICHIERS_POLICE_MAX: usize = 8;

const ROLES: [&str; 5] = ["fond", "texte", "accent", "second", "autre"];
const USAGES: [&str; 3] = ["titres", "texte", "autre"];

/// Une règle lue dans la charte (document et page d'origine, si connus).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct RegleLue {
    /// La règle en une phrase.
    pub texte: String,
    /// Document de la charte, chemin relatif au dossier de la marque.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub document: Option<String>,
    /// Page du document (à partir de 1).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub page: Option<u32>,
}

/// Une fiche de marque (complète, ou les changements) que la personne relit et valide sur une carte.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct PropositionMarque {
    pub nom: String,
    pub couleurs: Vec<Couleur>,
    pub polices: Vec<Police>,
    /// Chemin relatif au dossier de la marque.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub logo: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub ton: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub voix: Option<Voix>,
    /// Règles lues dans la charte.
    #[serde(default)]
    pub regles: Vec<RegleLue>,
    /// Précision facultative sous la carte.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub note: Option<String>,
}

/// Une règle que l'agent propose de retenir pour la marque (données de la carte « Je retiens ça ? »).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct DemandeRegle {
    /// La règle en une phrase (ex. « Jamais de rouge »).
    pub texte: String,
    /// Ce qui t'a fait proposer cette règle (la correction de la personne).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub raison: Option<String>,
}

/// Réponse de la personne à une fiche proposée.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct ReponseMarque {
    pub validee: bool,
    /// La fiche telle que la personne l'a validée, avec ses corrections.
    pub fiche: Option<PropositionMarque>,
    pub remarque: Option<String>,
}

/// Réponse de la personne à une règle proposée.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct ReponseRegle {
    pub retenue: bool,
    /// Texte retouché par la personne.
    pub texte: Option<String>,
}

/// Les trois définitions d'outils, à la suite des autres dans `tools/list`.
pub fn definitions() -> Vec<Value> {
    vec![
        json!({
            "name": MARQUE_LIRE,
            "description": "Lit la fiche de la marque du projet ouvert (ou, pendant l'import d'une charte, \
                de la marque en cours) : couleurs, polices, logo, ton, voix et règles actives. \
                À appeler avant d'écrire ou de modifier une composition quand le projet a une marque : \
                respecte ses couleurs, ses polices et ses règles. « Le projet n'a pas de marque » est une \
                réponse possible : dans ce cas, n'en invente pas. \
                Les fichiers de la marque sont copiés dans <projet>/marque/ (logo, polices/, polices.css) : \
                depuis scenes/<format>/index.html, écris « ../../marque/logo.svg » et charge \
                « ../../marque/polices.css ».",
            "inputSchema": {"type": "object", "properties": {}, "additionalProperties": false}
        }),
        json!({
            "name": MARQUE_PROPOSER,
            "description": "Propose une fiche de marque complète (ou des changements) à la personne : \
                elle la relit sur une carte, la corrige si elle veut, puis la valide ou la refuse. \
                Sert surtout à l'import d'une charte : remplis les couleurs, les polices, le logo, le ton, \
                la voix et les règles que tu as lues dans la charte. Rend la réponse (fiche validée avec ses \
                corrections, ou refusée avec une remarque). Attend la personne sans limite de temps. \
                Règle du produit : tu proposes, tu n'imposes jamais ; si elle refuse, propose autre chose \
                au lieu d'insister.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "nom": {"type": "string", "maxLength": LONGUEUR_MAX, "description": "Nom de la marque."},
                    "couleurs": {
                        "type": "array", "maxItems": COULEURS_MAX,
                        "description": "Les couleurs de la charte.",
                        "items": {
                            "type": "object",
                            "properties": {
                                "nom": {"type": "string", "maxLength": LONGUEUR_MAX},
                                "hex": {"type": "string", "description": "Couleur en hexadécimal : #rgb ou #rrggbb."},
                                "role": {"type": "string", "enum": ROLES}
                            },
                            "required": ["nom", "hex", "role"],
                            "additionalProperties": false
                        }
                    },
                    "polices": {
                        "type": "array", "maxItems": POLICES_MAX,
                        "description": "Les polices de la charte.",
                        "items": {
                            "type": "object",
                            "properties": {
                                "famille": {"type": "string", "maxLength": LONGUEUR_MAX},
                                "usage": {"type": "string", "enum": USAGES},
                                "fichiers": {
                                    "type": "array", "maxItems": FICHIERS_POLICE_MAX,
                                    "items": {"type": "string", "maxLength": LONGUEUR_MAX},
                                    "description": "Fichiers de la police, chemins relatifs au dossier de la marque, sans « .. »."
                                }
                            },
                            "required": ["famille", "usage"],
                            "additionalProperties": false
                        }
                    },
                    "logo": {"type": "string", "maxLength": LONGUEUR_MAX, "description": "Chemin du logo, relatif au dossier de la marque, sans « .. »."},
                    "ton": {"type": "string", "maxLength": LONGUEUR_NOTE_MAX, "description": "Le ton de la marque, en quelques phrases."},
                    "voix": {
                        "type": "object",
                        "description": "Voix off de la marque.",
                        "properties": {
                            "fournisseur": {"type": "string", "maxLength": LONGUEUR_MAX},
                            "nom": {"type": "string", "maxLength": LONGUEUR_MAX}
                        },
                        "required": ["fournisseur", "nom"],
                        "additionalProperties": false
                    },
                    "regles": {
                        "type": "array", "maxItems": REGLES_MAX,
                        "description": "Les règles lues dans la charte, une phrase chacune.",
                        "items": {
                            "type": "object",
                            "properties": {
                                "texte": {"type": "string", "maxLength": LONGUEUR_MAX},
                                "document": {"type": "string", "maxLength": LONGUEUR_MAX, "description": "Document de la charte, chemin relatif au dossier de la marque."},
                                "page": {"type": "integer", "minimum": 1, "description": "Page du document."}
                            },
                            "required": ["texte"],
                            "additionalProperties": false
                        }
                    },
                    "note": {"type": "string", "maxLength": LONGUEUR_NOTE_MAX, "description": "Précision facultative sous la carte."}
                },
                "required": ["nom", "couleurs", "polices"],
                "additionalProperties": false
            }
        }),
        json!({
            "name": REGLE_PROPOSER,
            "description": "Après une correction de la personne qui semble durable (« jamais de rouge »), \
                lui demande « Je retiens ça pour la marque ? ». Si elle accepte, la règle est ajoutée à la \
                marque et vérifiée avant chaque rendu. Toujours soumis à l'accord de la personne, quel que \
                soit son niveau d'autonomie. \
                N'appelle pas cet outil pour une préférence propre à ce seul projet. Une seule proposition \
                par correction. Ne repropose pas une règle qu'elle a refusée. \
                Erreur si le projet n'a pas de marque. Attend la personne sans limite de temps.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "texte": {"type": "string", "maxLength": LONGUEUR_MAX, "description": "La règle en une phrase (ex. « Jamais de rouge »)."},
                    "raison": {"type": "string", "maxLength": LONGUEUR_NOTE_MAX, "description": "Ce qui t'a fait proposer cette règle (la correction de la personne)."}
                },
                "required": ["texte"],
                "additionalProperties": false
            }
        }),
    ]
}

/// Un chemin relatif au dossier de la marque : pas de `..`, pas de chemin absolu ni de lecteur.
fn chemin_relatif(
    obj: &Map<String, Value>,
    champ: &str,
    contexte: &str,
) -> Result<Option<String>, String> {
    let Some(chemin) = texte_optionnel(obj, champ, contexte, LONGUEUR_MAX)? else {
        return Ok(None);
    };
    valider_chemin(&chemin, champ, contexte)?;
    Ok(Some(chemin))
}

fn valider_chemin(chemin: &str, champ: &str, contexte: &str) -> Result<(), String> {
    let ok = !chemin.contains(['\\', '\0', ':'])
        && !chemin.ends_with('/')
        && chemin
            .split('/')
            .all(|s| !s.is_empty() && s != "." && s != "..");
    if ok {
        Ok(())
    } else {
        Err(format!(
            "{contexte} : « {champ} » doit être un chemin relatif au dossier de la marque, \
             sans « .. » ni « / » au début (ex. « logo.svg »). Reçu : « {chemin} »."
        ))
    }
}

/// `#rgb` ou `#rrggbb` (casse libre), rendu en `#rrggbb` minuscules.
fn normaliser_hex(brut: &str) -> Option<String> {
    let h = brut.trim().strip_prefix('#')?;
    if !h.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    match h.len() {
        3 => Some(format!(
            "#{}",
            h.chars()
                .flat_map(|c| [c, c])
                .collect::<String>()
                .to_lowercase()
        )),
        6 => Some(format!("#{}", h.to_lowercase())),
        _ => None,
    }
}

fn liste<'a>(
    obj: &'a Map<String, Value>,
    champ: &str,
    contexte: &str,
    max: usize,
) -> Result<&'a [Value], String> {
    match obj.get(champ) {
        None | Some(Value::Null) => Ok(&[]),
        Some(Value::Array(a)) if a.len() > max => Err(format!(
            "{contexte} : {} éléments dans « {champ} », c'est trop (au plus {max}).",
            a.len()
        )),
        Some(Value::Array(a)) => Ok(a),
        Some(_) => Err(format!("{contexte} : « {champ} » doit être une liste.")),
    }
}

fn element_objet(v: &Value, contexte: &str) -> Result<Map<String, Value>, String> {
    match v {
        Value::Object(o) => Ok(o.clone()),
        _ => Err(format!("{contexte} doit être un objet.")),
    }
}

fn decoder_couleur(v: &Value, ctx: &str) -> Result<Couleur, String> {
    let o = element_objet(v, ctx)?;
    inconnus(&o, &["nom", "hex", "role"], ctx)?;
    let nom = texte_requis(&o, "nom", ctx, LONGUEUR_MAX)?;
    let brut = texte_requis(&o, "hex", ctx, LONGUEUR_MAX)?;
    let hex = normaliser_hex(&brut).ok_or_else(|| {
        format!("{ctx} : « hex » doit être #rgb ou #rrggbb (ex. « #e9a23b »). Reçu : « {brut} ».")
    })?;
    let role = texte_requis(&o, "role", ctx, LONGUEUR_MAX)?;
    let role: RoleCouleur = serde_json::from_value(Value::String(role.clone()))
        .ok()
        .filter(|_| ROLES.contains(&role.as_str()))
        .ok_or_else(|| {
            format!(
                "{ctx} : « role » doit être l'un de {}. Reçu : « {role} ».",
                ROLES.join(", ")
            )
        })?;
    Ok(Couleur { nom, hex, role })
}

fn decoder_police(v: &Value, ctx: &str) -> Result<Police, String> {
    let o = element_objet(v, ctx)?;
    inconnus(&o, &["famille", "usage", "fichiers"], ctx)?;
    let famille = texte_requis(&o, "famille", ctx, LONGUEUR_MAX)?;
    let usage = texte_requis(&o, "usage", ctx, LONGUEUR_MAX)?;
    let usage: UsagePolice = serde_json::from_value(Value::String(usage.clone()))
        .ok()
        .filter(|_| USAGES.contains(&usage.as_str()))
        .ok_or_else(|| {
            format!(
                "{ctx} : « usage » doit être l'un de {}. Reçu : « {usage} ».",
                USAGES.join(", ")
            )
        })?;
    let mut fichiers = Vec::new();
    for (i, f) in liste(&o, "fichiers", ctx, FICHIERS_POLICE_MAX)?
        .iter()
        .enumerate()
    {
        let ctx_f = format!("{ctx}, fichier {}", i + 1);
        let chemin = f
            .as_str()
            .map(str::trim)
            .filter(|c| !c.is_empty() && c.chars().count() <= LONGUEUR_MAX)
            .ok_or_else(|| {
                format!(
                    "{ctx_f} : doit être un chemin (texte) d'au plus {LONGUEUR_MAX} caractères."
                )
            })?;
        valider_chemin(chemin, "fichiers", &ctx_f)?;
        if !fichiers.iter().any(|x| x == chemin) {
            fichiers.push(chemin.to_string());
        }
    }
    Ok(Police {
        famille,
        usage,
        fichiers,
    })
}

fn decoder_regle_lue(v: &Value, ctx: &str) -> Result<RegleLue, String> {
    let o = element_objet(v, ctx)?;
    inconnus(&o, &["texte", "document", "page"], ctx)?;
    let page = match o.get("page") {
        None | Some(Value::Null) => None,
        Some(p) => Some(
            p.as_u64()
                .and_then(|n| u32::try_from(n).ok())
                .filter(|n| *n >= 1)
                .ok_or_else(|| format!("{ctx} : « page » doit être un entier, 1 ou plus."))?,
        ),
    };
    Ok(RegleLue {
        texte: texte_requis(&o, "texte", ctx, LONGUEUR_MAX)?,
        document: chemin_relatif(&o, "document", ctx)?,
        page,
    })
}

/// Décode `marque_proposer`.
pub fn decoder_marque(arguments: &Value) -> Result<PropositionMarque, String> {
    const C: &str = "marque_proposer";
    let obj = objet(arguments, C)?;
    inconnus(
        obj,
        &[
            "nom", "couleurs", "polices", "logo", "ton", "voix", "regles", "note",
        ],
        C,
    )?;
    let nom = texte_requis(obj, "nom", C, LONGUEUR_MAX)?;
    let couleurs = liste(obj, "couleurs", C, COULEURS_MAX)?
        .iter()
        .enumerate()
        .map(|(i, v)| decoder_couleur(v, &format!("{C}, couleur {}", i + 1)))
        .collect::<Result<Vec<_>, _>>()?;
    let polices = liste(obj, "polices", C, POLICES_MAX)?
        .iter()
        .enumerate()
        .map(|(i, v)| decoder_police(v, &format!("{C}, police {}", i + 1)))
        .collect::<Result<Vec<_>, _>>()?;
    let regles = liste(obj, "regles", C, REGLES_MAX)?
        .iter()
        .enumerate()
        .map(|(i, v)| decoder_regle_lue(v, &format!("{C}, règle {}", i + 1)))
        .collect::<Result<Vec<_>, _>>()?;
    let voix = match obj.get("voix") {
        None | Some(Value::Null) => None,
        Some(v) => {
            let ctx = format!("{C}, voix");
            let o = element_objet(v, &ctx)?;
            inconnus(&o, &["fournisseur", "nom"], &ctx)?;
            Some(Voix {
                fournisseur: texte_requis(&o, "fournisseur", &ctx, LONGUEUR_MAX)?,
                nom: texte_requis(&o, "nom", &ctx, LONGUEUR_MAX)?,
            })
        }
    };
    Ok(PropositionMarque {
        nom,
        couleurs,
        polices,
        logo: chemin_relatif(obj, "logo", C)?,
        ton: texte_optionnel(obj, "ton", C, LONGUEUR_NOTE_MAX)?,
        voix,
        regles,
        note: texte_optionnel(obj, "note", C, LONGUEUR_NOTE_MAX)?,
    })
}

/// Décode `regle_proposer`.
pub fn decoder_regle(arguments: &Value) -> Result<DemandeRegle, String> {
    const C: &str = "regle_proposer";
    let obj = objet(arguments, C)?;
    inconnus(obj, &["texte", "raison"], C)?;
    Ok(DemandeRegle {
        texte: texte_requis(obj, "texte", C, LONGUEUR_MAX)?,
        raison: texte_optionnel(obj, "raison", C, LONGUEUR_NOTE_MAX)?,
    })
}

impl PropositionMarque {
    /// Résumé en une ligne, pour dire à l'agent ce que la personne a retenu.
    fn resume(&self) -> String {
        let couleurs = self
            .couleurs
            .iter()
            .map(|c| format!("{} {}", c.nom, c.hex))
            .collect::<Vec<_>>()
            .join(", ");
        let polices = self
            .polices
            .iter()
            .map(|p| p.famille.clone())
            .collect::<Vec<_>>()
            .join(", ");
        let mut parties = vec![
            format!("nom « {} »", self.nom),
            format!("couleurs : {}", vide_si(&couleurs)),
            format!("polices : {}", vide_si(&polices)),
        ];
        if let Some(l) = &self.logo {
            parties.push(format!("logo : {l}"));
        }
        if let Some(t) = &self.ton {
            parties.push(format!("ton : {t}"));
        }
        if let Some(v) = &self.voix {
            parties.push(format!("voix : {} ({})", v.nom, v.fournisseur));
        }
        if !self.regles.is_empty() {
            let r = self
                .regles
                .iter()
                .map(|r| format!("« {} »", r.texte))
                .collect::<Vec<_>>()
                .join(", ");
            parties.push(format!("règles : {r}"));
        }
        parties.join(" ; ")
    }
}

fn vide_si(t: &str) -> &str {
    if t.is_empty() {
        "aucune"
    } else {
        t
    }
}

impl ReponseMarque {
    /// Le texte rendu à l'agent.
    pub fn texte(&self) -> String {
        let remarque = self
            .remarque
            .as_deref()
            .map(str::trim)
            .filter(|r| !r.is_empty());
        if self.validee {
            let mut t = match &self.fiche {
                Some(f) => format!(
                    "La personne a validé la fiche (avec ses corrections : {}).",
                    f.resume()
                ),
                None => "La personne a validé la fiche telle que tu l'as proposée.".to_string(),
            };
            if let Some(r) = remarque {
                t.push_str(&format!(" Remarque : {r}"));
            }
            t
        } else {
            match remarque {
                Some(r) => format!(
                    "La personne n'a pas validé la fiche. Remarque : {r} Propose autre chose sans insister."
                ),
                None => "La personne n'a pas validé la fiche. Propose autre chose sans insister."
                    .to_string(),
            }
        }
    }
}

impl ReponseRegle {
    /// Le texte rendu à l'agent.
    pub fn texte(&self) -> String {
        if !self.retenue {
            return "La personne n'a pas retenu cette règle. Ne la repropose pas.".to_string();
        }
        match self
            .texte
            .as_deref()
            .map(str::trim)
            .filter(|t| !t.is_empty())
        {
            Some(t) => format!("La personne a retenu la règle, retouchée : « {t} »."),
            None => "La personne a retenu la règle telle que tu l'as proposée.".to_string(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::outils::AppelOutil;

    fn marque_valide() -> Value {
        json!({
            "nom": "Atelier Nord",
            "couleurs": [
                {"nom": "Tungstène", "hex": "#E9A", "role": "accent"},
                {"nom": "Graphite", "hex": "#141110", "role": "fond"}
            ],
            "polices": [{"famille": "Syne", "usage": "titres", "fichiers": ["polices/Syne.woff2"]}],
            "logo": "logo.svg",
            "ton": "Direct et chaleureux.",
            "voix": {"fournisseur": "elevenlabs", "nom": "Ash"},
            "regles": [{"texte": "Jamais de rouge", "document": "charte/charte.pdf", "page": 4}],
            "note": "Lu dans la charte 2025."
        })
    }

    fn erreur(args: Value) -> String {
        AppelOutil::decoder(MARQUE_PROPOSER, &args).unwrap_err()
    }

    #[test]
    fn marque_lire_sans_argument() {
        assert_eq!(
            AppelOutil::decoder(MARQUE_LIRE, &Value::Null),
            Ok(AppelOutil::MarqueLire)
        );
        assert_eq!(
            AppelOutil::decoder(MARQUE_LIRE, &json!({})),
            Ok(AppelOutil::MarqueLire)
        );
        assert!(AppelOutil::decoder(MARQUE_LIRE, &json!({"x": 1})).is_err());
        assert_eq!(AppelOutil::MarqueLire.nom(), MARQUE_LIRE);
    }

    #[test]
    fn marque_proposer_valide_et_normalise() {
        let a = AppelOutil::decoder(MARQUE_PROPOSER, &marque_valide()).unwrap();
        let AppelOutil::MarqueProposer(m) = &a else {
            panic!("mauvais outil")
        };
        assert_eq!(m.couleurs[0].hex, "#ee99aa");
        assert_eq!(m.couleurs[1].hex, "#141110");
        assert_eq!(m.couleurs[0].role, RoleCouleur::Accent);
        assert_eq!(m.polices[0].usage, UsagePolice::Titres);
        assert_eq!(m.polices[0].fichiers, ["polices/Syne.woff2"]);
        assert_eq!(m.logo.as_deref(), Some("logo.svg"));
        assert_eq!(m.voix.as_ref().unwrap().nom, "Ash");
        assert_eq!(m.regles[0].page, Some(4));
        assert_eq!(a.nom(), MARQUE_PROPOSER);
        assert_eq!(AppelOutil::decoder(a.nom(), &a.arguments()).unwrap(), a);
    }

    #[test]
    fn marque_proposer_defauts() {
        let a = AppelOutil::decoder(
            MARQUE_PROPOSER,
            &json!({"nom": " M ", "couleurs": [], "polices": []}),
        )
        .unwrap();
        let AppelOutil::MarqueProposer(m) = &a else {
            panic!("mauvais outil")
        };
        assert_eq!(m.nom, "M");
        assert!(m.logo.is_none() && m.ton.is_none() && m.voix.is_none() && m.note.is_none());
        assert!(m.regles.is_empty());
        let p = AppelOutil::decoder(
            MARQUE_PROPOSER,
            &json!({"nom": "M", "couleurs": [], "polices": [{"famille": "Syne", "usage": "texte"}]}),
        )
        .unwrap();
        let AppelOutil::MarqueProposer(m) = p else {
            panic!("mauvais outil")
        };
        assert!(m.polices[0].fichiers.is_empty());
        assert!(AppelOutil::decoder(MARQUE_PROPOSER, &json!({})).is_err());
    }

    #[test]
    fn marque_proposer_refuse_champs_inconnus() {
        let mut a = marque_valide();
        a["couleur"] = json!(1);
        assert!(erreur(a).contains("champ inconnu « couleur »"));
        let mut a = marque_valide();
        a["couleurs"][0]["alpha"] = json!(1);
        assert!(erreur(a).contains("couleur 1"));
        let mut a = marque_valide();
        a["polices"][0]["poids"] = json!(1);
        assert!(erreur(a).contains("police 1"));
        let mut a = marque_valide();
        a["voix"]["langue"] = json!("fr");
        assert!(erreur(a).contains("voix"));
        let mut a = marque_valide();
        a["regles"][0]["id"] = json!("r1");
        assert!(erreur(a).contains("règle 1"));
    }

    #[test]
    fn marque_proposer_refuse_hex_et_roles_invalides() {
        for hex in ["rouge", "#12", "#12345", "#gggggg", "e9a23b", "#e9a23b00"] {
            let mut a = marque_valide();
            a["couleurs"][1]["hex"] = json!(hex);
            let e = erreur(a);
            assert!(
                e.contains("« hex »") && e.contains("#rrggbb"),
                "{hex} : {e}"
            );
        }
        let mut a = marque_valide();
        a["couleurs"][0]["role"] = json!("principal");
        let e = erreur(a);
        assert!(e.contains("fond, texte, accent, second, autre"), "{e}");
        let mut a = marque_valide();
        a["polices"][0]["usage"] = json!("corps");
        assert!(erreur(a).contains("titres, texte, autre"));
    }

    #[test]
    fn marque_proposer_bornes() {
        let couleur = json!({"nom": "c", "hex": "#fff", "role": "autre"});
        let mut a = marque_valide();
        a["couleurs"] = json!(vec![couleur; COULEURS_MAX + 1]);
        assert!(erreur(a).contains("trop"));
        let mut a = marque_valide();
        a["polices"] = json!(vec![
            json!({"famille": "f", "usage": "texte"});
            POLICES_MAX + 1
        ]);
        assert!(erreur(a).contains("trop"));
        let mut a = marque_valide();
        a["regles"] = json!(vec![json!({"texte": "r"}); REGLES_MAX + 1]);
        assert!(erreur(a).contains("trop"));
        let mut a = marque_valide();
        a["polices"][0]["fichiers"] = json!(vec!["a.woff2"; FICHIERS_POLICE_MAX + 1]);
        assert!(erreur(a).contains("trop"));
        let mut a = marque_valide();
        a["nom"] = json!("x".repeat(LONGUEUR_MAX + 1));
        assert!(erreur(a).contains("dépasse"));
        let mut a = marque_valide();
        a["ton"] = json!("x".repeat(LONGUEUR_NOTE_MAX + 1));
        assert!(erreur(a).contains("dépasse"));
        let mut a = marque_valide();
        a["regles"][0]["texte"] = json!("");
        assert!(erreur(a).contains("vide"));
        let mut a = marque_valide();
        a["regles"][0]["page"] = json!(0);
        assert!(erreur(a).contains("page"));
        let mut a = marque_valide();
        a["voix"] = json!({"fournisseur": "x"});
        assert!(erreur(a).contains("obligatoire"));
    }

    #[test]
    fn marque_proposer_refuse_les_chemins_hors_de_la_marque() {
        for chemin in [
            "../logo.svg",
            "a/../../b",
            "/etc/passwd",
            "a\\b",
            "C:/x.svg",
            "./a",
            "a//b",
        ] {
            let mut a = marque_valide();
            a["logo"] = json!(chemin);
            assert!(erreur(a).contains("chemin relatif"), "logo {chemin}");
            let mut a = marque_valide();
            a["polices"][0]["fichiers"] = json!([chemin]);
            assert!(erreur(a).contains("chemin relatif"), "police {chemin}");
            let mut a = marque_valide();
            a["regles"][0]["document"] = json!(chemin);
            assert!(erreur(a).contains("chemin relatif"), "document {chemin}");
        }
    }

    #[test]
    fn regle_proposer_valide_et_invalide() {
        let a = AppelOutil::decoder(
            REGLE_PROPOSER,
            &json!({"texte": " Jamais de rouge ", "raison": "Elle a retiré le rouge deux fois."}),
        )
        .unwrap();
        assert_eq!(
            a,
            AppelOutil::RegleProposer(DemandeRegle {
                texte: "Jamais de rouge".into(),
                raison: Some("Elle a retiré le rouge deux fois.".into())
            })
        );
        assert_eq!(AppelOutil::decoder(a.nom(), &a.arguments()).unwrap(), a);
        let b = AppelOutil::decoder(REGLE_PROPOSER, &json!({"texte": "t"})).unwrap();
        assert_eq!(AppelOutil::decoder(b.nom(), &b.arguments()).unwrap(), b);
        for mauvais in [
            json!({}),
            json!({"texte": ""}),
            json!({"texte": "x".repeat(LONGUEUR_MAX + 1)}),
            json!({"texte": "t", "autre": 1}),
            json!({"texte": 3}),
        ] {
            assert!(
                AppelOutil::decoder(REGLE_PROPOSER, &mauvais).is_err(),
                "{mauvais}"
            );
        }
    }

    #[test]
    fn texte_reponse_marque() {
        let ok = ReponseMarque {
            validee: true,
            fiche: None,
            remarque: None,
        };
        assert!(ok.texte().contains("validé la fiche telle que"));
        let fiche = match AppelOutil::decoder(MARQUE_PROPOSER, &marque_valide()).unwrap() {
            AppelOutil::MarqueProposer(m) => m,
            _ => unreachable!(),
        };
        let corrigee = ReponseMarque {
            validee: true,
            fiche: Some(fiche),
            remarque: Some("Le logo est le bon.".into()),
        };
        let t = corrigee.texte();
        assert!(
            t.starts_with("La personne a validé la fiche (avec ses corrections : "),
            "{t}"
        );
        assert!(
            t.contains("Tungstène #ee99aa") && t.contains("Syne") && t.contains("Jamais de rouge")
        );
        assert!(t.ends_with("Remarque : Le logo est le bon."));
        let non = ReponseMarque {
            validee: false,
            fiche: None,
            remarque: Some("Ce n'est pas la bonne charte.".into()),
        };
        assert_eq!(
            non.texte(),
            "La personne n'a pas validé la fiche. Remarque : Ce n'est pas la bonne charte. Propose autre chose sans insister."
        );
        let sans = ReponseMarque {
            validee: false,
            fiche: None,
            remarque: Some("  ".into()),
        };
        assert!(sans.texte().ends_with("Propose autre chose sans insister."));
    }

    #[test]
    fn texte_reponse_regle() {
        let r = |retenue, texte: Option<&str>| ReponseRegle {
            retenue,
            texte: texte.map(String::from),
        };
        assert!(r(true, None).texte().contains("telle que tu l'as proposée"));
        assert!(r(true, Some("Pas de rouge vif"))
            .texte()
            .contains("« Pas de rouge vif »"));
        assert!(r(false, None).texte().contains("Ne la repropose pas"));
    }

    #[test]
    fn definitions_des_marques() {
        let d = definitions();
        let noms: Vec<_> = d.iter().map(|o| o["name"].as_str().unwrap()).collect();
        assert_eq!(noms, [MARQUE_LIRE, MARQUE_PROPOSER, REGLE_PROPOSER]);
        assert_eq!(
            d[1]["inputSchema"]["required"],
            json!(["nom", "couleurs", "polices"])
        );
    }
}
