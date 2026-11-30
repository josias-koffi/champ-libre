//! Protocole Gemini (Google AI Studio) : `POST <adresse_base>/v1beta/models/<modèle>:generateContent`,
//! en-tête `x-goog-api-key`. Format fixe : la table `entrees` n'est pas utilisée.
//!
//! - **Voix** : `generationConfig.responseModalities = ["AUDIO"]` et
//!   `speechConfig.voiceConfig.prebuiltVoiceConfig.voiceName` (voix de la demande, sinon la première de
//!   `parametres.voix`, sinon `Kore`). La réponse est du PCM 16 bits mono (24 kHz par défaut, ou le
//!   `rate=` du type MIME) en base64 : on l'emballe en **WAV**.
//! - **Image** : `responseModalities = ["TEXT","IMAGE"]`, format demandé dans
//!   `imageConfig.aspectRatio`, images de référence en `inlineData`. La réponse porte l'image en
//!   `inlineData` (base64).
//!
//! Appel unique et bloquant : pas de file, pas de coût réel rendu.

use serde_json::{json, Value};

use super::{Contexte, EnTetes};
use crate::description::Usage;
use crate::generation::{
    base64_decode, base64_encode, ecrire_octets, extension_du_mime, lire_image, pcm16_en_wav,
    ErreurGeneration, Etape, Resultat,
};

pub(crate) fn en_tetes(cle: &str) -> EnTetes {
    vec![("x-goog-api-key", cle.to_string())]
}

pub(crate) fn corps(ctx: &Contexte<'_>) -> Result<Value, ErreurGeneration> {
    let d = ctx.demande;
    let mut parties = vec![json!({ "text": d.texte })];
    match ctx.modele.usage {
        Usage::Voix => {
            let voix = d
                .voix
                .clone()
                .or_else(|| {
                    ctx.modele
                        .parametres
                        .voix
                        .as_ref()
                        .and_then(|v| v.first().cloned())
                })
                .unwrap_or_else(|| "Kore".to_string());
            Ok(json!({
                "contents": [{ "parts": parties }],
                "generationConfig": {
                    "responseModalities": ["AUDIO"],
                    "speechConfig": { "voiceConfig": { "prebuiltVoiceConfig": { "voiceName": voix } } }
                }
            }))
        }
        Usage::Image => {
            for chemin in &d.images {
                let (mime, octets) = lire_image(chemin)?;
                parties.push(
                    json!({ "inlineData": { "mimeType": mime, "data": base64_encode(&octets) } }),
                );
            }
            let mut config = json!({ "responseModalities": ["TEXT", "IMAGE"] });
            if let Some(f) = &d.format {
                config["imageConfig"] = json!({ "aspectRatio": f });
            }
            Ok(json!({ "contents": [{ "parts": parties }], "generationConfig": config }))
        }
        autre => Err(ErreurGeneration::Demande(format!(
            "Gemini ne fait pas l'usage « {} » ici",
            autre.nom()
        ))),
    }
}

pub(crate) fn generer(ctx: &mut Contexte<'_>) -> Result<Resultat, ErreurGeneration> {
    let corps = corps(ctx)?;
    ctx.verifier_annulation()?;
    let url = format!(
        "{}/v1beta/models/{}:generateContent",
        ctx.base(),
        ctx.modele.id.trim_matches('/')
    );
    ctx.avancer(Etape::EnCours { pourcent: None });
    let r = ctx.http.exiger_succes(ctx.http.poster_json(
        &url,
        &en_tetes(ctx.http.cle()),
        &corps,
    )?)?;
    ctx.verifier_annulation()?;

    if let Some(raison) = r
        .json
        .pointer("/promptFeedback/blockReason")
        .and_then(Value::as_str)
    {
        return Err(ErreurGeneration::ContenuRefuse {
            fournisseur: ctx.fournisseur.nom.clone(),
            detail: ctx.http.nettoyer(raison),
        });
    }
    let parties = r
        .json
        .pointer("/candidates/0/content/parts")
        .and_then(Value::as_array);
    let inline = parties.and_then(|ps| {
        ps.iter()
            .find_map(|p| p.get("inlineData").or_else(|| p.get("inline_data")))
    });
    let Some(inline) = inline else {
        let fin = r
            .json
            .pointer("/candidates/0/finishReason")
            .and_then(Value::as_str)
            .unwrap_or("");
        if ["SAFETY", "PROHIBITED_CONTENT", "IMAGE_SAFETY", "BLOCKLIST"].contains(&fin) {
            return Err(ErreurGeneration::ContenuRefuse {
                fournisseur: ctx.fournisseur.nom.clone(),
                detail: fin.to_string(),
            });
        }
        return Err(ctx
            .http
            .inattendue("pas de données audio ou image dans la réponse"));
    };
    let mime = inline
        .get("mimeType")
        .or_else(|| inline.get("mime_type"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let octets = base64_decode(inline.get("data").and_then(Value::as_str).unwrap_or(""))
        .map_err(|e| ctx.http.inattendue(&format!("base64 invalide : {e}")))?;
    if octets.is_empty() {
        return Err(ctx.http.inattendue("fichier vide dans la réponse"));
    }
    ctx.avancer(Etape::Telechargement);
    let (octets, ext, mime) = match ctx.modele.usage {
        Usage::Voix => {
            let hz = mime
                .split(';')
                .find_map(|p| p.trim().strip_prefix("rate="))
                .and_then(|v| v.parse::<u32>().ok())
                .unwrap_or(24_000);
            (pcm16_en_wav(&octets, hz), "wav", "audio/wav".to_string())
        }
        _ => {
            let ext = extension_du_mime(&mime).unwrap_or("png");
            let mime = if mime.starts_with("image/") {
                mime
            } else {
                "image/png".to_string()
            };
            (octets, ext, mime)
        }
    };
    let fichier = ecrire_octets(ctx.destination, ext, &octets)?;
    Ok(Resultat {
        fichier,
        extension: ext.to_string(),
        type_mime: mime,
        cout_reel: None,
        identifiant_tache: None,
    })
}
