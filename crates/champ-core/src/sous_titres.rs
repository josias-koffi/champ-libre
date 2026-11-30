//! Sous-titres tirés de la transcription : regroupement en lignes, `.srt`, recalage sur la composition (lot L4).
//!
//! Trois étapes, toutes pures (pas d'accès disque) :
//!
//! 1. [`regrouper`] : des mots horodatés deviennent des sous-titres (42 caractères par ligne, 2 lignes,
//!    1,5 à 6 s, coupures sur la ponctuation et sur les pauses) ;
//! 2. [`ecrire_srt`] / [`lire_srt`] : le format `.srt` (UTF-8, fins de ligne LF) ;
//! 3. [`sous_titres_depuis_composition`] : à partir du HTML d'une composition, remet les mots de chaque
//!    source dans le temps de la vidéo finale (voir [`clips_medias`] et [`recaler_mots`]).
//!
//! Limites connues du recalage : seuls les clips `<video>` et `<audio>` dont le `src` pointe dans `sources/`
//! comptent ; les sous-compositions (`data-composition-src`) ne sont pas suivies ici, [`sous_compositions`]
//! les liste et l'appelant relit chaque fichier avec le décalage de son hôte.

use std::collections::BTreeMap;

/// Un mot de la transcription, en secondes dans sa source.
#[derive(Debug, Clone, PartialEq)]
pub struct MotHorodate {
    pub texte: String,
    pub debut_s: f64,
    pub fin_s: f64,
}

impl MotHorodate {
    pub fn new(texte: impl Into<String>, debut_s: f64, fin_s: f64) -> Self {
        Self {
            texte: texte.into(),
            debut_s,
            fin_s,
        }
    }
}

/// Un sous-titre : un intervalle et une ou deux lignes.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct SousTitre {
    pub debut_s: f64,
    pub fin_s: f64,
    pub lignes: Vec<String>,
}

/// Réglages du regroupement.
#[derive(Debug, Clone, PartialEq)]
pub struct ReglesSousTitres {
    pub caracteres_par_ligne: usize,
    pub lignes_max: usize,
    pub duree_min_s: f64,
    pub duree_max_s: f64,
    /// Une pause plus longue que cela entre deux mots coupe toujours.
    pub pause_s: f64,
}

impl Default for ReglesSousTitres {
    fn default() -> Self {
        Self {
            caracteres_par_ligne: 42,
            lignes_max: 2,
            duree_min_s: 1.5,
            duree_max_s: 6.0,
            pause_s: 0.4,
        }
    }
}

// ───────────────────────────── Regroupement ─────────────────────────────

#[derive(Debug, Clone)]
struct Unite {
    texte: String,
    debut: f64,
    fin: f64,
}

const DUREE_MINI_MOT: f64 = 0.04;
const DUREE_MOT_SANS_VOISIN: f64 = 0.2;

fn nb_car(s: &str) -> usize {
    s.chars().count()
}

/// Ponctuation seule qui se colle au mot précédent, sans espace (`.` `,` `…`).
fn est_ponctuation_collee(t: &str) -> bool {
    !t.is_empty() && t.chars().all(|c| matches!(c, '.' | ',' | '…'))
}

/// Ponctuation seule qui se colle au mot précédent avec l'espace française (`?` `!` `:` `;` `»`).
fn est_ponctuation_espacee(t: &str) -> bool {
    !t.is_empty()
        && t.chars()
            .all(|c| matches!(c, '?' | '!' | ':' | ';' | '»' | '…' | '.'))
}

fn est_ouvrant_seul(t: &str) -> bool {
    matches!(t, "«" | "(" | "“")
}

/// Dernier caractère significatif, sans les fermants (`»`, `)`, guillemets).
fn dernier_signe(t: &str) -> Option<char> {
    t.trim_end_matches(|c: char| {
        matches!(
            c,
            '»' | ')' | '"' | '”' | '\'' | '’' | ' ' | '\u{a0}' | '\u{202f}'
        )
    })
    .chars()
    .last()
}

fn est_forte(t: &str) -> bool {
    matches!(dernier_signe(t), Some('.' | '?' | '!' | '…'))
}

fn est_faible(t: &str) -> bool {
    matches!(dernier_signe(t), Some(',' | ';' | ':'))
}

/// Nettoie les temps : ordre croissant, durée nulle remplacée par le temps du voisin.
fn normaliser(mots: &[MotHorodate]) -> Vec<Unite> {
    let mut v: Vec<Unite> = mots
        .iter()
        .filter(|m| !m.texte.trim().is_empty() && m.debut_s.is_finite() && m.fin_s.is_finite())
        .map(|m| Unite {
            texte: m.texte.trim().to_string(),
            debut: m.debut_s.max(0.0),
            fin: m.fin_s.max(0.0),
        })
        .collect();
    // Les débuts ne reculent jamais.
    for i in 1..v.len() {
        if v[i].debut < v[i - 1].debut {
            v[i].debut = v[i - 1].debut;
        }
    }
    // À l'envers, pour que le voisin soit déjà corrigé.
    for i in (0..v.len()).rev() {
        if v[i].fin <= v[i].debut {
            let suivant = v.get(i + 1).map(|n| (n.debut, n.fin));
            v[i].fin = match suivant {
                Some((d, _)) if d > v[i].debut => d,
                Some((_, f)) if f > v[i].debut => f,
                _ => v[i].debut + DUREE_MOT_SANS_VOISIN,
            };
        }
    }
    v
}

/// Colle la ponctuation isolée au mot voisin pour qu'elle ne tombe jamais en début de ligne.
fn fusionner(unites: Vec<Unite>) -> Vec<Unite> {
    let mut sortie: Vec<Unite> = Vec::new();
    let mut ouvrant: Option<Unite> = None;
    for mut u in unites {
        if let Some(o) = ouvrant.take() {
            u.texte = format!("{} {}", o.texte, u.texte);
            u.debut = o.debut.min(u.debut);
        }
        if est_ouvrant_seul(&u.texte) {
            ouvrant = Some(u);
            continue;
        }
        if let Some(prec) = sortie.last_mut() {
            let colle = est_ponctuation_collee(&u.texte);
            let espacee = est_ponctuation_espacee(&u.texte);
            if colle || espacee {
                // « ? » seul : l'espace avant est conservée, « . » ou « , » seuls : collés.
                let sep = if colle { "" } else { " " };
                prec.texte = format!("{}{}{}", prec.texte, sep, u.texte);
                prec.fin = prec.fin.max(u.fin);
                continue;
            }
        }
        sortie.push(u);
    }
    if let Some(o) = ouvrant {
        sortie.push(o);
    }
    sortie
}

/// Répartit les unités en lignes, équilibrées, ou `None` si ça ne tient pas.
fn mettre_en_lignes(textes: &[&str], regles: &ReglesSousTitres) -> Option<Vec<String>> {
    let max = regles.caracteres_par_ligne;
    let une = textes.join(" ");
    if nb_car(&une) <= max {
        return Some(vec![une]);
    }
    if regles.lignes_max < 2 {
        return None;
    }
    let mut meilleur: Option<(i64, usize)> = None;
    for k in 1..textes.len() {
        let l1 = textes[..k].join(" ");
        let l2 = textes[k..].join(" ");
        let (a, b) = (nb_car(&l1), nb_car(&l2));
        if a > max || b > max {
            continue;
        }
        let mut score = (a as i64 - b as i64).abs();
        if est_forte(textes[k - 1]) {
            score -= 12;
        } else if est_faible(textes[k - 1]) {
            score -= 8;
        }
        if meilleur.is_none_or(|(s, _)| score < s) {
            meilleur = Some((score, k));
        }
    }
    meilleur.map(|(_, k)| vec![textes[..k].join(" "), textes[k..].join(" ")])
}

fn duree(cur: &[Unite]) -> f64 {
    match (cur.first(), cur.last()) {
        (Some(a), Some(b)) => b.fin - a.debut,
        _ => 0.0,
    }
}

fn tient(cur: &[Unite], regles: &ReglesSousTitres) -> bool {
    if cur.len() <= 1 {
        return true; // un mot seul passe toujours, même trop long
    }
    let textes: Vec<&str> = cur.iter().map(|u| u.texte.as_str()).collect();
    duree(cur) <= regles.duree_max_s && mettre_en_lignes(&textes, regles).is_some()
}

/// Nombre d'unités à émettre quand la suivante ne tient plus : après la dernière ponctuation forte,
/// sinon faible, sinon tout.
fn meilleure_coupure(cur: &[Unite], regles: &ReglesSousTitres) -> usize {
    let plancher = regles.caracteres_par_ligne / 3;
    let assez_long =
        |k: usize| cur[..k].iter().map(|u| nb_car(&u.texte) + 1).sum::<usize>() >= plancher;
    for k in (1..cur.len()).rev() {
        if est_forte(&cur[k - 1].texte) && assez_long(k) {
            return k;
        }
    }
    for k in (1..cur.len()).rev() {
        if est_faible(&cur[k - 1].texte) && assez_long(k) {
            return k;
        }
    }
    cur.len()
}

fn emettre(cur: &mut Vec<Unite>, cues: &mut Vec<Vec<Unite>>, n: usize) {
    let reste = cur.split_off(n);
    let pris = std::mem::replace(cur, reste);
    if !pris.is_empty() {
        cues.push(pris);
    }
}

/// Regroupe des mots horodatés en sous-titres. Les sous-titres ne se chevauchent jamais.
pub fn regrouper(mots: &[MotHorodate], regles: &ReglesSousTitres) -> Vec<SousTitre> {
    let unites = fusionner(normaliser(mots));
    let mut cues: Vec<Vec<Unite>> = Vec::new();
    let mut cur: Vec<Unite> = Vec::new();

    for i in 0..unites.len() {
        let u = unites[i].clone();
        loop {
            if cur.is_empty() {
                break;
            }
            let mut test = cur.clone();
            test.push(u.clone());
            if tient(&test, regles) {
                break;
            }
            let k = meilleure_coupure(&cur, regles);
            emettre(&mut cur, &mut cues, k);
        }
        cur.push(u.clone());

        let chars: usize = cur
            .iter()
            .map(|x| nb_car(&x.texte) + 1)
            .sum::<usize>()
            .saturating_sub(1);
        let pause = unites
            .get(i + 1)
            .is_some_and(|n| n.debut - u.fin > regles.pause_s + 1e-9);
        let couper = pause
            || (est_forte(&u.texte) && duree(&cur) >= regles.duree_min_s)
            || (est_faible(&u.texte)
                && (chars >= regles.caracteres_par_ligne
                    || duree(&cur) >= regles.duree_max_s / 2.0));
        if couper {
            let n = cur.len();
            emettre(&mut cur, &mut cues, n);
        }
    }
    if !cur.is_empty() {
        cues.push(cur);
    }

    let mut sous_titres: Vec<SousTitre> = cues
        .iter()
        .map(|c| {
            let textes: Vec<&str> = c.iter().map(|u| u.texte.as_str()).collect();
            let lignes =
                mettre_en_lignes(&textes, regles).unwrap_or_else(|| vec![textes.join(" ")]);
            SousTitre {
                debut_s: c[0].debut,
                fin_s: c[c.len() - 1].fin,
                lignes,
            }
        })
        .collect();
    ajuster_durees(&mut sous_titres, regles);
    sous_titres
}

/// Durée max, durée min (bornée par le suivant), puis aucun chevauchement.
fn ajuster_durees(s: &mut [SousTitre], regles: &ReglesSousTitres) {
    for i in 0..s.len() {
        s[i].fin_s = s[i].fin_s.min(s[i].debut_s + regles.duree_max_s);
        if s[i].fin_s - s[i].debut_s < regles.duree_min_s {
            let mut fin = s[i].debut_s + regles.duree_min_s;
            if let Some(n) = s.get(i + 1) {
                fin = fin.min(n.debut_s);
            }
            s[i].fin_s = s[i].fin_s.max(fin);
        }
    }
    for i in 0..s.len().saturating_sub(1) {
        if s[i + 1].debut_s < s[i].fin_s {
            s[i].fin_s = s[i + 1].debut_s.max(s[i].debut_s + DUREE_MINI_MOT);
        }
        if s[i + 1].debut_s < s[i].fin_s {
            s[i + 1].debut_s = s[i].fin_s;
            if s[i + 1].fin_s <= s[i + 1].debut_s {
                s[i + 1].fin_s = s[i + 1].debut_s + DUREE_MINI_MOT;
            }
        }
    }
}

// ───────────────────────────── .srt ─────────────────────────────

/// Erreur de lecture d'un `.srt`.
#[derive(Debug, thiserror::Error, PartialEq)]
pub enum ErreurSrt {
    #[error("ligne {ligne} : horodatage illisible « {texte} »")]
    Horodatage { ligne: usize, texte: String },
}

fn formater_temps(s: f64) -> String {
    let ms_total = (s.max(0.0) * 1000.0).round() as u64;
    let (h, r) = (ms_total / 3_600_000, ms_total % 3_600_000);
    let (m, r) = (r / 60_000, r % 60_000);
    format!("{h:02}:{m:02}:{:02},{:03}", r / 1000, r % 1000)
}

/// Écrit un `.srt` : UTF-8, fins de ligne LF, numérotation à partir de 1.
pub fn ecrire_srt(sous_titres: &[SousTitre]) -> String {
    let mut out = String::new();
    for (i, s) in sous_titres.iter().enumerate() {
        out.push_str(&format!(
            "{}\n{} --> {}\n",
            i + 1,
            formater_temps(s.debut_s),
            formater_temps(s.fin_s)
        ));
        for l in &s.lignes {
            out.push_str(l);
            out.push('\n');
        }
        out.push('\n');
    }
    out
}

fn lire_temps(t: &str) -> Option<f64> {
    let t = t.trim();
    let (hms, ms) = t.split_once([',', '.']).unwrap_or((t, "0"));
    if ms.is_empty() || ms.len() > 3 || !ms.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    // « 5 » après la virgule veut dire 500 ms.
    let ms: f64 = format!("0.{ms}").parse().ok()?;
    let parts: Vec<&str> = hms.split(':').collect();
    let nombres: Option<Vec<u64>> = parts.iter().map(|p| p.trim().parse().ok()).collect();
    let n = nombres?;
    let (h, m, s) = match n.as_slice() {
        [h, m, s] => (*h, *m, *s),
        [m, s] => (0, *m, *s),
        _ => return None,
    };
    Some((h * 3600 + m * 60 + s) as f64 + ms)
}

/// Lit un `.srt`. Tolère le BOM, CRLF et CR, les lignes vides en trop, les numéros absents ou faux.
pub fn lire_srt(texte: &str) -> Result<Vec<SousTitre>, ErreurSrt> {
    let texte = texte
        .trim_start_matches('\u{feff}')
        .replace("\r\n", "\n")
        .replace('\r', "\n");
    let lignes: Vec<&str> = texte.lines().collect();
    let mut sortie = Vec::new();
    let mut i = 0;
    while i < lignes.len() {
        let l = lignes[i];
        let Some((a, b)) = l.split_once("-->") else {
            i += 1;
            continue;
        };
        let erreur = || ErreurSrt::Horodatage {
            ligne: i + 1,
            texte: l.trim().to_string(),
        };
        // Les réglages de position après la fin (« X1:… ») sont ignorés.
        let fin = b.split_whitespace().next().unwrap_or("");
        let debut_s = lire_temps(a).ok_or_else(erreur)?;
        let fin_s = lire_temps(fin).ok_or_else(erreur)?;
        i += 1;
        let mut contenu = Vec::new();
        while i < lignes.len() && !lignes[i].trim().is_empty() {
            if lignes[i].contains("-->") {
                break;
            }
            contenu.push(lignes[i].trim_end().to_string());
            i += 1;
        }
        // Un numéro collé sans ligne vide devant le bloc suivant n'est pas du texte.
        if i < lignes.len()
            && lignes[i].contains("-->")
            && contenu
                .last()
                .is_some_and(|d| d.trim().chars().all(|c| c.is_ascii_digit()))
        {
            contenu.pop();
        }
        sortie.push(SousTitre {
            debut_s,
            fin_s,
            lignes: contenu,
        });
    }
    Ok(sortie)
}

// ───────────────────────────── Recalage ─────────────────────────────

/// Un clip média de la composition dont la source est dans `sources/`.
#[derive(Debug, Clone, PartialEq)]
pub struct ClipMedia {
    pub id: Option<String>,
    /// Chemin relatif au projet, avec des `/` : `sources/interview.mp4`.
    pub source: String,
    /// Début dans la vidéo finale (hôte compris).
    pub debut_s: f64,
    /// Durée du clip ; `None` si `data-duration` manque et que la durée de la source est inconnue.
    pub duree_s: Option<f64>,
    /// Décalage dans la source (`data-media-start`).
    pub decalage_source_s: f64,
}

/// Une balise lue : nom en minuscules et attributs (noms en minuscules, valeur vide pour un booléen).
struct Balise {
    nom: String,
    attrs: Vec<(String, String)>,
}

impl Balise {
    fn attr(&self, n: &str) -> Option<&str> {
        self.attrs
            .iter()
            .find(|(k, _)| k == n)
            .map(|(_, v)| v.as_str())
    }
}

/// Parcourt les balises ouvrantes en sautant commentaires, `<script>` et `<style>`.
fn balises(html: &str) -> Vec<Balise> {
    let b = html.as_bytes();
    let mut i = 0;
    let mut out = Vec::new();
    while i < b.len() {
        if b[i] != b'<' {
            i += 1;
            continue;
        }
        if html[i..].starts_with("<!--") {
            i = html[i..].find("-->").map_or(b.len(), |p| i + p + 3);
            continue;
        }
        let mut j = i + 1;
        if j < b.len() && b[j] == b'/' {
            i = j;
            continue;
        }
        let debut_nom = j;
        while j < b.len() && (b[j].is_ascii_alphanumeric() || b[j] == b'-') {
            j += 1;
        }
        if j == debut_nom {
            i += 1;
            continue;
        }
        let nom = html[debut_nom..j].to_ascii_lowercase();
        let mut attrs = Vec::new();
        loop {
            while j < b.len() && (b[j].is_ascii_whitespace() || b[j] == b'/') {
                j += 1;
            }
            if j >= b.len() || b[j] == b'>' {
                break;
            }
            let d = j;
            while j < b.len() && !b[j].is_ascii_whitespace() && !matches!(b[j], b'=' | b'>' | b'/')
            {
                j += 1;
            }
            if d == j {
                j += 1;
                continue;
            }
            let cle = html[d..j].to_ascii_lowercase();
            while j < b.len() && b[j].is_ascii_whitespace() {
                j += 1;
            }
            let mut val = String::new();
            if j < b.len() && b[j] == b'=' {
                j += 1;
                while j < b.len() && b[j].is_ascii_whitespace() {
                    j += 1;
                }
                if j < b.len() && (b[j] == b'"' || b[j] == b'\'') {
                    let q = b[j];
                    let d = j + 1;
                    j = d;
                    while j < b.len() && b[j] != q {
                        j += 1;
                    }
                    val = html[d..j.min(b.len())].to_string();
                    j += 1;
                } else {
                    let d = j;
                    while j < b.len() && !b[j].is_ascii_whitespace() && b[j] != b'>' {
                        j += 1;
                    }
                    val = html[d..j].to_string();
                }
            }
            attrs.push((cle, val));
        }
        i = (j + 1).min(b.len());
        if nom == "script" || nom == "style" {
            let fermeture = format!("</{nom}");
            let reste = html[i..].to_ascii_lowercase();
            i = reste.find(&fermeture).map_or(b.len(), |p| i + p);
        }
        out.push(Balise { nom, attrs });
    }
    out
}

fn decoder_pourcent(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            if let Some(v) = s
                .get(i + 1..i + 3)
                .and_then(|h| u8::from_str_radix(h, 16).ok())
            {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Résout `src` depuis le dossier du HTML (relatif à la racine du projet, `""` pour la racine).
/// Renvoie `None` pour une URL, un chemin absolu ou un chemin qui sort du projet.
fn resoudre(dossier_html: &str, src: &str) -> Option<String> {
    let src = src.trim();
    let src = src.split(['?', '#']).next().unwrap_or("");
    if src.is_empty()
        || src.starts_with('/')
        || src.starts_with('\\')
        || src.contains("://")
        || src.starts_with("data:")
    {
        return None;
    }
    let src = decoder_pourcent(src).replace('\\', "/");
    let mut parts: Vec<&str> = Vec::new();
    for p in dossier_html.split(['/', '\\']).chain(src.split('/')) {
        match p {
            "" | "." => {}
            ".." => {
                parts.pop()?;
            }
            p => parts.push(p),
        }
    }
    Some(parts.join("/"))
}

fn nombre(b: &Balise, attr: &str) -> Option<f64> {
    b.attr(attr)?
        .trim()
        .trim_end_matches('s')
        .trim()
        .parse::<f64>()
        .ok()
        .filter(|v| v.is_finite())
}

/// Les clips `<video>` / `<audio>` entendus dont la source est dans `sources/`.
///
/// - `dossier_html` : dossier du fichier HTML dans le projet (`"scenes/16x9"`) ;
/// - `decalage_s` : début de l'hôte quand le HTML est une sous-composition (0 sinon) ;
/// - `durees_sources` : durée de chaque source, pour un clip sans `data-duration` (jusqu'à la fin du média).
///
/// Les clips `muted` ou à `data-volume="0"` sont ignorés : leur son n'est pas entendu. Un élément sans
/// `data-start` n'est pas un clip.
pub fn clips_medias(
    html: &str,
    dossier_html: &str,
    decalage_s: f64,
    durees_sources: &BTreeMap<String, f64>,
) -> Vec<ClipMedia> {
    clips_et_muets(html, dossier_html, decalage_s, durees_sources).0
}

fn clips_et_muets(
    html: &str,
    dossier_html: &str,
    decalage_s: f64,
    durees_sources: &BTreeMap<String, f64>,
) -> (Vec<ClipMedia>, usize) {
    let mut clips = Vec::new();
    let mut muets = 0;
    for b in balises(html) {
        if b.nom != "video" && b.nom != "audio" {
            continue;
        }
        let Some(source) = b.attr("src").and_then(|s| resoudre(dossier_html, s)) else {
            continue;
        };
        if !source.starts_with("sources/") {
            continue;
        }
        let Some(debut) = nombre(&b, "data-start") else {
            continue;
        };
        if b.attr("muted")
            .is_some_and(|v| !v.eq_ignore_ascii_case("false"))
            || nombre(&b, "data-volume").is_some_and(|v| v <= 0.0)
        {
            muets += 1;
            continue;
        }
        let decalage_source_s = nombre(&b, "data-media-start").unwrap_or(0.0).max(0.0);
        let duree_s = nombre(&b, "data-duration").or_else(|| {
            durees_sources
                .get(&source)
                .map(|d| (d - decalage_source_s).max(0.0))
        });
        clips.push(ClipMedia {
            id: b.attr("id").map(str::to_string),
            source,
            debut_s: debut + decalage_s,
            duree_s,
            decalage_source_s,
        });
    }
    (clips, muets)
}

/// Les sous-compositions (`data-composition-src`) : chemin relatif au projet et début dans l'hôte.
/// L'appelant relit chaque fichier avec [`clips_medias`] et `decalage_s` = début de l'hôte.
pub fn sous_compositions(html: &str, dossier_html: &str) -> Vec<(String, f64)> {
    balises(html)
        .into_iter()
        .filter_map(|b| {
            let chemin = resoudre(dossier_html, b.attr("data-composition-src")?)?;
            Some((chemin, nombre(&b, "data-start").unwrap_or(0.0)))
        })
        .collect()
}

/// Remet dans le temps de la vidéo finale les mots de chaque clip.
///
/// Un mot est gardé si plus de la moitié de sa durée tombe dans la fenêtre `[media-start, media-start + durée]`
/// (un mot de durée nulle, si son début y tombe) ; un mot coupé est tronqué aux bords du clip. Les mots sont
/// triés par début. Renvoie aussi les sources des clips qui n'ont pas de transcription (sans doublon).
pub fn recaler_mots(
    clips: &[ClipMedia],
    transcriptions: &BTreeMap<String, Vec<MotHorodate>>,
) -> (Vec<MotHorodate>, Vec<String>) {
    let mut mots = Vec::new();
    let mut manquantes: Vec<String> = Vec::new();
    for clip in clips {
        let Some(source) = transcriptions.get(&clip.source) else {
            if !manquantes.contains(&clip.source) {
                manquantes.push(clip.source.clone());
            }
            continue;
        };
        let (a, b) = (
            clip.decalage_source_s,
            clip.duree_s
                .map_or(f64::INFINITY, |d| clip.decalage_source_s + d),
        );
        for m in source {
            let d = m.fin_s - m.debut_s;
            let garde = if d <= 0.0 {
                m.debut_s >= a && m.debut_s <= b
            } else {
                (m.fin_s.min(b) - m.debut_s.max(a)) / d > 0.5
            };
            if !garde {
                continue;
            }
            mots.push(MotHorodate {
                texte: m.texte.clone(),
                debut_s: clip.debut_s + (m.debut_s.max(a) - a),
                fin_s: clip.debut_s + (m.fin_s.min(b).max(m.debut_s.max(a)) - a),
            });
        }
    }
    mots.sort_by(|x, y| x.debut_s.total_cmp(&y.debut_s));
    (mots, manquantes)
}

/// Résultat du recalage d'une composition.
#[derive(Debug, Clone, PartialEq)]
pub struct ResultatRecalage {
    pub clips: Vec<ClipMedia>,
    pub mots: Vec<MotHorodate>,
    pub sous_titres: Vec<SousTitre>,
    /// Sources de clips entendus qui n'ont pas de transcription : à transcrire (ce n'est pas une erreur).
    pub sans_transcription: Vec<String>,
    /// Nombre de clips ignorés parce que muets.
    pub clips_muets_ignores: usize,
}

/// Du HTML d'une composition aux sous-titres dans le temps de la vidéo finale.
pub fn sous_titres_depuis_composition(
    html: &str,
    dossier_html: &str,
    decalage_s: f64,
    durees_sources: &BTreeMap<String, f64>,
    transcriptions: &BTreeMap<String, Vec<MotHorodate>>,
    regles: &ReglesSousTitres,
) -> ResultatRecalage {
    let (clips, clips_muets_ignores) =
        clips_et_muets(html, dossier_html, decalage_s, durees_sources);
    let (mots, sans_transcription) = recaler_mots(&clips, transcriptions);
    let sous_titres = regrouper(&mots, regles);
    ResultatRecalage {
        clips,
        mots,
        sous_titres,
        sans_transcription,
        clips_muets_ignores,
    }
}

// ───────────────────────────── Tests ─────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;

    /// Mots de 0,3 s qui s'enchaînent, à partir de `debut`.
    fn mots(texte: &str, debut: f64) -> Vec<MotHorodate> {
        texte
            .split_whitespace()
            .enumerate()
            .map(|(i, t)| MotHorodate::new(t, debut + i as f64 * 0.3, debut + (i + 1) as f64 * 0.3))
            .collect()
    }

    fn regr(m: &[MotHorodate]) -> Vec<SousTitre> {
        regrouper(m, &ReglesSousTitres::default())
    }

    fn texte(s: &SousTitre) -> String {
        s.lignes.join(" / ")
    }

    fn verifie_invariants(s: &[SousTitre]) {
        let r = ReglesSousTitres::default();
        for (i, x) in s.iter().enumerate() {
            assert!(x.fin_s > x.debut_s, "durée nulle : {x:?}");
            assert!(
                x.fin_s - x.debut_s <= r.duree_max_s + 1e-9,
                "trop long : {x:?}"
            );
            assert!(x.lignes.len() <= 2, "trop de lignes : {x:?}");
            if i > 0 {
                assert!(
                    s[i - 1].fin_s <= x.debut_s + 1e-9,
                    "chevauchement : {:?} {x:?}",
                    s[i - 1]
                );
            }
        }
    }

    #[test]
    fn phrase_courte_une_ligne() {
        let s = regr(&mots("Bonjour tout le monde", 1.0));
        assert_eq!(s.len(), 1);
        assert_eq!(s[0].lignes, vec!["Bonjour tout le monde"]);
        assert!((s[0].debut_s - 1.0).abs() < 1e-9);
    }

    #[test]
    fn vide_donne_rien() {
        assert!(regr(&[]).is_empty());
        assert!(regr(&[MotHorodate::new("  ", 0.0, 1.0)]).is_empty());
    }

    #[test]
    fn coupe_apres_ponctuation_forte() {
        let s = regr(&mots(
            "On commence par le début. Ensuite vient la suite du propos.",
            0.0,
        ));
        assert_eq!(s.len(), 2, "{s:?}");
        assert_eq!(s[0].lignes, vec!["On commence par le début."]);
        verifie_invariants(&s);
    }

    #[test]
    fn point_d_interrogation_et_exclamation_coupent() {
        let s = regr(&mots(
            "Vous venez demain matin ? Oui bien sûr, avec plaisir !",
            0.0,
        ));
        assert_eq!(s.len(), 2, "{s:?}");
        assert_eq!(s[0].lignes, vec!["Vous venez demain matin ?"]);
    }

    #[test]
    fn phrase_trop_courte_ne_coupe_pas_sur_le_point() {
        // « Oui. » dure 0,3 s : sous 1,5 s, on continue avec la phrase suivante.
        let s = regr(&mots("Oui. Bien sûr que je viens", 0.0));
        assert_eq!(s.len(), 1, "{s:?}");
        assert_eq!(s[0].lignes, vec!["Oui. Bien sûr que je viens"]);
    }

    #[test]
    fn coupe_sur_pause() {
        let mut m = mots("une première partie", 0.0);
        m.extend(mots("puis une seconde", 2.0)); // pause de 1,1 s
        let s = regr(&m);
        assert_eq!(s.len(), 2);
        assert_eq!(texte(&s[0]), "une première partie");
        assert_eq!(texte(&s[1]), "puis une seconde");
    }

    #[test]
    fn pause_de_exactement_0_4_ne_coupe_pas() {
        let mut m = mots("un deux trois", 0.0); // fin 0,9
        m.extend(mots("quatre cinq", 1.3));
        assert_eq!(regr(&m).len(), 1);
    }

    #[test]
    fn deux_lignes_de_42_max() {
        let t =
            "Il y a des jours où tout semble facile et d'autres où chaque pas demande un effort";
        let s = regr(&mots(t, 0.0));
        for x in &s {
            for l in &x.lignes {
                assert!(l.chars().count() <= 42, "ligne trop longue : {l}");
            }
        }
        verifie_invariants(&s);
        let rejoint: Vec<String> = s.iter().flat_map(|x| x.lignes.clone()).collect();
        assert_eq!(rejoint.join(" "), t);
    }

    #[test]
    fn lignes_equilibrees() {
        let s = regr(&mots(
            "une phrase assez longue pour passer sur deux lignes bien",
            0.0,
        ));
        assert_eq!(s.len(), 1);
        assert_eq!(s[0].lignes.len(), 2);
        let (a, b) = (
            s[0].lignes[0].chars().count(),
            s[0].lignes[1].chars().count(),
        );
        assert!((a as i64 - b as i64).abs() <= 8, "{:?}", s[0].lignes);
    }

    #[test]
    fn long_texte_se_coupe_en_plusieurs() {
        let t = "mot ".repeat(60);
        let s = regr(&mots(&t, 0.0));
        assert!(s.len() >= 3);
        verifie_invariants(&s);
    }

    #[test]
    fn duree_max_6_secondes() {
        // Mots courts mais lents : 1 s chacun.
        let m: Vec<MotHorodate> = (0..20)
            .map(|i| MotHorodate::new("ah", i as f64, i as f64 + 1.0))
            .collect();
        let s = regr(&m);
        assert!(s.len() >= 4);
        verifie_invariants(&s);
    }

    #[test]
    fn mot_tres_long_clampe_a_6_s() {
        let s = regr(&[MotHorodate::new("hum", 0.0, 12.0)]);
        assert_eq!(s.len(), 1);
        assert!((s[0].fin_s - 6.0).abs() < 1e-9);
    }

    #[test]
    fn duree_min_etendue_sans_chevaucher() {
        let mut m = vec![MotHorodate::new("Oui.", 0.0, 0.3)];
        m.extend(mots("Alors on y va ensemble maintenant", 0.9)); // pause 0,6 : coupe
        let s = regr(&m);
        assert_eq!(s.len(), 2);
        // 1,5 s voulues mais le suivant commence à 0,9.
        assert!((s[0].fin_s - 0.9).abs() < 1e-9, "{:?}", s[0]);
        verifie_invariants(&s);
    }

    #[test]
    fn duree_min_etendue_quand_la_place_existe() {
        let s = regr(&[MotHorodate::new("Oui.", 1.0, 1.3)]);
        assert!((s[0].fin_s - 2.5).abs() < 1e-9);
    }

    #[test]
    fn mots_de_duree_nulle_prennent_le_temps_du_voisin() {
        let m = vec![
            MotHorodate::new("alors", 0.0, 0.0),
            MotHorodate::new("on", 0.5, 0.5),
            MotHorodate::new("y", 0.5, 0.5),
            MotHorodate::new("va", 0.8, 1.2),
        ];
        let n = normaliser(&m);
        assert!((n[0].fin - 0.5).abs() < 1e-9);
        assert!((n[1].fin - 0.8).abs() < 1e-9);
        assert!((n[2].fin - 0.8).abs() < 1e-9);
        assert_eq!(regr(&m).len(), 1);
    }

    #[test]
    fn dernier_mot_nul_recoit_une_duree() {
        let n = normaliser(&[MotHorodate::new("fin", 3.0, 3.0)]);
        assert!(n[0].fin > 3.0);
    }

    #[test]
    fn debuts_qui_reculent_sont_remis_en_ordre() {
        let n = normaliser(&[
            MotHorodate::new("a", 1.0, 1.5),
            MotHorodate::new("b", 0.5, 2.0),
        ]);
        assert!(n[1].debut >= n[0].debut);
    }

    #[test]
    fn espace_francaise_conservee() {
        let s = regr(&mots("Comment ça va ? Très bien : merci ; à demain !", 0.0));
        let t: String = s.iter().map(texte).collect::<Vec<_>>().join(" ");
        for p in [" ?", " :", " ;", " !"] {
            assert!(t.contains(p), "{t}");
        }
    }

    #[test]
    fn ponctuation_isolee_collee_au_mot_precedent() {
        let m = vec![
            MotHorodate::new("Vraiment", 0.0, 0.5),
            MotHorodate::new("?", 0.5, 0.6),
            MotHorodate::new("Oui", 0.7, 1.0),
            MotHorodate::new(".", 1.0, 1.1),
        ];
        let s = regr(&m);
        let t: Vec<String> = s.iter().flat_map(|x| x.lignes.clone()).collect();
        assert_eq!(t.join(" "), "Vraiment ? Oui.");
    }

    #[test]
    fn guillemets_ouvrants_seuls_restent_avec_le_mot_suivant() {
        let m = vec![
            MotHorodate::new("Il", 0.0, 0.2),
            MotHorodate::new("dit", 0.2, 0.4),
            MotHorodate::new("«", 0.4, 0.5),
            MotHorodate::new("viens", 0.5, 0.9),
            MotHorodate::new("»", 0.9, 1.0),
        ];
        let s = regr(&m);
        assert_eq!(s[0].lignes, vec!["Il dit « viens »"]);
    }

    #[test]
    fn virgule_coupe_quand_la_ligne_est_pleine() {
        let t = "Quand on arrive au bout du chemin, on se retourne et on regarde tout ce qui a été fait ici";
        let s = regr(&mots(t, 0.0));
        verifie_invariants(&s);
        assert!(s.len() >= 2);
        assert!(texte(&s[0]).ends_with(','), "{s:?}");
    }

    #[test]
    fn jamais_de_chevauchement_avec_mots_qui_se_chevauchent() {
        let m = vec![
            MotHorodate::new("Début.", 0.0, 2.0),
            MotHorodate::new("Suite", 1.0, 3.0),
            MotHorodate::new("encore.", 3.0, 5.0),
        ];
        verifie_invariants(&regr(&m));
    }

    // ── .srt ──

    #[test]
    fn srt_ecriture() {
        let s = vec![
            SousTitre {
                debut_s: 1.25,
                fin_s: 3.9,
                lignes: vec!["Bonjour".into(), "à tous".into()],
            },
            SousTitre {
                debut_s: 3661.5,
                fin_s: 3662.0,
                lignes: vec!["Fin".into()],
            },
        ];
        assert_eq!(
            ecrire_srt(&s),
            "1\n00:00:01,250 --> 00:00:03,900\nBonjour\nà tous\n\n2\n01:01:01,500 --> 01:01:02,000\nFin\n\n"
        );
    }

    #[test]
    fn srt_arrondi_a_la_milliseconde() {
        assert_eq!(formater_temps(0.0006), "00:00:00,001");
        assert_eq!(formater_temps(59.9996), "00:01:00,000");
        assert_eq!(formater_temps(-1.0), "00:00:00,000");
    }

    #[test]
    fn srt_aller_retour() {
        let s = regr(&mots(
            "Il était une fois un petit village. Les gens y vivaient simplement, sans bruit.",
            0.5,
        ));
        let relu = lire_srt(&ecrire_srt(&s)).unwrap();
        assert_eq!(relu.len(), s.len());
        for (a, b) in s.iter().zip(&relu) {
            assert!((a.debut_s - b.debut_s).abs() < 0.001);
            assert!((a.fin_s - b.fin_s).abs() < 0.001);
            assert_eq!(a.lignes, b.lignes);
        }
    }

    #[test]
    fn srt_lecture_tolerante() {
        let brut = "\u{feff}1\r\n00:00:01,000 --> 00:00:02,500\r\nPremier\r\n\r\n\r\n\r\n2\r\n00:00:03.000 --> 00:00:04.000 X1:100\r\nDeux\r\nlignes\r\n\r\n";
        let s = lire_srt(brut).unwrap();
        assert_eq!(s.len(), 2);
        assert_eq!(s[0].lignes, vec!["Premier"]);
        assert_eq!(s[1].lignes, vec!["Deux", "lignes"]);
        assert!((s[1].debut_s - 3.0).abs() < 1e-9);
    }

    #[test]
    fn srt_sans_ligne_vide_entre_blocs_et_sans_numero() {
        let s = lire_srt("00:00:01,000 --> 00:00:02,000\nA\n2\n00:00:03,000 --> 00:00:04,000\nB")
            .unwrap();
        assert_eq!(s.len(), 2);
        assert_eq!(s[0].lignes, vec!["A"]);
        assert_eq!(s[1].lignes, vec!["B"]);
    }

    #[test]
    fn srt_horodatage_illisible() {
        let e = lire_srt("1\n00:00:xx,000 --> 00:00:02,000\nA\n").unwrap_err();
        assert!(matches!(e, ErreurSrt::Horodatage { ligne: 2, .. }));
        assert_eq!(lire_srt("").unwrap(), vec![]);
    }

    #[test]
    fn srt_temps_courts() {
        assert_eq!(lire_temps("01:02,5"), Some(62.5));
        assert_eq!(lire_temps("1:00:00,000"), Some(3600.0));
        assert_eq!(lire_temps("abc"), None);
    }

    // ── Recalage ──

    const HTML: &str = r#"<!doctype html>
<html><body>
<!-- <video src="../../sources/commente.mp4" data-start="0"></video> -->
<script>const x = '<video src="../../sources/script.mp4" data-start="0">';</script>
<div id="root" data-composition-id="principal" data-start="0" data-duration="30">
  <video id="plan-a" class="clip" src="../../sources/interview.mp4" playsinline
         data-has-audio="true" data-start="0" data-duration="10"></video>
  <video id="plan-b" class="clip" src="../../sources/plan-coupe.mp4" playsinline muted
         data-start="10" data-duration="6" data-media-start="3.5"></video>
  <VIDEO id='plan-c' class=clip src=../../sources/interview.mp4 data-start=10 data-duration=5 data-media-start=20></VIDEO>
  <audio id="musique" src="../../sources/musique.mp3" data-start="0" data-duration="30" data-volume="0"></audio>
  <audio id="voix" src="../../sources/genere/voix.wav" data-start="15"></audio>
  <img src="../../sources/photo.jpg" data-start="0" data-duration="3">
  <video src="https://exemple.fr/x.mp4" data-start="0"></video>
  <video src="../../ailleurs/x.mp4" data-start="0"></video>
  <video src="../../sources/sans-start.mp4"></video>
</div></body></html>"#;

    fn durees() -> BTreeMap<String, f64> {
        BTreeMap::from([("sources/genere/voix.wav".to_string(), 8.0)])
    }

    #[test]
    fn clips_trouves() {
        let (c, muets) = clips_et_muets(HTML, "scenes/16x9", 0.0, &durees());
        let ids: Vec<_> = c.iter().map(|x| x.id.clone().unwrap()).collect();
        assert_eq!(ids, ["plan-a", "plan-c", "voix"]);
        assert_eq!(muets, 2); // plan-b (muted) et musique (volume 0)
        assert_eq!(c[0].source, "sources/interview.mp4");
        assert_eq!(c[1].decalage_source_s, 20.0);
        assert_eq!(c[1].debut_s, 10.0);
        assert_eq!(c[1].duree_s, Some(5.0));
        assert_eq!(c[2].duree_s, Some(8.0)); // durée de la source
    }

    #[test]
    fn clip_sans_duree_ni_source_connue() {
        let c = clips_medias(HTML, "scenes/16x9", 0.0, &BTreeMap::new());
        assert_eq!(c.last().unwrap().duree_s, None);
    }

    #[test]
    fn chemin_depuis_scenes_index() {
        let c = clips_medias(
            r#"<video src="../sources/a%20b.mp4?v=2" data-start="1"></video>"#,
            "scenes",
            2.0,
            &BTreeMap::new(),
        );
        assert_eq!(c[0].source, "sources/a b.mp4");
        assert_eq!(c[0].debut_s, 3.0);
    }

    #[test]
    fn sous_compositions_listees() {
        let h = r#"<div data-composition-id="intro" data-composition-src="compositions/intro.html" data-start="4"></div>"#;
        assert_eq!(
            sous_compositions(h, "scenes/16x9"),
            vec![("scenes/16x9/compositions/intro.html".to_string(), 4.0)]
        );
    }

    fn transcriptions() -> BTreeMap<String, Vec<MotHorodate>> {
        let mut t = BTreeMap::new();
        // interview : mots de 1 s, « m0 »… « m39 » de 0 à 40 s.
        t.insert(
            "sources/interview.mp4".to_string(),
            (0..40)
                .map(|i| MotHorodate::new(format!("m{i}"), i as f64, i as f64 + 1.0))
                .collect(),
        );
        t
    }

    #[test]
    fn recalage_deux_clips_meme_source() {
        let (c, _) = clips_et_muets(HTML, "scenes/16x9", 0.0, &BTreeMap::new());
        let clips: Vec<_> = c
            .into_iter()
            .filter(|c| c.source.ends_with("interview.mp4"))
            .collect();
        let (mots, manque) = recaler_mots(&clips, &transcriptions());
        assert!(manque.is_empty());
        // plan-a : m0..m9 à 0..10 ; plan-c : source 20..25 → m20..m24 à 10..15.
        assert_eq!(mots.len(), 15);
        assert_eq!(mots[0].texte, "m0");
        assert_eq!(mots[9].texte, "m9");
        assert_eq!(
            (mots[10].texte.as_str(), mots[10].debut_s, mots[10].fin_s),
            ("m20", 10.0, 11.0)
        );
        assert_eq!((mots[14].texte.as_str(), mots[14].fin_s), ("m24", 15.0));
    }

    #[test]
    fn mot_coupe_garde_si_majoritaire() {
        let clip = ClipMedia {
            id: None,
            source: "sources/a.mp4".into(),
            debut_s: 100.0,
            duree_s: Some(2.0),
            decalage_source_s: 5.0,
        };
        let t = BTreeMap::from([(
            "sources/a.mp4".to_string(),
            vec![
                MotHorodate::new("avant", 3.0, 4.0),       // hors
                MotHorodate::new("minoritaire", 3.5, 6.0), // 40 % dedans : écarté
                MotHorodate::new("majoritaire", 4.8, 5.4), // 0,4/0,6 dedans : gardé, tronqué
                MotHorodate::new("dedans", 5.5, 6.0),
                MotHorodate::new("fin-maj", 6.5, 7.2), // 0,5/0,7 dedans : gardé
                MotHorodate::new("fin-min", 6.9, 8.0), // écarté
                MotHorodate::new("nul", 6.0, 6.0),     // durée nulle dedans : gardé
                MotHorodate::new("apres", 8.0, 9.0),
            ],
        )]);
        let (m, _) = recaler_mots(&[clip], &t);
        let noms: Vec<_> = m.iter().map(|x| x.texte.as_str()).collect();
        assert_eq!(noms, ["majoritaire", "dedans", "nul", "fin-maj"]);
        assert!((m[0].debut_s - 100.0).abs() < 1e-9);
        assert!((m[0].fin_s - 100.4).abs() < 1e-9);
        assert!((m[3].fin_s - 102.0).abs() < 1e-9);
    }

    #[test]
    fn clip_sans_transcription_signale() {
        let r = sous_titres_depuis_composition(
            HTML,
            "scenes/16x9",
            0.0,
            &durees(),
            &transcriptions(),
            &ReglesSousTitres::default(),
        );
        assert_eq!(r.sans_transcription, ["sources/genere/voix.wav"]);
        assert_eq!(r.clips_muets_ignores, 2);
        assert_eq!(r.clips.len(), 3);
        assert!(!r.sous_titres.is_empty());
        verifie_invariants(&r.sous_titres);
        assert!(r.sous_titres.iter().all(|s| s.debut_s < 15.0 + 1e-9));
    }

    #[test]
    fn clip_muet_jamais_sous_titre() {
        let mut t = transcriptions();
        t.insert("sources/plan-coupe.mp4".into(), mots("secret caché", 3.5));
        let r = sous_titres_depuis_composition(
            HTML,
            "scenes/16x9",
            0.0,
            &durees(),
            &t,
            &ReglesSousTitres::default(),
        );
        assert!(r.mots.iter().all(|m| m.texte != "secret"));
        assert!(!r
            .sans_transcription
            .contains(&"sources/plan-coupe.mp4".to_string()));
    }

    #[test]
    fn clip_sans_duree_va_jusqu_a_la_fin_de_la_source() {
        let clip = ClipMedia {
            id: None,
            source: "sources/a.mp4".into(),
            debut_s: 0.0,
            duree_s: None,
            decalage_source_s: 0.5,
        };
        let t = BTreeMap::from([("sources/a.mp4".to_string(), mots("a b c d", 0.0))]);
        let (m, _) = recaler_mots(&[clip], &t);
        let noms: Vec<_> = m.iter().map(|x| x.texte.as_str()).collect();
        assert_eq!(noms, ["c", "d"]); // « a » est avant le décalage, « b » y est à un tiers
    }
}
