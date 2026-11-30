//! Protocole OpenRouter : `POST <adresse_base>/api/v1/chat/completions`, en-tête
//! `Authorization: Bearer <clé>`. Format fixe : la table `entrees` n'est pas utilisée. `adresse_base` =
//! `https://openrouter.ai` (sans `/api/v1`).
//!
//! Génération d'image : `modalities = ["image","text"]`, `image_config.aspect_ratio` si un format est
//! demandé, images de référence en parties `image_url` (URL de données). La réponse porte l'image dans
//! `choices[0].message.images[].image_url.url` (URL de données). Le coût réel vient de `usage.cost`
//! (dollars), demandé par `usage: { include: true }` ; absent, `cout_reel` reste `None`.

use serde_json::{json, Value};

use super::{telecharger_resultat, Contexte, EnTetes};
use crate::description::Usage;
use crate::generation::{lire_image, url_de_donnees, ErreurGeneration, Etape, Resultat};
use champ_core::budget::Montant;

pub(crate) fn en_tetes(cle: &str) -> EnTetes {
    vec![("Authorization", format!("Bearer {cle}"))]
}

pub(crate) fn corps(ctx: &Contexte<'_>) -> Result<Value, ErreurGeneration> {
    if ctx.modele.usage != Usage::Image {
        return Err(ErreurGeneration::Demande(format!(
            "OpenRouter ne fait ici que l'usage « image » (pas « {} »)",
            ctx.modele.usage.nom()
        )));
    }
    let d = ctx.demande;
    let contenu = if d.images.is_empty() {
        json!(d.texte)
    } else {
        let mut parties = vec![json!({ "type": "text", "text": d.texte })];
        for chemin in &d.images {
            let (mime, octets) = lire_image(chemin)?;
            parties.push(json!({ "type": "image_url", "image_url": { "url": url_de_donnees(mime, &octets) } }));
        }
        Value::Array(parties)
    };
    let mut corps = json!({
        "model": ctx.modele.id,
        "messages": [{ "role": "user", "content": contenu }],
        "modalities": ["image", "text"],
        "usage": { "include": true }
    });
    if let Some(f) = &d.format {
        corps["image_config"] = json!({ "aspect_ratio": f });
    }
    Ok(corps)
}

pub(crate) fn generer(ctx: &mut Contexte<'_>) -> Result<Resultat, ErreurGeneration> {
    let corps = corps(ctx)?;
    ctx.verifier_annulation()?;
    let url = format!("{}/api/v1/chat/completions", ctx.base());
    ctx.avancer(Etape::EnCours { pourcent: None });
    let r = ctx.http.exiger_succes(ctx.http.poster_json(
        &url,
        &en_tetes(ctx.http.cle()),
        &corps,
    )?)?;
    // OpenRouter peut rendre 200 avec un objet `error`.
    if let Some(e) = r.json.get("error").filter(|e| !e.is_null()) {
        return Err(ErreurGeneration::Refus {
            fournisseur: ctx.fournisseur.nom.clone(),
            statut: 200,
            detail: ctx.http.nettoyer(
                e.get("message")
                    .and_then(Value::as_str)
                    .unwrap_or("erreur sans message"),
            ),
        });
    }
    let image = r
        .json
        .pointer("/choices/0/message/images/0/image_url/url")
        .and_then(Value::as_str)
        .ok_or_else(|| ctx.http.inattendue("pas d'image dans la réponse"))?
        .to_string();
    let cout = r
        .json
        .pointer("/usage/cost")
        .and_then(Value::as_f64)
        .map(Montant::depuis_dollars);
    telecharger_resultat(ctx, &image, cout, None)
}
