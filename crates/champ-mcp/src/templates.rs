//! Outils de l'agent pour les templates : `template_lire`, `template_proposer`.
//!
//! Un template se propose, il ne s'impose jamais : `template_lire` donne la structure à suivre (et la
//! consigne de signaler ce qui ne rentre pas), `template_proposer` ouvre une carte où la personne relit,
//! corrige puis accepte ou refuse, quel que soit le niveau d'autonomie.

use champ_core::templates::{Emplacement, GenreEmplacement, Template};
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};

use crate::outils::{
    inconnus, objet, texte_optionnel, texte_requis, LONGUEUR_MAX, LONGUEUR_NOTE_MAX,
};

pub const TEMPLATE_LIRE: &str = "template_lire";
pub const TEMPLATE_PROPOSER: &str = "template_proposer";

/// Nombre maximal d'emplacements qu'on propose en une fois.
pub const EMPLACEMENTS_PROPOSES_MAX: usize = 50;

/// Ce que l'agent demande à `template_lire`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DemandeTemplateLire {
    /// Nom du dossier d'un autre template ; absent : le template du projet ouvert.
    pub template: Option<String>,
}

/// Un projet réussi que l'agent propose d'enregistrer comme template (données de la carte).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct PropositionTemplate {
    pub nom: String,
    pub description: String,
    /// Ce qui change d'une fois à l'autre.
    pub emplacements: Vec<Emplacement>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub notes: Option<String>,
}

/// Réponse de la personne : le template tel qu'elle l'a relu, ou un refus.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct ReponseTemplate {
    pub enregistre: bool,
    /// Le template avec les corrections de la personne (nom, description, emplacements, notes).
    #[serde(default)]
    #[cfg_attr(feature = "ts", ts(optional = nullable))]
    pub template: Option<PropositionTemplate>,
    /// Nom du dossier créé, rempli par Champ une fois le template enregistré.
    #[serde(default)]
    #[cfg_attr(feature = "ts", ts(optional = nullable))]
    pub dossier: Option<String>,
    /// Précision de la personne ou de Champ (aperçu absent, par exemple).
    #[serde(default)]
    #[cfg_attr(feature = "ts", ts(optional = nullable))]
    pub remarque: Option<String>,
}

/// Les deux définitions d'outils, à la suite des autres dans `tools/list`.
pub fn definitions() -> Vec<Value> {
    vec![
        json!({
            "name": TEMPLATE_LIRE,
            "description": "Lit le template dont le projet est parti : ce qu'on garde (la structure et la \
                charte des compositions), ce qui change emplacement par emplacement (texte, média ou durée, \
                et où le trouver dans scenes/) et les notes. À appeler au début d'un projet parti d'un \
                template, avant de modifier les compositions. Le template se suit, il ne se force pas : \
                ce qui ne rentre pas (un texte trop long, un média d'un autre format, une scène en plus), \
                signale-le à la personne au lieu de le forcer. Sans argument : le template du projet ouvert. \
                Avec « template » : lit un autre template du dossier de travail (nom de dossier). \
                « Le projet n'est pas parti d'un template » est une réponse possible : la liste des \
                templates disponibles suit, à proposer sans l'imposer.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "template": {"type": "string", "maxLength": LONGUEUR_MAX, "description": "Nom de dossier d'un autre template à lire (ex. « serie-formation »). Facultatif."}
                },
                "additionalProperties": false
            }
        }),
        json!({
            "name": TEMPLATE_PROPOSER,
            "description": "Propose d'enregistrer le projet courant comme template, pour la prochaine fois : \
                la personne relit le nom, la description et les emplacements sur une carte, les corrige si \
                elle veut, puis accepte ou refuse. Propose-le seulement quand le résultat plaît et pourrait \
                resservir, une fois ; ne le repropose pas s'il est refusé. Toujours soumis à l'accord de la \
                personne, quel que soit le niveau d'autonomie. Champ copie les compositions (scenes/) ; \
                toi, tu décris ce qui change d'une fois à l'autre (emplacements) : un identifiant stable, le \
                genre, ce qu'on y met, et où c'est (fichier relatif au template, puis un sélecteur, séparés \
                par une virgule, ex. « scenes/16x9/index.html, #titre »). Rend la réponse (template \
                enregistré avec ses corrections, ou refusé).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "nom": {"type": "string", "maxLength": LONGUEUR_MAX, "description": "Nom du template (ex. « Épisode de la formation »)."},
                    "description": {"type": "string", "maxLength": LONGUEUR_NOTE_MAX, "description": "Ce qu'est ce template et quand s'en servir, en une ou deux phrases."},
                    "emplacements": {
                        "type": "array",
                        "maxItems": EMPLACEMENTS_PROPOSES_MAX,
                        "description": "Ce qui change d'une fois à l'autre.",
                        "items": {
                            "type": "object",
                            "properties": {
                                "id": {"type": "string", "maxLength": LONGUEUR_MAX, "description": "Identifiant stable et unique (ex. « titre », « photo-1 »)."},
                                "genre": {"type": "string", "enum": ["texte", "media", "duree"]},
                                "description": {"type": "string", "maxLength": LONGUEUR_MAX, "description": "Ce qu'on met là, en une phrase (ex. « Titre de l'épisode, 40 caractères au plus »)."},
                                "ou": {"type": "string", "maxLength": LONGUEUR_MAX, "description": "Où c'est : fichier relatif au template, puis un sélecteur ou un attribut, séparés par une virgule (ex. « scenes/16x9/index.html, #titre »)."},
                                "exemple": {"type": "string", "maxLength": LONGUEUR_MAX, "description": "La valeur dans ce projet, pour donner l'ordre de grandeur. Facultatif."}
                            },
                            "required": ["id", "genre", "description", "ou"],
                            "additionalProperties": false
                        }
                    },
                    "notes": {"type": "string", "maxLength": LONGUEUR_NOTE_MAX, "description": "Conseils, pièges, ce qui a bien marché. Facultatif."}
                },
                "required": ["nom", "description", "emplacements"],
                "additionalProperties": false
            }
        }),
    ]
}

/// Décode `template_lire`.
pub fn decoder_lire(arguments: &Value) -> Result<DemandeTemplateLire, String> {
    let obj = objet(arguments, TEMPLATE_LIRE)?;
    inconnus(obj, &["template"], TEMPLATE_LIRE)?;
    Ok(DemandeTemplateLire {
        template: texte_optionnel(obj, "template", TEMPLATE_LIRE, LONGUEUR_MAX)?,
    })
}

fn decoder_emplacement(v: &Value, ctx: &str) -> Result<Emplacement, String> {
    let Value::Object(o) = v else {
        return Err(format!("{ctx} doit être un objet."));
    };
    inconnus(o, &["id", "genre", "description", "ou", "exemple"], ctx)?;
    let genre = texte_requis(o, "genre", ctx, LONGUEUR_MAX)?;
    let genre = match genre.as_str() {
        "texte" => GenreEmplacement::Texte,
        "media" => GenreEmplacement::Media,
        "duree" => GenreEmplacement::Duree,
        autre => {
            return Err(format!(
                "{ctx} : « genre » doit être texte, media ou duree. Reçu : « {autre} »."
            ))
        }
    };
    Ok(Emplacement {
        id: texte_requis(o, "id", ctx, LONGUEUR_MAX)?,
        genre,
        description: texte_requis(o, "description", ctx, LONGUEUR_MAX)?,
        ou: texte_requis(o, "ou", ctx, LONGUEUR_MAX)?,
        exemple: texte_optionnel(o, "exemple", ctx, LONGUEUR_MAX)?,
    })
}

/// Décode `template_proposer`, avec les règles de la fiche (`Template::valider`).
pub fn decoder_proposer(arguments: &Value) -> Result<PropositionTemplate, String> {
    const C: &str = TEMPLATE_PROPOSER;
    let obj: &Map<String, Value> = objet(arguments, C)?;
    inconnus(obj, &["nom", "description", "emplacements", "notes"], C)?;
    let nom = texte_requis(obj, "nom", C, LONGUEUR_MAX)?;
    let description = texte_requis(obj, "description", C, LONGUEUR_NOTE_MAX)?;
    let liste = match obj.get("emplacements") {
        None | Some(Value::Null) => {
            return Err(format!("{C} : le champ « emplacements » est obligatoire."))
        }
        Some(Value::Array(a)) if a.len() > EMPLACEMENTS_PROPOSES_MAX => {
            return Err(format!(
                "{C} : {} emplacements, c'est trop (au plus {EMPLACEMENTS_PROPOSES_MAX}).",
                a.len()
            ))
        }
        Some(Value::Array(a)) => a,
        Some(_) => return Err(format!("{C} : « emplacements » doit être une liste.")),
    };
    let mut emplacements = Vec::new();
    for (i, e) in liste.iter().enumerate() {
        emplacements.push(decoder_emplacement(
            e,
            &format!("{C}, emplacement {}", i + 1),
        )?);
    }
    let mut fiche = Template::nouveau(nom.clone());
    fiche.emplacements = emplacements.clone();
    if let Err(problemes) = fiche.valider() {
        return Err(format!("{C} : {}.", problemes.join(" ; ")));
    }
    Ok(PropositionTemplate {
        nom,
        description,
        emplacements,
        notes: texte_optionnel(obj, "notes", C, LONGUEUR_NOTE_MAX)?,
    })
}

impl ReponseTemplate {
    /// Le texte rendu à l'agent.
    pub fn texte(&self) -> String {
        let remarque = self
            .remarque
            .as_deref()
            .map(str::trim)
            .filter(|r| !r.is_empty());
        if !self.enregistre {
            return match remarque {
                Some(r) => format!(
                    "La personne n'enregistre pas ce template. Remarque : {r} Ne le repropose pas."
                ),
                None => {
                    "La personne n'enregistre pas ce template. Ne le repropose pas.".to_string()
                }
            };
        }
        let mut t = match (&self.template, &self.dossier) {
            (Some(p), Some(d)) => format!(
                "Template « {} » enregistré dans templates/{d} (avec les corrections de la personne : \
                 {} emplacement(s)).",
                p.nom,
                p.emplacements.len()
            ),
            (None, Some(d)) => format!("Template enregistré dans templates/{d}."),
            _ => "La personne a accepté d'enregistrer le template.".to_string(),
        };
        if let Some(r) = remarque {
            t.push_str(&format!(" {r}"));
        }
        t
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::outils::AppelOutil;

    fn valide() -> Value {
        json!({
            "nom": "Épisode",
            "description": "Un épisode de la formation.",
            "emplacements": [
                {"id": "titre", "genre": "texte", "description": "Titre", "ou": "scenes/16x9/index.html, #titre", "exemple": "Bienvenue"},
                {"id": "photo", "genre": "media", "description": "Photo", "ou": "scenes/16x9/index.html, #photo"}
            ],
            "notes": "Garder 40 caractères."
        })
    }

    #[test]
    fn lire_avec_et_sans_argument() {
        assert_eq!(
            AppelOutil::decoder(TEMPLATE_LIRE, &json!({})),
            Ok(AppelOutil::TemplateLire(DemandeTemplateLire {
                template: None
            }))
        );
        assert_eq!(
            AppelOutil::decoder(TEMPLATE_LIRE, &Value::Null),
            Ok(AppelOutil::TemplateLire(DemandeTemplateLire {
                template: None
            }))
        );
        let a = AppelOutil::decoder(TEMPLATE_LIRE, &json!({"template": "serie"})).unwrap();
        assert_eq!(
            AppelOutil::decoder(TEMPLATE_LIRE, &a.arguments()).unwrap(),
            a
        );
        assert_eq!(a.nom(), TEMPLATE_LIRE);
        let e = AppelOutil::decoder(TEMPLATE_LIRE, &json!({"x": 1})).unwrap_err();
        assert!(e.contains("champ inconnu « x »"), "{e}");
    }

    #[test]
    fn proposer_valide_et_aller_retour() {
        let a = AppelOutil::decoder(TEMPLATE_PROPOSER, &valide()).unwrap();
        let AppelOutil::TemplateProposer(p) = &a else {
            panic!("{a:?}")
        };
        assert_eq!(p.nom, "Épisode");
        assert_eq!(p.emplacements.len(), 2);
        assert_eq!(p.emplacements[0].genre, GenreEmplacement::Texte);
        assert_eq!(p.emplacements[0].exemple.as_deref(), Some("Bienvenue"));
        assert_eq!(p.emplacements[1].exemple, None);
        assert_eq!(
            AppelOutil::decoder(TEMPLATE_PROPOSER, &a.arguments()).unwrap(),
            a
        );
        assert_eq!(a.nom(), TEMPLATE_PROPOSER);
    }

    fn erreur(args: Value) -> String {
        AppelOutil::decoder(TEMPLATE_PROPOSER, &args).unwrap_err()
    }

    #[test]
    fn proposer_refuse_les_arguments_invalides() {
        let mut v = valide();
        v["emplacements"][0]["genre"] = json!("image");
        assert!(erreur(v).contains("texte, media ou duree"));

        let mut v = valide();
        v["emplacements"][1]["id"] = json!("titre");
        assert!(erreur(v).contains("« titre » est en double"));

        let mut v = valide();
        v["emplacements"][0]["ou"] = json!("../secret.html, #x");
        assert!(erreur(v).contains("chemin relatif"));

        let mut v = valide();
        v["emplacements"][0]["x"] = json!(1);
        assert!(erreur(v).contains("champ inconnu « x »"));

        let mut v = valide();
        v.as_object_mut().unwrap().remove("emplacements");
        assert!(erreur(v).contains("« emplacements » est obligatoire"));

        let mut v = valide();
        v.as_object_mut().unwrap().remove("description");
        assert!(erreur(v).contains("« description »"));

        let mut v = valide();
        v["emplacements"] = json!((0..51)
            .map(|i| json!({"id": format!("e{i}"), "genre": "texte", "description": "d", "ou": "scenes/a.html"}))
            .collect::<Vec<_>>());
        assert!(erreur(v).contains("c'est trop"));
    }

    #[test]
    fn reponse_en_texte() {
        let refus = ReponseTemplate {
            enregistre: false,
            template: None,
            dossier: None,
            remarque: None,
        };
        assert!(refus.texte().contains("Ne le repropose pas"));
        let ok = ReponseTemplate {
            enregistre: true,
            template: Some(decoder_proposer(&valide()).unwrap()),
            dossier: Some("episode".into()),
            remarque: Some("Pas d'aperçu.".into()),
        };
        let t = ok.texte();
        assert!(
            t.contains("templates/episode") && t.contains("2 emplacement"),
            "{t}"
        );
        assert!(t.contains("Pas d'aperçu."));
    }
}
