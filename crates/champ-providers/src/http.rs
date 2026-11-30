//! Petit client HTTP bloquant, pour le seul test de clé ([`crate::tester_cle`]) : une requête légère,
//! sans passer par le SDK. Il garde la clé pour la retirer de tout message.

use std::io::Read;
use std::time::Duration;

use serde_json::Value;

use crate::description::Fournisseur;
use crate::generation::ErreurGeneration;

const LIMITE_REPONSE: u64 = 1024 * 1024;

pub(crate) struct Reponse {
    pub statut: u16,
    pub json: Value,
    pub texte: String,
}

pub(crate) struct Http {
    agent: ureq::Agent,
    cle: String,
    fournisseur: String,
}

impl Http {
    pub fn nouveau(
        fournisseur: &Fournisseur,
        cle: &str,
        delai_connexion: Duration,
        delai_reponse: Duration,
    ) -> Http {
        let agent = ureq::Agent::config_builder()
            .timeout_connect(Some(delai_connexion))
            .timeout_recv_response(Some(delai_reponse))
            .timeout_per_read(Some(delai_reponse.max(Duration::from_secs(30))))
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

    /// Retire la clé d'un texte venu du réseau ou d'une erreur, et le raccourcit.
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

    fn reseau(&self, detail: &str) -> ErreurGeneration {
        ErreurGeneration::Reseau {
            fournisseur: self.fournisseur.clone(),
            detail: self.nettoyer(detail),
        }
    }

    pub fn obtenir(
        &self,
        url: &str,
        en_tetes: &[(&str, String)],
    ) -> Result<Reponse, ErreurGeneration> {
        let mut req = self.agent.get(url);
        for (k, v) in en_tetes {
            req = req.header(*k, v.as_str());
        }
        let mut r = req.call().map_err(|e| self.reseau(&e.to_string()))?;
        let statut = r.status().as_u16();
        let mut octets = Vec::new();
        r.body_mut()
            .as_reader()
            .take(LIMITE_REPONSE)
            .read_to_end(&mut octets)
            .map_err(|e| self.reseau(&e.to_string()))?;
        let texte = String::from_utf8_lossy(&octets).into_owned();
        let json = serde_json::from_str(&texte).unwrap_or(Value::Null);
        Ok(Reponse {
            statut,
            json,
            texte,
        })
    }

    /// Message du serveur, nettoyé de la clé.
    fn detail(&self, r: &Reponse) -> String {
        let j = &r.json;
        let brut = j
            .pointer("/error/message")
            .and_then(Value::as_str)
            .or_else(|| j.get("error").and_then(Value::as_str))
            .or_else(|| j.get("detail").and_then(Value::as_str))
            .or_else(|| j.get("message").and_then(Value::as_str))
            .unwrap_or(r.texte.as_str());
        self.nettoyer(brut.trim())
    }

    /// Transforme une réponse hors 2xx dans l'erreur qui convient.
    pub fn erreur_statut(&self, r: &Reponse) -> ErreurGeneration {
        let fournisseur = self.fournisseur.clone();
        let detail = self.detail(r);
        let bas = r.texte.to_lowercase();
        match r.statut {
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
}
