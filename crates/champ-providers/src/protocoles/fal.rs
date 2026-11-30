//! Protocole fal : file d'attente `https://queue.fal.run`.
//!
//! 1. `POST <adresse_base>/<modèle>` avec les entrées du modèle (voir `Entrees`) → `request_id`,
//!    `status_url`, `response_url`, `cancel_url`.
//! 2. `GET status_url` à intervalle régulier : `IN_QUEUE` (avec `queue_position`), `IN_PROGRESS`,
//!    `COMPLETED` (avec `error` si la tâche a échoué).
//! 3. `GET response_url` : le résultat du modèle ; le fichier est à `sortie` (ex. `video.url`).
//! 4. Téléchargement du fichier, sans la clé.
//! 5. Annulation : `PUT cancel_url`.
//!
//! Les URL rendues par fal sont suivies seulement si elles sont chez `adresse_base` (la clé n'est jamais
//! envoyée ailleurs) ; sinon on les reconstruit (`<base>/<propriétaire>/<app>/requests/<id>`).
//! En-tête : `Authorization: Key <clé>`.

use std::time::Instant;

use serde_json::{json, Map, Value};

use super::{telecharger_resultat, Contexte, EnTetes};
use crate::description::{sortie_par_defaut, Modele};
use crate::generation::{
    lire_image, pause, url_de_donnees, valeur_a, DemandeGeneration, ErreurGeneration, Etape,
    Resultat,
};

pub(crate) fn en_tetes(cle: &str) -> EnTetes {
    vec![("Authorization", format!("Key {cle}"))]
}

/// Corps de la requête, d'après la table `entrees` du modèle (et les défauts de son usage).
pub(crate) fn corps(modele: &Modele, d: &DemandeGeneration) -> Result<Value, ErreurGeneration> {
    let e = modele.entrees.pour(modele.usage);
    let mut m = Map::new();
    for (k, v) in &e.fixes {
        m.insert(k.clone(), v.clone());
    }
    if let Some(n) = &e.prompt {
        m.insert(n.clone(), json!(d.texte));
    }
    if let (Some(c), Some(s)) = (&e.duree, d.duree_s) {
        m.insert(c.nom.clone(), c.forme.valeur(s));
    }
    if let (Some(n), Some(f)) = (&e.format, &d.format) {
        m.insert(n.clone(), json!(f));
    }
    if let (Some(n), Some(v)) = (&e.voix, &d.voix) {
        m.insert(n.clone(), json!(v));
    }
    if let (Some(n), Some(nb)) = (&e.nb_images, d.nb_images) {
        m.insert(n.clone(), json!(nb));
    }
    if !d.images.is_empty() && (e.image.is_some() || e.images.is_some()) {
        let mut urls = Vec::new();
        for chemin in &d.images {
            let (mime, octets) = lire_image(chemin)?;
            urls.push(url_de_donnees(mime, &octets));
        }
        if let Some(n) = &e.image {
            m.insert(n.clone(), json!(urls[0]));
        }
        if let Some(n) = &e.images {
            m.insert(n.clone(), json!(urls));
        }
    }
    Ok(Value::Object(m))
}

/// `<propriétaire>/<app>` d'un identifiant de modèle (fal ignore le reste du chemin pour la suite).
fn proprietaire_app(modele_id: &str) -> String {
    modele_id
        .trim_matches('/')
        .split('/')
        .take(2)
        .collect::<Vec<_>>()
        .join("/")
}

pub(crate) fn generer(ctx: &mut Contexte<'_>) -> Result<Resultat, ErreurGeneration> {
    let en_tetes = en_tetes(ctx.http.cle());
    let corps = corps(ctx.modele, ctx.demande)?;
    ctx.verifier_annulation()?;
    let base = ctx.base().to_string();
    let url = format!("{base}/{}", ctx.modele.id.trim_matches('/'));
    let r = ctx
        .http
        .exiger_succes(ctx.http.poster_json(&url, &en_tetes, &corps)?)?;
    let id = r
        .json
        .get("request_id")
        .and_then(Value::as_str)
        .ok_or_else(|| {
            ctx.http
                .inattendue("pas de request_id dans la réponse de la file")
        })?
        .to_string();
    let racine = format!("{base}/{}/requests/{id}", proprietaire_app(&ctx.modele.id));
    // On ne suit que les URL de fal chez `adresse_base`.
    let choisir = |champ: &str, defaut: String| -> String {
        r.json
            .get(champ)
            .and_then(Value::as_str)
            .filter(|u| u.starts_with(&format!("{base}/")))
            .map(str::to_string)
            .unwrap_or(defaut)
    };
    let url_etat = choisir("status_url", format!("{racine}/status"));
    let url_resultat = choisir("response_url", racine.clone());
    let url_annulation = choisir("cancel_url", format!("{racine}/cancel"));

    let debut = Instant::now();
    let mut dernier: Option<Etape> = None;
    loop {
        if ctx.annulation.est_annulee() {
            annuler(ctx, &url_annulation, &en_tetes);
            return Err(ErreurGeneration::Annulee);
        }
        let r = ctx
            .http
            .exiger_succes(ctx.http.obtenir(&url_etat, &en_tetes)?)?;
        let statut = r.json.get("status").and_then(Value::as_str).unwrap_or("");
        match statut {
            "IN_QUEUE" => {
                let etape = Etape::EnFile {
                    position: r
                        .json
                        .get("queue_position")
                        .and_then(Value::as_u64)
                        .map(|p| p as u32),
                };
                signaler(ctx, &mut dernier, etape);
            }
            "IN_PROGRESS" => signaler(ctx, &mut dernier, Etape::EnCours { pourcent: None }),
            "COMPLETED" => {
                if let Some(e) = r.json.get("error").filter(|e| !e.is_null()) {
                    let texte = e
                        .as_str()
                        .map(str::to_string)
                        .unwrap_or_else(|| e.to_string());
                    let detail = ctx.http.nettoyer(&texte);
                    let bas = texte.to_lowercase();
                    return Err(
                        if bas.contains("content_policy") || bas.contains("safety") {
                            ErreurGeneration::ContenuRefuse {
                                fournisseur: ctx.fournisseur.nom.clone(),
                                detail,
                            }
                        } else {
                            ErreurGeneration::Refus {
                                fournisseur: ctx.fournisseur.nom.clone(),
                                statut: 200,
                                detail,
                            }
                        },
                    );
                }
                break;
            }
            autre => {
                return Err(ctx
                    .http
                    .inattendue(&format!("état de tâche inconnu « {autre} »")))
            }
        }
        if debut.elapsed() >= ctx.reglages.delai_max {
            annuler(ctx, &url_annulation, &en_tetes);
            return Err(ErreurGeneration::DelaiDepasse {
                secondes: ctx.reglages.delai_max.as_secs(),
            });
        }
        if !pause(ctx.reglages.intervalle, ctx.annulation) {
            annuler(ctx, &url_annulation, &en_tetes);
            return Err(ErreurGeneration::Annulee);
        }
    }

    let resultat = ctx
        .http
        .exiger_succes(ctx.http.obtenir(&url_resultat, &en_tetes)?)?;
    let chemin = ctx
        .modele
        .sortie
        .clone()
        .unwrap_or_else(|| sortie_par_defaut(ctx.modele.usage).to_string());
    let fichier = valeur_a(&resultat.json, &chemin)
        .and_then(Value::as_str)
        .ok_or_else(|| {
            ctx.http.inattendue(&format!(
                "pas d'URL de fichier à « {chemin} » dans le résultat"
            ))
        })?
        .to_string();
    telecharger_resultat(ctx, &fichier, None, Some(id))
}

fn signaler(ctx: &mut Contexte<'_>, dernier: &mut Option<Etape>, etape: Etape) {
    if dernier.as_ref() != Some(&etape) {
        *dernier = Some(etape.clone());
        ctx.avancer(etape);
    }
}

/// Demande l'annulation (au mieux : l'échec n'empêche pas de rendre `Annulee`).
fn annuler(ctx: &Contexte<'_>, url: &str, en_tetes: &EnTetes) {
    let _ = ctx.http.put_vide(url, en_tetes);
}
