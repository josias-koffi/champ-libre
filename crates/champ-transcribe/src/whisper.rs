//! Le moteur réel : whisper.cpp via `whisper-rs` (feature `whisper`).
//!
//! Réglages de l'essai E4 : décodage glouton, contexte vierge à chaque morceau, horodatages par jeton,
//! processeur seul (`use_gpu(false)`). Les jetons sont regroupés en mots : un mot commence par une espace.

use std::path::Path;

use whisper_rs::{FullParams, SamplingStrategy, WhisperContext, WhisperContextParameters};

use crate::audio::FREQUENCE;
use crate::moteur::{ErreurMoteur, Moteur, SortieMoteur};
use crate::Mot;

/// Moins de 100 ms d'audio : whisper.cpp refuse. Il n'y a de toute façon rien à transcrire.
const MIN_ECHANTILLONS: usize = FREQUENCE / 10;

pub struct MoteurWhisper {
    contexte: WhisperContext,
    threads: i32,
    nom: String,
}

impl std::fmt::Debug for MoteurWhisper {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MoteurWhisper")
            .field("modele", &self.nom)
            .field("threads", &self.threads)
            .finish()
    }
}

fn erreur(e: impl std::fmt::Display) -> ErreurMoteur {
    ErreurMoteur(e.to_string())
}

impl MoteurWhisper {
    /// Charge un modèle `ggml-*.bin`. `threads` est ramené entre 2 et 4 : la prévisualisation et le rendu
    /// tournent à côté.
    pub fn charger(chemin_modele: &Path, threads: usize) -> Result<Self, ErreurMoteur> {
        // Sans `log` ni `tracing`, cela coupe les journaux de whisper.cpp et de ggml sur stderr.
        whisper_rs::install_logging_hooks();
        let chemin = chemin_modele
            .to_str()
            .ok_or_else(|| erreur("chemin du modèle illisible (pas de l'UTF-8)"))?;
        let mut params = WhisperContextParameters::default();
        // Le calcul passe par le processeur partout : même résultat sur les trois systèmes.
        params.use_gpu(false);
        let contexte = WhisperContext::new_with_params(chemin, params)
            .map_err(|e| erreur(format!("chargement du modèle {chemin} : {e}")))?;
        let nom = chemin_modele
            .file_stem()
            .and_then(|s| s.to_str())
            .map(|s| s.strip_prefix("ggml-").unwrap_or(s).to_string())
            .unwrap_or_else(|| "whisper".into());
        Ok(Self {
            contexte,
            threads: threads.clamp(2, 4) as i32,
            nom,
        })
    }
}

impl Moteur for MoteurWhisper {
    fn modele(&self) -> String {
        self.nom.clone()
    }

    fn transcrire(
        &self,
        audio: &[f32],
        langue: Option<&str>,
    ) -> Result<SortieMoteur, ErreurMoteur> {
        let forcee = langue.filter(|l| !l.is_empty() && *l != "auto" && *l != "und");
        if audio.len() < MIN_ECHANTILLONS {
            return Ok(SortieMoteur {
                langue: forcee.map(str::to_string),
                mots: Vec::new(),
            });
        }
        let mut state = self.contexte.create_state().map_err(erreur)?;

        let mut p = FullParams::new(SamplingStrategy::Greedy { best_of: 1 });
        p.set_n_threads(self.threads);
        // Contexte vierge : une boucle d'hallucination reste dans son morceau.
        p.set_no_context(true);
        p.set_token_timestamps(true);
        // « auto » : whisper détecte la langue. (`set_detect_language(true)` s'arrêterait après la détection.)
        p.set_language(Some(forcee.unwrap_or("auto")));
        p.set_translate(false);
        p.set_print_progress(false);
        p.set_print_realtime(false);
        p.set_print_special(false);
        p.set_print_timestamps(false);

        state.full(p, audio).map_err(erreur)?;

        let langue = match forcee {
            Some(l) => Some(l.to_string()),
            None => whisper_rs::get_lang_str(state.full_lang_id_from_state()).map(str::to_string),
        };

        let mut mots: Vec<Mot> = Vec::new();
        // Somme des probabilités et nombre de jetons du mot en cours.
        let mut somme = 0.0f32;
        let mut nombre = 0u32;
        let clore = |mots: &mut Vec<Mot>, somme: f32, nombre: u32| {
            if let (Some(m), true) = (mots.last_mut(), nombre > 0) {
                m.proba = (somme / nombre as f32).clamp(0.0, 1.0);
            }
        };
        for seg in state.as_iter() {
            for k in 0..seg.n_tokens() {
                let Some(tok) = seg.get_token(k) else {
                    continue;
                };
                let texte = tok
                    .to_str_lossy()
                    .map(|s| s.to_string())
                    .unwrap_or_default();
                // Jetons spéciaux : `[_BEG_]`, `[_TT_150]`, `<|fr|>`…
                if texte.is_empty() || texte.starts_with("[_") || texte.starts_with("<|") {
                    continue;
                }
                let d = tok.token_data();
                let debut = d.t0 as f64 / 100.0;
                let fin = (d.t1 as f64 / 100.0).max(debut);
                let proba = tok.token_probability();
                if texte.starts_with(' ') || mots.is_empty() {
                    clore(&mut mots, somme, nombre);
                    mots.push(Mot {
                        texte: texte.trim_start().to_string(),
                        debut_s: debut,
                        fin_s: fin,
                        proba,
                    });
                    somme = proba;
                    nombre = 1;
                } else if let Some(m) = mots.last_mut() {
                    m.texte.push_str(&texte);
                    m.fin_s = fin.max(m.fin_s);
                    somme += proba;
                    nombre += 1;
                }
            }
        }
        clore(&mut mots, somme, nombre);
        // Un « mot » réduit à des blancs ne sert à rien.
        mots.retain(|m| !m.texte.trim().is_empty());
        Ok(SortieMoteur { langue, mots })
    }
}
