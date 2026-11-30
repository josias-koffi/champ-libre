//! Téléchargement HTTPS en flux, avec reprise (`Range`), annulation et vérification SHA-256.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::Path;
use std::thread;
use std::time::Duration;

use sha2::{Digest, Sha256};

use super::Annulation;

#[derive(Debug)]
pub(crate) enum ErreurReseau {
    /// Échec réseau ou réponse HTTP refusée.
    Echec(String),
    /// Le fichier n'existe pas à cette adresse (404, 410) : réessayer ne sert à rien (miroir pas encore publié).
    Introuvable(String),
    /// L'empreinte du fichier reçu ne correspond pas au manifeste (fichier supprimé).
    Empreinte,
    Annule,
}

/// Réglages du téléchargement ; les tests raccourcissent les délais.
#[derive(Debug, Clone)]
pub(crate) struct Reglages {
    pub essais: u32,
    pub pause: Duration,
    pub delai_connexion: Duration,
    /// Délai maximal sans recevoir un seul octet.
    pub delai_lecture: Duration,
}

impl Default for Reglages {
    fn default() -> Self {
        Self {
            essais: 4,
            pause: Duration::from_secs(2),
            delai_connexion: Duration::from_secs(20),
            delai_lecture: Duration::from_secs(30),
        }
    }
}

fn agent(r: &Reglages) -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_connect(Some(r.delai_connexion))
        .timeout_recv_response(Some(r.delai_lecture))
        .timeout_per_read(Some(r.delai_lecture))
        .max_redirects(10)
        // Les statuts 206 et 416 sont traités à la main.
        .http_status_as_error(false)
        .build()
        .new_agent()
}

pub(crate) fn sha256_fichier(chemin: &Path) -> io::Result<String> {
    let mut f = File::open(chemin)?;
    let mut h = Sha256::new();
    let mut tampon = vec![0u8; 256 * 1024];
    loop {
        let n = f.read(&mut tampon)?;
        if n == 0 {
            break;
        }
        h.update(&tampon[..n]);
    }
    Ok(h.finalize().iter().map(|o| format!("{o:02x}")).collect())
}

/// Télécharge `url` vers `partiel`, reprend si le fichier existe, vérifie le SHA-256.
///
/// `rapport(octets_du_fichier)` est appelé régulièrement avec la taille déjà reçue.
/// À la fin, le fichier `partiel` contient l'archive complète et vérifiée (c'est à l'appelant de le
/// renommer ou de le supprimer). En cas d'échec réseau, le fichier partiel est conservé pour une reprise.
pub(crate) fn telecharger(
    url: &str,
    partiel: &Path,
    taille_attendue: u64,
    sha256: &str,
    reglages: &Reglages,
    annulation: &Annulation,
    rapport: &mut dyn FnMut(u64),
) -> Result<(), ErreurReseau> {
    if let Some(p) = partiel.parent() {
        fs::create_dir_all(p).map_err(|e| ErreurReseau::Echec(e.to_string()))?;
    }
    let agent = agent(reglages);
    let mut derniere_erreur = String::from("aucune réponse");
    let mut essai = 0;
    while essai < reglages.essais {
        if annulation.est_annulee() {
            return Err(ErreurReseau::Annule);
        }
        let deja = fs::metadata(partiel).map(|m| m.len()).unwrap_or(0);
        if taille_attendue > 0 && deja > taille_attendue {
            let _ = fs::remove_file(partiel);
            continue;
        }
        let complet = taille_attendue > 0 && deja == taille_attendue;
        if !complet {
            essai += 1;
            match une_tentative(
                &agent,
                url,
                partiel,
                deja,
                taille_attendue,
                annulation,
                rapport,
            ) {
                Ok(()) => {}
                Err(ErreurReseau::Echec(e)) => {
                    derniere_erreur = e;
                    if essai < reglages.essais {
                        thread::sleep(reglages.pause);
                    }
                    continue;
                }
                Err(ErreurReseau::Introuvable(e)) => return Err(ErreurReseau::Echec(e)),
                Err(autre) => return Err(autre),
            }
        }
        // Fichier supposé complet : vérification.
        rapport(fs::metadata(partiel).map(|m| m.len()).unwrap_or(0));
        let obtenue = sha256_fichier(partiel).map_err(|e| ErreurReseau::Echec(e.to_string()))?;
        if obtenue.eq_ignore_ascii_case(sha256) {
            return Ok(());
        }
        let _ = fs::remove_file(partiel);
        return Err(ErreurReseau::Empreinte);
    }
    Err(ErreurReseau::Echec(derniere_erreur))
}

/// Essaie les adresses dans l'ordre (miroirs d'abord, origine en dernier) et s'arrête à la première
/// qui donne un fichier dont le SHA-256 est le bon. L'empreinte est vérifiée à chaque adresse : un
/// miroir qui sert un autre fichier est écarté comme une panne. Les adresses de repli n'ont droit
/// qu'à deux essais chacune, pour ne pas faire attendre quand un miroir est tombé.
pub(crate) fn telecharger_depuis(
    adresses: &[&str],
    partiel: &Path,
    taille_attendue: u64,
    sha256: &str,
    reglages: &Reglages,
    annulation: &Annulation,
    rapport: &mut dyn FnMut(u64),
) -> Result<(), ErreurReseau> {
    let mut derniere = ErreurReseau::Echec("aucune adresse".into());
    for (i, url) in adresses.iter().enumerate() {
        let dernier = i + 1 == adresses.len();
        let r = Reglages {
            essais: if dernier {
                reglages.essais
            } else {
                reglages.essais.min(2)
            },
            ..reglages.clone()
        };
        match telecharger(
            url,
            partiel,
            taille_attendue,
            sha256,
            &r,
            annulation,
            rapport,
        ) {
            Ok(()) => return Ok(()),
            Err(ErreurReseau::Annule) => return Err(ErreurReseau::Annule),
            Err(e) => derniere = e,
        }
    }
    Err(derniere)
}

/// Une requête (avec `Range` si `deja > 0`). `Ok` : le fichier est complet (selon la taille annoncée).
fn une_tentative(
    agent: &ureq::Agent,
    url: &str,
    partiel: &Path,
    deja: u64,
    taille_attendue: u64,
    annulation: &Annulation,
    rapport: &mut dyn FnMut(u64),
) -> Result<(), ErreurReseau> {
    let echec = |e: &dyn std::fmt::Display| ErreurReseau::Echec(e.to_string());
    let mut requete = agent.get(url);
    if deja > 0 {
        requete = requete.header("Range", format!("bytes={deja}-"));
    }
    let mut reponse = requete.call().map_err(|e| echec(&e))?;
    let statut = reponse.status().as_u16();
    let reprise = match statut {
        200 => false,
        206 => {
            // Le serveur doit reprendre exactement là où on s'est arrêtés.
            let debut = reponse
                .headers()
                .get("content-range")
                .and_then(|v| v.to_str().ok())
                .and_then(|v| v.strip_prefix("bytes "))
                .and_then(|v| v.split(['-', '/']).next())
                .and_then(|v| v.parse::<u64>().ok());
            if debut != Some(deja) {
                let _ = fs::remove_file(partiel);
                return Err(ErreurReseau::Echec("reprise refusée par le serveur".into()));
            }
            true
        }
        416 => {
            // Le fichier partiel ne correspond plus : on repart de zéro.
            let _ = fs::remove_file(partiel);
            return Err(ErreurReseau::Echec(
                "reprise impossible, nouveau départ".into(),
            ));
        }
        s @ (404 | 410) => {
            return Err(ErreurReseau::Introuvable(format!(
                "le serveur a répondu {s}"
            )));
        }
        s => {
            return Err(ErreurReseau::Echec(format!("le serveur a répondu {s}")));
        }
    };
    let mut fichier = if reprise {
        OpenOptions::new().append(true).open(partiel)
    } else {
        File::create(partiel)
    }
    .map_err(|e| echec(&e))?;
    let mut recus = if reprise { deja } else { 0 };
    let mut dernier_rapport = recus;
    let mut lecteur = reponse.body_mut().as_reader();
    let mut tampon = vec![0u8; 64 * 1024];
    loop {
        if annulation.est_annulee() {
            return Err(ErreurReseau::Annule);
        }
        let n = lecteur.read(&mut tampon).map_err(|e| echec(&e))?;
        if n == 0 {
            break;
        }
        fichier.write_all(&tampon[..n]).map_err(|e| echec(&e))?;
        recus += n as u64;
        if recus - dernier_rapport >= 256 * 1024 {
            dernier_rapport = recus;
            rapport(recus);
        }
    }
    fichier.flush().map_err(|e| echec(&e))?;
    if taille_attendue > 0 && recus < taille_attendue {
        return Err(ErreurReseau::Echec(format!(
            "connexion coupée après {recus} octets sur {taille_attendue}"
        )));
    }
    Ok(())
}
