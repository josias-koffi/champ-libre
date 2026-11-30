//! Les protocoles : le code qui parle à chaque fournisseur (fal, Gemini, OpenRouter).
//!
//! Un fichier de description nomme son protocole (`protocole = "fal"`) ; ce module en fait des appels.
//! Pour ajouter un fournisseur qui parle l'un de ces protocoles, il suffit d'un fichier TOML. Voir
//! `description.rs` pour la table `entrees` (fal) et un fichier fal complet.
//!
//! - [`fal`] : file d'attente (`adresse_base` = `https://queue.fal.run`).
//! - [`gemini`] : `adresse_base` = `https://generativelanguage.googleapis.com` ; modèles `usage = "voix"`
//!   (TTS, rendu en WAV) et `usage = "image"`.
//! - [`openrouter`] : `adresse_base` = `https://openrouter.ai` ; modèles `usage = "image"`.

pub mod fal;
pub mod gemini;
pub mod openrouter;

use std::io::Read;
use std::time::Duration;

use serde_json::Value;

use crate::description::{Fournisseur, Modele};
use crate::generation::{
    copier_flux, ecrire_octets, extension_de_url, extension_du_mime, extension_par_defaut,
    lire_url_de_donnees, mime_de_extension, Annulation, Avancement, DemandeGeneration,
    ErreurGeneration, Etape, Reglages, Resultat,
};

/// Tout ce dont un protocole a besoin pour une génération.
pub(crate) struct Contexte<'a> {
    pub fournisseur: &'a Fournisseur,
    pub modele: &'a Modele,
    pub demande: &'a DemandeGeneration,
    pub destination: &'a std::path::Path,
    pub suivi: &'a mut dyn FnMut(Avancement),
    pub annulation: &'a Annulation,
    pub reglages: &'a Reglages,
    pub http: Http,
}

impl Contexte<'_> {
    pub fn avancer(&mut self, etape: Etape) {
        (self.suivi)(Avancement::nouveau(etape));
    }

    pub fn base(&self) -> &str {
        self.fournisseur.adresse_base.trim_end_matches('/')
    }

    pub fn verifier_annulation(&self) -> Result<(), ErreurGeneration> {
        if self.annulation.est_annulee() {
            Err(ErreurGeneration::Annulee)
        } else {
            Ok(())
        }
    }
}

pub(crate) struct Reponse {
    pub statut: u16,
    pub json: Value,
    pub texte: String,
}

/// Client HTTP d'une génération. Garde la clé pour la retirer de tout message.
pub(crate) struct Http {
    agent: ureq::Agent,
    cle: String,
    fournisseur: String,
}

const LIMITE_REPONSE: u64 = 256 * 1024 * 1024;

pub(crate) type EnTetes = Vec<(&'static str, String)>;

impl Http {
    pub fn nouveau(fournisseur: &Fournisseur, cle: &str, reglages: &Reglages) -> Http {
        let agent = ureq::Agent::config_builder()
            .timeout_connect(Some(reglages.delai_connexion))
            .timeout_recv_response(Some(reglages.delai_reponse))
            .timeout_per_read(Some(reglages.delai_reponse.max(Duration::from_secs(30))))
            .max_redirects(5)
            .http_status_as_error(false)
            .build()
            .new_agent();
        Http {
            agent,
            cle: cle.to_string(),
            fournisseur: fournisseur.nom.clone(),
        }
    }

    pub fn cle(&self) -> &str {
        &self.cle
    }

    /// Retire la clé d'un texte venu du réseau ou d'une erreur.
    pub fn nettoyer(&self, texte: &str) -> String {
        let t = if self.cle.is_empty() {
            texte.to_string()
        } else {
            texte.replace(&self.cle, "***")
        };
        let mut court: String = t.chars().take(300).collect();
        if t.chars().count() > 300 {
            court.push('…');
        }
        court
    }

    fn erreur_reseau(&self, e: ureq::Error) -> ErreurGeneration {
        ErreurGeneration::Reseau {
            fournisseur: self.fournisseur.clone(),
            detail: self.nettoyer(&e.to_string()),
        }
    }

    fn lire(&self, mut r: ureq::http::Response<ureq::Body>) -> Result<Reponse, ErreurGeneration> {
        let statut = r.status().as_u16();
        let mut octets = Vec::new();
        r.body_mut()
            .as_reader()
            .take(LIMITE_REPONSE)
            .read_to_end(&mut octets)
            .map_err(|e| ErreurGeneration::Reseau {
                fournisseur: self.fournisseur.clone(),
                detail: self.nettoyer(&e.to_string()),
            })?;
        let texte = String::from_utf8_lossy(&octets).into_owned();
        let json = serde_json::from_str(&texte).unwrap_or(Value::Null);
        Ok(Reponse {
            statut,
            json,
            texte,
        })
    }

    pub fn obtenir(&self, url: &str, en_tetes: &EnTetes) -> Result<Reponse, ErreurGeneration> {
        let mut req = self.agent.get(url);
        for (k, v) in en_tetes {
            req = req.header(*k, v.as_str());
        }
        self.lire(req.call().map_err(|e| self.erreur_reseau(e))?)
    }

    pub fn poster_json(
        &self,
        url: &str,
        en_tetes: &EnTetes,
        corps: &Value,
    ) -> Result<Reponse, ErreurGeneration> {
        let octets =
            serde_json::to_vec(corps).map_err(|e| ErreurGeneration::Demande(e.to_string()))?;
        let mut req = self
            .agent
            .post(url)
            .header("Content-Type", "application/json");
        for (k, v) in en_tetes {
            req = req.header(*k, v.as_str());
        }
        self.lire(
            req.send(octets.as_slice())
                .map_err(|e| self.erreur_reseau(e))?,
        )
    }

    pub fn put_vide(&self, url: &str, en_tetes: &EnTetes) -> Result<Reponse, ErreurGeneration> {
        let mut req = self.agent.put(url);
        for (k, v) in en_tetes {
            req = req.header(*k, v.as_str());
        }
        self.lire(req.send_empty().map_err(|e| self.erreur_reseau(e))?)
    }

    /// Message du serveur, nettoyé de la clé.
    pub fn detail(&self, r: &Reponse) -> String {
        let j = &r.json;
        let brut = j
            .pointer("/error/message")
            .and_then(Value::as_str)
            .or_else(|| j.get("error").and_then(Value::as_str))
            .or_else(|| j.get("detail").and_then(Value::as_str))
            .or_else(|| j.pointer("/detail/0/msg").and_then(Value::as_str))
            .or_else(|| j.get("message").and_then(Value::as_str))
            .unwrap_or(r.texte.as_str());
        self.nettoyer(brut.trim())
    }

    /// Transforme une réponse en échec (statut hors 2xx) dans l'erreur qui convient.
    pub fn erreur_statut(&self, r: &Reponse) -> ErreurGeneration {
        let fournisseur = self.fournisseur.clone();
        let detail = self.detail(r);
        let bas = r.texte.to_lowercase();
        let contenu = [
            "content_policy",
            "moderation",
            "flagged",
            "safety",
            "blocked",
        ]
        .iter()
        .any(|m| bas.contains(m));
        match r.statut {
            400 | 403 | 422 if contenu => ErreurGeneration::ContenuRefuse {
                fournisseur,
                detail,
            },
            401 | 403 => ErreurGeneration::CleRefusee { fournisseur },
            400 if bas.contains("api key") || bas.contains("api_key") => {
                ErreurGeneration::CleRefusee { fournisseur }
            }
            402 | 429 => ErreurGeneration::Limite {
                fournisseur,
                detail,
            },
            statut => ErreurGeneration::Refus {
                fournisseur,
                statut,
                detail,
            },
        }
    }

    pub fn exiger_succes(&self, r: Reponse) -> Result<Reponse, ErreurGeneration> {
        if (200..300).contains(&r.statut) {
            Ok(r)
        } else {
            Err(self.erreur_statut(&r))
        }
    }

    pub fn inattendue(&self, detail: &str) -> ErreurGeneration {
        ErreurGeneration::ReponseInattendue {
            fournisseur: self.fournisseur.clone(),
            detail: self.nettoyer(detail),
        }
    }

    /// Télécharge un fichier **sans envoyer la clé**.
    fn flux(&self, url: &str) -> Result<ureq::http::Response<ureq::Body>, ErreurGeneration> {
        let r = self
            .agent
            .get(url)
            .call()
            .map_err(|e| self.erreur_reseau(e))?;
        if !r.status().is_success() {
            return Err(ErreurGeneration::Reseau {
                fournisseur: self.fournisseur.clone(),
                detail: format!(
                    "le téléchargement du fichier a répondu {}",
                    r.status().as_u16()
                ),
            });
        }
        Ok(r)
    }
}

/// Écrit le résultat à partir d'une URL (https, ou URL de données) : en flux dans `.partiel`, puis renommé.
pub(crate) fn telecharger_resultat(
    ctx: &mut Contexte<'_>,
    url: &str,
    cout_reel: Option<champ_core::budget::Montant>,
    identifiant_tache: Option<String>,
) -> Result<Resultat, ErreurGeneration> {
    ctx.verifier_annulation()?;
    ctx.avancer(Etape::Telechargement);
    let (fichier, ext, mime) = if url.starts_with("data:") {
        let (mime, octets) = lire_url_de_donnees(url).map_err(|e| ctx.http.inattendue(&e))?;
        let ext = extension_du_mime(&mime).unwrap_or(extension_par_defaut(ctx.modele.usage));
        (
            ecrire_octets(ctx.destination, ext, &octets)?,
            ext.to_string(),
            mime,
        )
    } else {
        if !(url.starts_with("https://") || url.starts_with("http://")) {
            return Err(ctx
                .http
                .inattendue("l'adresse du fichier n'est pas une URL web"));
        }
        let mut reponse = ctx.http.flux(url)?;
        let mime_recu = reponse
            .headers()
            .get("content-type")
            .and_then(|v| v.to_str().ok())
            .map(|v| {
                v.split(';')
                    .next()
                    .unwrap_or("")
                    .trim()
                    .to_ascii_lowercase()
            })
            .unwrap_or_default();
        let ext = extension_du_mime(&mime_recu)
            .map(str::to_string)
            .or_else(|| extension_de_url(url))
            .unwrap_or_else(|| extension_par_defaut(ctx.modele.usage).to_string());
        let mime = if mime_recu.is_empty() || mime_recu == "application/octet-stream" {
            mime_de_extension(&ext).to_string()
        } else {
            mime_recu
        };
        let mut lecteur = reponse.body_mut().as_reader();
        let fichier = copier_flux(&mut lecteur, ctx.destination, &ext, ctx.annulation)?;
        (fichier, ext, mime)
    };
    Ok(Resultat {
        fichier,
        extension: ext,
        type_mime: mime,
        cout_reel,
        identifiant_tache,
    })
}
