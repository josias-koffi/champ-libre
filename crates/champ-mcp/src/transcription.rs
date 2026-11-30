//! Mise en forme de la réponse de `transcription_lire` : fonction pure, sans dépendre de l'app.
//!
//! On lit le fichier `transcriptions/<chemin sous sources>.json` avec un sous-ensemble serde
//! (`{ langue, modele, duree_s, mots: [{ texte, debut_s, fin_s, proba }] }`), puis on le met en
//! lignes « [mm:ss] texte » ou en mots horodatés, sans jamais dépasser la limite par appel.

use crate::outils::{DemandeLecture, FormatLecture};
use serde::{Deserialize, Serialize};
use serde_json::json;

/// Durée maximale lue en un appel, en secondes (20 minutes).
pub const LECTURE_DUREE_MAX_S: f64 = 1200.0;
/// Nombre maximal de mots lus en un appel.
pub const LECTURE_MOTS_MAX: usize = 6000;
/// Une ligne dure au moins cela avant de s'arrêter à une fin de phrase, en secondes.
const LIGNE_MIN_S: f64 = 10.0;
/// Au-delà, une ligne s'arrête aussi à une virgule, un point-virgule ou deux-points.
const LIGNE_VIRGULE_S: f64 = 12.0;
/// Une ligne ne dépasse jamais cette durée, en secondes.
const LIGNE_MAX_S: f64 = 15.0;

/// Un mot transcrit, tel que Champ l'écrit dans `transcriptions/`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MotTranscrit {
    pub texte: String,
    pub debut_s: f64,
    pub fin_s: f64,
    #[serde(default)]
    pub proba: Option<f64>,
}

/// Le fichier de transcription (sous-ensemble utile à l'agent).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Transcription {
    #[serde(default)]
    pub langue: String,
    #[serde(default)]
    pub modele: String,
    #[serde(default)]
    pub duree_s: f64,
    #[serde(default)]
    pub mots: Vec<MotTranscrit>,
}

impl Transcription {
    /// Lit le JSON d'un fichier de transcription.
    pub fn depuis_json(json: &str) -> Result<Self, String> {
        serde_json::from_str(json).map_err(|e| format!("Transcription illisible : {e}."))
    }

    /// Le court résumé rendu par `transcrire`.
    pub fn resume(&self, source: &str) -> String {
        let langue = if self.langue.is_empty() {
            "langue inconnue"
        } else {
            self.langue.as_str()
        };
        format!(
            "Transcription de {source} prête : durée {}, langue {langue}, {} mots. \
             Lis-la avec transcription_lire.",
            horodate(self.duree_s),
            self.mots.len()
        )
    }
}

/// `mm:ss`, ou `h:mm:ss` à partir d'une heure.
pub fn horodate(secondes: f64) -> String {
    let total = if secondes.is_finite() && secondes > 0.0 {
        secondes as u64
    } else {
        0
    };
    let (h, m, s) = (total / 3600, (total / 60) % 60, total % 60);
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m:02}:{s:02}")
    }
}

fn arrondi(x: f64) -> f64 {
    (x * 100.0).round() / 100.0
}

fn finit_phrase(mot: &str) -> bool {
    mot.trim_end_matches(['"', '»', ')', '\'', '’'])
        .ends_with(['.', '?', '!', '…'])
}

fn finit_membre(mot: &str) -> bool {
    mot.trim_end_matches(['"', '»', ')', '\'', '’'])
        .ends_with([',', ';', ':'])
}

/// Regroupe des mots en lignes `[mm:ss] texte` : arrêt à la fin d'une phrase après 10 s,
/// à une virgule après 12 s, et jamais plus de 15 s.
pub fn lignes(mots: &[&MotTranscrit]) -> Vec<String> {
    let mut sortie = Vec::new();
    let mut texte = String::new();
    let mut debut = 0.0;
    let mut fin = 0.0;
    let fermer = |texte: &mut String, debut: f64, sortie: &mut Vec<String>| {
        if !texte.is_empty() {
            sortie.push(format!("[{}] {}", horodate(debut), texte));
            texte.clear();
        }
    };
    for m in mots {
        let mot = m.texte.trim();
        if mot.is_empty() {
            continue;
        }
        if !texte.is_empty() && m.fin_s - debut > LIGNE_MAX_S {
            fermer(&mut texte, debut, &mut sortie);
        }
        if texte.is_empty() {
            debut = m.debut_s;
        } else {
            texte.push(' ');
        }
        texte.push_str(mot);
        fin = m.fin_s;
        let duree = fin - debut;
        if (duree >= LIGNE_MIN_S && finit_phrase(mot))
            || (duree >= LIGNE_VIRGULE_S && finit_membre(mot))
        {
            fermer(&mut texte, debut, &mut sortie);
        }
    }
    let _ = fin;
    fermer(&mut texte, debut, &mut sortie);
    sortie
}

/// La réponse de `transcription_lire` pour une plage. Les mots dont le début tombe dans
/// `[debut_s, fin_s[` sont gardés ; la réponse est coupée à 20 minutes ou 6000 mots, avec la
/// phrase « Suite : rappelle avec debut_s = … » pour continuer.
pub fn formater_lecture(source: &str, t: &Transcription, demande: &DemandeLecture) -> String {
    let debut = demande.debut_s.unwrap_or(0.0);
    let fin_demandee = demande.fin_s.unwrap_or(f64::INFINITY);
    let limite = fin_demandee.min(debut + LECTURE_DUREE_MAX_S);
    let dans_la_plage: Vec<&MotTranscrit> = t
        .mots
        .iter()
        .filter(|m| m.debut_s >= debut && m.debut_s < fin_demandee)
        .collect();
    let retenus: Vec<&MotTranscrit> = dans_la_plage
        .iter()
        .copied()
        .filter(|m| m.debut_s < limite)
        .collect();
    let garde = retenus.len().min(LECTURE_MOTS_MAX);
    // Où reprendre, s'il reste des mots à lire dans la plage demandée.
    let suite: Option<f64> = if retenus.len() > garde {
        Some(retenus[garde].debut_s)
    } else {
        dans_la_plage.get(retenus.len()).map(|_| limite)
    };
    let mots = &retenus[..garde];
    let suite = suite.map(|s| arrondi(s.max(debut)));

    let langue = if t.langue.is_empty() { "?" } else { &t.langue };
    if mots.is_empty() {
        let fin = demande
            .fin_s
            .map_or(t.duree_s, |f| f.min(t.duree_s.max(debut)));
        return format!(
            "{source} ({langue}, {}) : aucun mot entre {} et {}.",
            horodate(t.duree_s),
            horodate(debut),
            horodate(fin)
        );
    }
    let borne_fin = mots.last().map_or(debut, |m| m.fin_s);
    match demande.format {
        FormatLecture::Lignes => {
            let mut t = format!(
                "{source} ({langue}, {}), de {} à {}, {} mots.\n",
                horodate(t.duree_s),
                horodate(mots[0].debut_s),
                horodate(borne_fin),
                mots.len()
            );
            t.push_str(&lignes(mots).join("\n"));
            if let Some(s) = suite {
                t.push_str(&format!(
                    "\nSuite : rappelle avec debut_s = {s} (la lecture est coupée à 20 minutes ou 6000 mots par appel)."
                ));
            }
            t
        }
        FormatLecture::Mots => {
            let liste: Vec<_> = mots
                .iter()
                .map(|m| {
                    json!({"texte": m.texte.trim(), "debut_s": arrondi(m.debut_s), "fin_s": arrondi(m.fin_s)})
                })
                .collect();
            let mut o = json!({
                "source": source,
                "langue": t.langue,
                "duree_s": arrondi(t.duree_s),
                "mots": liste,
            });
            if let Some(s) = suite {
                o["suite"] = json!(format!("Suite : rappelle avec debut_s = {s}"));
                o["suite_debut_s"] = json!(s);
            }
            o.to_string()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mot(texte: &str, debut: f64) -> MotTranscrit {
        MotTranscrit {
            texte: texte.into(),
            debut_s: debut,
            fin_s: debut + 0.4,
            proba: Some(0.9),
        }
    }

    /// Un mot par demi-seconde ; un point tous les `phrase` mots.
    fn transcription(n: usize, phrase: usize) -> Transcription {
        let mots = (0..n)
            .map(|i| {
                let t = if (i + 1) % phrase == 0 { "fin." } else { "mot" };
                mot(t, i as f64 * 0.5)
            })
            .collect();
        Transcription {
            langue: "fr".into(),
            modele: "small-q5_1".into(),
            duree_s: n as f64 * 0.5,
            mots,
        }
    }

    fn lecture(debut: Option<f64>, fin: Option<f64>, format: FormatLecture) -> DemandeLecture {
        DemandeLecture {
            source: "sources/x.mp4".into(),
            debut_s: debut,
            fin_s: fin,
            format,
        }
    }

    #[test]
    fn horodates() {
        assert_eq!(horodate(0.0), "00:00");
        assert_eq!(horodate(724.9), "12:04");
        assert_eq!(horodate(3725.0), "1:02:05");
        assert_eq!(horodate(-3.0), "00:00");
    }

    #[test]
    fn json_de_transcription_lu() {
        let t = Transcription::depuis_json(
            r#"{"langue":"fr","modele":"m","duree_s":5.0,"mots":[{"texte":"Salut","debut_s":0.0,"fin_s":0.5,"proba":0.99}],"autre":1}"#,
        )
        .unwrap();
        assert_eq!(t.mots.len(), 1);
        assert!(Transcription::depuis_json("pas du json").is_err());
        assert!(t.resume("sources/a.mp4").contains("1 mots"));
    }

    #[test]
    fn lignes_entre_10_et_15_secondes_a_la_ponctuation() {
        // Phrases de 11 s (22 mots) : chaque ligne finit à la première fin de phrase après 10 s.
        let t = transcription(120, 22);
        let l = lignes(&t.mots.iter().collect::<Vec<_>>());
        assert!(l.len() >= 4, "{l:?}");
        assert!(l[0].starts_with("[00:00] "));
        for ligne in &l[..l.len() - 1] {
            assert!(ligne.ends_with("fin."), "{ligne}");
        }
        // Chaque ligne, hors la dernière, dure entre 10 et 15 s (≈ 20 à 30 mots).
        for ligne in &l[..l.len() - 1] {
            let n = ligne.split_whitespace().count() - 1;
            assert!((20..=31).contains(&n), "{n} mots : {ligne}");
        }
    }

    #[test]
    fn ligne_coupee_a_15_secondes_sans_ponctuation() {
        let t = transcription(100, 1000);
        let l = lignes(&t.mots.iter().collect::<Vec<_>>());
        assert!(l.len() >= 3);
        assert!(
            l[1].starts_with("[00:15] ") || l[1].starts_with("[00:14] "),
            "{}",
            l[1]
        );
    }

    #[test]
    fn filtre_par_plage() {
        let t = transcription(120, 8);
        let r = formater_lecture(
            "sources/x.mp4",
            &t,
            &lecture(Some(20.0), Some(30.0), FormatLecture::Lignes),
        );
        assert!(r.contains("[00:20] "), "{r}");
        assert!(!r.contains("[00:30]"));
        assert!(!r.contains("Suite"));
        assert!(r.starts_with("sources/x.mp4 (fr, 01:00), de 00:20 à 00:29"));
    }

    #[test]
    fn plage_vide() {
        let t = transcription(10, 5);
        let r = formater_lecture(
            "sources/x.mp4",
            &t,
            &lecture(Some(100.0), None, FormatLecture::Lignes),
        );
        assert!(r.contains("aucun mot"), "{r}");
    }

    #[test]
    fn coupe_a_6000_mots_avec_suite() {
        // 7000 mots à 0,1 s : 700 s, sous la limite de durée ; c'est le nombre de mots qui coupe.
        let mots = (0..7000).map(|i| mot("mot", i as f64 * 0.1)).collect();
        let t = Transcription {
            langue: "fr".into(),
            modele: String::new(),
            duree_s: 700.0,
            mots,
        };
        let r = formater_lecture(
            "sources/x.mp4",
            &t,
            &lecture(None, None, FormatLecture::Lignes),
        );
        assert!(r.contains("6000 mots."), "{}", &r[..120]);
        assert!(
            r.contains("Suite : rappelle avec debut_s = 600"),
            "{}",
            &r[r.len() - 150..]
        );
    }

    #[test]
    fn coupe_a_20_minutes_avec_suite() {
        let t = transcription(4000, 8); // 2000 s
        let r = formater_lecture(
            "sources/x.mp4",
            &t,
            &lecture(None, None, FormatLecture::Lignes),
        );
        assert!(
            r.contains("Suite : rappelle avec debut_s = 1200"),
            "{}",
            &r[r.len() - 150..]
        );
        assert!(!r.contains("[20:00]"));
        // Reprendre à la suite donne la ligne de 20:00.
        let r2 = formater_lecture(
            "sources/x.mp4",
            &t,
            &lecture(Some(1200.0), None, FormatLecture::Lignes),
        );
        assert!(r2.contains("[20:00] "));
    }

    #[test]
    fn pas_de_suite_quand_la_plage_demandee_tient() {
        let t = transcription(4000, 8);
        let r = formater_lecture(
            "sources/x.mp4",
            &t,
            &lecture(Some(0.0), Some(600.0), FormatLecture::Lignes),
        );
        assert!(!r.contains("Suite"));
    }

    #[test]
    fn format_mots_donne_du_json() {
        let t = transcription(6000, 8);
        let r = formater_lecture(
            "sources/x.mp4",
            &t,
            &lecture(Some(1.0), Some(2.0), FormatLecture::Mots),
        );
        let v: serde_json::Value = serde_json::from_str(&r).unwrap();
        assert_eq!(v["mots"].as_array().unwrap().len(), 2);
        assert_eq!(v["mots"][0]["debut_s"], 1.0);
        assert!(v.get("suite_debut_s").is_none());
        let r = formater_lecture(
            "sources/x.mp4",
            &t,
            &lecture(None, None, FormatLecture::Mots),
        );
        let v: serde_json::Value = serde_json::from_str(&r).unwrap();
        assert_eq!(v["mots"].as_array().unwrap().len(), 2400);
        assert_eq!(v["suite_debut_s"], 1200.0);
    }
}
