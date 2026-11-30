//! Le trait [`Moteur`] et un faux moteur déterministe pour les tests.

use std::sync::atomic::{AtomicUsize, Ordering};

use crate::{audio::FREQUENCE, Mot};

#[derive(Debug, thiserror::Error)]
#[error("{0}")]
pub struct ErreurMoteur(pub String);

/// Ce que rend un moteur pour un morceau : des mots aux temps relatifs au début du morceau.
#[derive(Debug, Clone, PartialEq)]
pub struct SortieMoteur {
    /// Langue détectée ou utilisée, si le moteur la connaît.
    pub langue: Option<String>,
    pub mots: Vec<Mot>,
}

/// Un moteur de transcription. Chaque appel part d'un contexte vierge.
pub trait Moteur: Send + Sync {
    /// Nom du modèle, noté dans la transcription.
    fn modele(&self) -> String;

    /// Transcrit un morceau d'audio PCM f32, 16 kHz, mono.
    fn transcrire(&self, audio: &[f32], langue: Option<&str>)
        -> Result<SortieMoteur, ErreurMoteur>;
}

/// Comportement du [`FauxMoteur`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModeFaux {
    /// Un mot par seconde d'audio.
    Normal,
    /// Une phrase répétée en boucle (hallucination), puis rien d'autre.
    Boucle,
    /// Un mot sur deux a une durée nulle.
    DureesNulles,
    /// Échoue au n-ième appel (à partir de 0).
    ErreurAuMorceau(usize),
}

/// Moteur de test : sans modèle, déterministe. Compte ses appels.
#[derive(Debug)]
pub struct FauxMoteur {
    mode: ModeFaux,
    appels: AtomicUsize,
}

impl FauxMoteur {
    pub fn new(mode: ModeFaux) -> Self {
        Self {
            mode,
            appels: AtomicUsize::new(0),
        }
    }

    /// Nombre d'appels à `transcrire` depuis la création.
    pub fn appels(&self) -> usize {
        self.appels.load(Ordering::SeqCst)
    }
}

impl Default for FauxMoteur {
    fn default() -> Self {
        Self::new(ModeFaux::Normal)
    }
}

fn mot(texte: String, debut_s: f64, fin_s: f64) -> Mot {
    Mot {
        texte,
        debut_s,
        fin_s,
        proba: 0.9,
    }
}

impl Moteur for FauxMoteur {
    fn modele(&self) -> String {
        "faux".into()
    }

    fn transcrire(
        &self,
        audio: &[f32],
        langue: Option<&str>,
    ) -> Result<SortieMoteur, ErreurMoteur> {
        let n = self.appels.fetch_add(1, Ordering::SeqCst);
        let secondes = audio.len() / FREQUENCE;
        let mots = match self.mode {
            ModeFaux::ErreurAuMorceau(cible) if cible == n => {
                return Err(ErreurMoteur(format!("échec simulé au morceau {n}")));
            }
            ModeFaux::Normal | ModeFaux::ErreurAuMorceau(_) => (0..secondes)
                .map(|k| mot(format!("m{k}"), k as f64, k as f64 + 0.9))
                .collect(),
            ModeFaux::DureesNulles => (0..secondes)
                .map(|k| {
                    let fin = if k % 2 == 1 { k as f64 } else { k as f64 + 0.9 };
                    mot(format!("m{k}"), k as f64, fin)
                })
                .collect(),
            ModeFaux::Boucle => {
                let phrase = ["Je", "suis", "en", "train", "de", "vous", "déranger."];
                (0..secondes)
                    .map(|k| {
                        mot(
                            phrase[k % phrase.len()].to_string(),
                            k as f64,
                            k as f64 + 0.9,
                        )
                    })
                    .collect()
            }
        };
        Ok(SortieMoteur {
            langue: Some(langue.unwrap_or("fr").to_string()),
            mots,
        })
    }
}
