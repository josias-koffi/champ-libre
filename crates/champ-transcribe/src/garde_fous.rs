//! Garde-fous sur les mots rendus par le moteur (essai E4) : boucles d'hallucination, mots de durée
//! nulle, ordre des temps.

use crate::Mot;

/// Longueur maximale (en mots) d'une phrase cherchée en boucle.
const PHRASE_MAX: usize = 40;
/// Répétitions de suite à partir desquelles une phrase est une boucle.
const REPETITIONS: usize = 3;
/// Un mot seul répété est plus souvent légitime (« non non non ») : seuil plus haut.
const REPETITIONS_MOT_SEUL: usize = 5;

/// Applique tous les garde-fous, dans l'ordre.
pub fn appliquer(mots: Vec<Mot>) -> Vec<Mot> {
    let mut mots = retirer_boucles(mots);
    ordonner(&mut mots);
    corriger_durees_nulles(&mut mots);
    ordonner(&mut mots);
    mots
}

fn normaliser(texte: &str) -> String {
    texte
        .chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

/// Retire les phrases répétées en boucle : si la même suite de mots revient au moins 3 fois de suite,
/// on n'en garde qu'une. La comparaison ignore la casse et la ponctuation.
pub fn retirer_boucles(mots: Vec<Mot>) -> Vec<Mot> {
    let cles: Vec<String> = mots.iter().map(|m| normaliser(&m.texte)).collect();
    let mut sortie = Vec::with_capacity(mots.len());
    let mut i = 0;
    while i < mots.len() {
        let mut saut = None;
        for n in 1..=PHRASE_MAX.min((mots.len() - i) / 2) {
            let mut reps = 1;
            while i + (reps + 1) * n <= mots.len()
                && cles[i..i + n] == cles[i + reps * n..i + (reps + 1) * n]
            {
                reps += 1;
            }
            let seuil = if n == 1 {
                REPETITIONS_MOT_SEUL
            } else {
                REPETITIONS
            };
            if reps >= seuil {
                saut = Some((n, reps));
                break;
            }
        }
        match saut {
            Some((n, reps)) => {
                sortie.extend_from_slice(&mots[i..i + n]);
                i += n * reps;
                // la boucle s'arrête souvent au milieu d'une phrase : on saute ce début de phrase
                let mut k = 0;
                while k < n && i + k < mots.len() && cles[i + k] == cles[i - n * reps + k] {
                    k += 1;
                }
                i += k;
            }
            None => {
                sortie.push(mots[i].clone());
                i += 1;
            }
        }
    }
    sortie
}

/// Un mot dont la durée est nulle prend la moitié du temps d'un voisin : celle du suivant, sinon celle
/// du précédent.
pub fn corriger_durees_nulles(mots: &mut [Mot]) {
    for i in 0..mots.len() {
        if mots[i].fin_s > mots[i].debut_s {
            continue;
        }
        if i + 1 < mots.len() && mots[i + 1].fin_s > mots[i + 1].debut_s {
            let (d, f) = (mots[i + 1].debut_s, mots[i + 1].fin_s);
            let milieu = d + (f - d) / 2.0;
            mots[i].debut_s = d;
            mots[i].fin_s = milieu;
            mots[i + 1].debut_s = milieu;
        } else if i > 0 && mots[i - 1].fin_s > mots[i - 1].debut_s {
            let (d, f) = (mots[i - 1].debut_s, mots[i - 1].fin_s);
            let milieu = d + (f - d) / 2.0;
            mots[i - 1].fin_s = milieu;
            mots[i].debut_s = milieu;
            mots[i].fin_s = f;
        }
    }
}

/// Garantit des débuts croissants et `fin >= debut`.
pub fn ordonner(mots: &mut [Mot]) {
    let mut precedent = 0.0_f64;
    for m in mots {
        if !m.debut_s.is_finite() || m.debut_s < precedent {
            m.debut_s = precedent;
        }
        if !m.fin_s.is_finite() || m.fin_s < m.debut_s {
            m.fin_s = m.debut_s;
        }
        precedent = m.debut_s;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn m(t: &str, d: f64, f: f64) -> Mot {
        Mot {
            texte: t.into(),
            debut_s: d,
            fin_s: f,
            proba: 0.9,
        }
    }

    fn textes(v: &[Mot]) -> Vec<&str> {
        v.iter().map(|m| m.texte.as_str()).collect()
    }

    #[test]
    fn boucle_de_phrase_reduite_a_une() {
        let mut v = vec![m("Bonjour", 0.0, 1.0)];
        for k in 0..10 {
            for (j, t) in ["Je", "suis", "là."].iter().enumerate() {
                let d = 1.0 + (k * 3 + j) as f64;
                v.push(m(t, d, d + 1.0));
            }
        }
        v.push(m("Fin", 40.0, 41.0));
        let r = retirer_boucles(v);
        assert_eq!(textes(&r), ["Bonjour", "Je", "suis", "là.", "Fin"]);
    }

    #[test]
    fn deux_repetitions_sont_gardees() {
        let v = vec![
            m("a", 0.0, 1.0),
            m("b", 1.0, 2.0),
            m("a", 2.0, 3.0),
            m("b", 3.0, 4.0),
        ];
        assert_eq!(retirer_boucles(v.clone()), v);
    }

    #[test]
    fn casse_et_ponctuation_ignorees() {
        let v = vec![
            m("Oui,", 0.0, 1.0),
            m("merci.", 1.0, 2.0),
            m("oui", 2.0, 3.0),
            m("Merci", 3.0, 4.0),
            m("OUI;", 4.0, 5.0),
            m("merci!", 5.0, 6.0),
        ];
        assert_eq!(textes(&retirer_boucles(v)), ["Oui,", "merci."]);
    }

    #[test]
    fn mot_seul_repete_trois_fois_est_garde() {
        let v = vec![m("non", 0.0, 1.0), m("non", 1.0, 2.0), m("non", 2.0, 3.0)];
        assert_eq!(retirer_boucles(v).len(), 3);
        let v: Vec<_> = (0..6).map(|k| m("non", k as f64, k as f64 + 1.0)).collect();
        assert_eq!(retirer_boucles(v).len(), 1);
    }

    #[test]
    fn duree_nulle_prend_le_temps_du_suivant() {
        let mut v = vec![m("a", 0.0, 1.0), m("b", 1.0, 1.0), m("c", 1.0, 3.0)];
        corriger_durees_nulles(&mut v);
        assert_eq!((v[1].debut_s, v[1].fin_s), (1.0, 2.0));
        assert_eq!((v[2].debut_s, v[2].fin_s), (2.0, 3.0));
    }

    #[test]
    fn duree_nulle_en_fin_prend_le_temps_du_precedent() {
        let mut v = vec![m("a", 0.0, 2.0), m("b", 2.0, 2.0)];
        corriger_durees_nulles(&mut v);
        assert_eq!((v[0].debut_s, v[0].fin_s), (0.0, 1.0));
        assert_eq!((v[1].debut_s, v[1].fin_s), (1.0, 2.0));
    }

    #[test]
    fn ordre_croissant_garanti() {
        let mut v = vec![m("a", 5.0, 6.0), m("b", 3.0, 2.0), m("c", 7.0, 6.5)];
        ordonner(&mut v);
        assert!(v.windows(2).all(|p| p[0].debut_s <= p[1].debut_s));
        assert!(v.iter().all(|x| x.fin_s >= x.debut_s));
    }

    #[test]
    fn appliquer_enchaine_tout() {
        let v = vec![m("a", 0.0, 1.0), m("b", 1.0, 1.0), m("c", 0.5, 3.0)];
        let r = appliquer(v);
        assert!(r.windows(2).all(|p| p[0].debut_s <= p[1].debut_s));
        assert!(r.iter().all(|x| x.fin_s > x.debut_s));
    }
}
