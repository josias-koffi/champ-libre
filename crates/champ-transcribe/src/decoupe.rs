//! Découpe de l'audio en morceaux de 30 à 60 s, coupés là où le son est le plus calme.

use std::ops::Range;

use crate::audio::FREQUENCE;

pub const MIN_S: usize = 30;
pub const MAX_S: usize = 60;
/// Fenêtre de mesure de l'énergie : 25 ms.
const FENETRE: usize = FREQUENCE / 40;

/// Découpe `audio` en plages d'échantillons contiguës. Chaque plage dure au plus 60 s, et au moins 30 s
/// sauf la dernière. La coupe tombe au milieu de la fenêtre de 25 ms la plus faible (énergie RMS) entre
/// 30 et 60 s après le début du morceau.
pub fn decouper(audio: &[f32]) -> Vec<Range<usize>> {
    let mut morceaux = Vec::new();
    let mut debut = 0;
    while debut < audio.len() {
        if audio.len() - debut <= MAX_S * FREQUENCE {
            morceaux.push(debut..audio.len());
            break;
        }
        let coupe =
            silence_le_plus_marque(audio, debut + MIN_S * FREQUENCE, debut + MAX_S * FREQUENCE);
        morceaux.push(debut..coupe);
        debut = coupe;
    }
    morceaux
}

/// Position (au centre de la fenêtre la plus calme) dans `[de, a]`. Pas d'un demi-fenêtre.
fn silence_le_plus_marque(audio: &[f32], de: usize, a: usize) -> usize {
    let mut meilleur = (f64::MAX, de + FENETRE / 2);
    let mut pos = de;
    while pos + FENETRE <= a {
        // somme des carrés : même ordre que le RMS, sans racine
        let energie: f64 = audio[pos..pos + FENETRE]
            .iter()
            .map(|&x| f64::from(x) * f64::from(x))
            .sum();
        if energie < meilleur.0 {
            meilleur = (energie, pos + FENETRE / 2);
        }
        pos += FENETRE / 2;
    }
    meilleur.1
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bruit(secondes: usize) -> Vec<f32> {
        (0..secondes * FREQUENCE)
            .map(|i| 0.3 * (i as f32 * 0.05).sin())
            .collect()
    }

    fn silence(audio: &mut [f32], a_s: f64, duree_s: f64) {
        let d = (a_s * FREQUENCE as f64) as usize;
        let f = d + (duree_s * FREQUENCE as f64) as usize;
        audio[d..f].fill(0.0);
    }

    #[test]
    fn vide_et_court() {
        assert!(decouper(&[]).is_empty());
        let a = bruit(10);
        assert_eq!(decouper(&a), vec![0..a.len()]);
        let a = bruit(60);
        assert_eq!(decouper(&a), vec![0..a.len()]);
    }

    #[test]
    fn coupe_au_silence() {
        let mut a = bruit(100);
        silence(&mut a, 45.0, 0.2);
        let m = decouper(&a);
        assert_eq!(m.len(), 2);
        assert_eq!(m[0].start, 0);
        assert_eq!(m[0].end, m[1].start);
        assert_eq!(m[1].end, a.len());
        let coupe_s = m[0].end as f64 / FREQUENCE as f64;
        assert!((45.0..45.2).contains(&coupe_s), "coupe à {coupe_s}");
    }

    #[test]
    fn silence_hors_fenetre_ignore() {
        // un silence à 20 s est avant la fenêtre 30-60 s : on ne coupe pas là
        let mut a = bruit(100);
        silence(&mut a, 20.0, 0.5);
        silence(&mut a, 70.0, 0.5);
        let m = decouper(&a);
        let premiere = m[0].end as f64 / FREQUENCE as f64;
        assert!((30.0..=60.0).contains(&premiere), "{premiere}");
    }

    #[test]
    fn longue_piste_respecte_les_bornes() {
        let a = bruit(400);
        let m = decouper(&a);
        assert_eq!(m.first().unwrap().start, 0);
        assert_eq!(m.last().unwrap().end, a.len());
        for (i, p) in m.iter().enumerate() {
            let s = (p.end - p.start) as f64 / FREQUENCE as f64;
            assert!(s <= 60.0, "morceau {i} : {s}");
            if i + 1 < m.len() {
                assert!(s >= 30.0, "morceau {i} : {s}");
                assert_eq!(p.end, m[i + 1].start);
            }
        }
    }
}
