//! La génération par les fournisseurs, sans la fenêtre ni la session : choix du modèle, devis, voix par
//! défaut, budget, destination du fichier, fiche et journal des coûts. La session (`sessions.rs`) y ajoute
//! les cartes ; les commandes (`fournisseurs.rs`) s'en servent pour l'écoute d'une voix.
//!
//! # Choix du modèle (`choisir`)
//!
//! 1. `fournisseur` et/ou `modele` demandés : erreur claire s'ils n'existent pas ou servent un autre usage ;
//!    s'il manque l'un des deux, le moins cher des modèles qui conviennent.
//! 2. Sinon la préférence du projet (`fournisseurs_preferes[usage]` = `fournisseur` ou
//!    `fournisseur/modele`), si la clé de ce fournisseur est présente.
//! 3. Sinon le modèle le moins cher (pour cette demande) parmi ceux dont la clé est présente.
//! 4. Aucune clé pour l'usage : le résultat est « clé manquante », avec le modèle le moins cher de chaque
//!    fournisseur et son devis.
//!
//! Vidéo avec son (`son: true`) : seuls les modèles qui déclarent `prix_avec_son` restent candidats (et les
//! options de clé manquante aussi). Sans `son`, le prix est celui sans son ; si le modèle sait faire les deux,
//! `Retenu::devis_autre` donne le prix de l'autre choix pour que la personne puisse basculer sur la carte.
//!
//! # Devis
//!
//! Vidéo : la durée demandée, sinon `duree_min_s` du modèle, sinon 5 s (jamais au-delà de `duree_max_s`) ;
//! quand l'app choisit la durée, la carte le dit. Voix : le nombre de caractères du texte. Image : une image.
//! Pas de prix connu, pas d'appel : le catalogue refuse les modèles sans prix.

use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use champ_core::budget::{self, JournalApp, LigneCout, Montant, StatutCout};
use champ_core::marques::Voix;
use champ_mcp::{DemandeGenerer, DemandeLot, PropositionVoix, UsageGeneration};
use champ_providers::{
    generer, Annulation, Avancement, Catalogue, DemandeDevis, DemandeGeneration, Devis,
    ErreurGeneration, Fournisseur, Modele, RegleDePrix, Usage,
};
use serde_json::json;
use time::OffsetDateTime;

use crate::cartes::{CarteChoixVoix, OptionCle, VoixCarte};

/// Durée d'une vidéo quand rien ne la fixe, en secondes.
pub const DUREE_PAR_DEFAUT_S: f64 = 5.0;
/// Fin du nom de la fiche écrite à côté du fichier généré.
pub const SUFFIXE_FICHE: &str = ".fiche.json";

/// L'usage du catalogue qui correspond à celui de l'outil.
pub fn usage_de(u: UsageGeneration) -> Usage {
    match u {
        UsageGeneration::Video => Usage::Video,
        UsageGeneration::Image => Usage::Image,
        UsageGeneration::Voix => Usage::Voix,
    }
}

/// Nom lisible d'un usage, au singulier.
pub fn libelle_usage(u: Usage) -> &'static str {
    match u {
        Usage::Video => "vidéo",
        Usage::Image => "image",
        Usage::Voix => "voix",
        Usage::Transcription => "transcription",
    }
}

/// Le prix d'un modèle en une ligne, avec le son pour une vidéo : « ≈ 0,10 $/s sans son, 0,15 $/s avec son »,
/// ou « ≈ 0,045 $/s, vidéo seule » quand le modèle ne fait pas de son.
pub fn prix_modele_lisible(m: &Modele) -> String {
    let base = prix_lisible(&m.prix);
    if m.usage != Usage::Video {
        return base;
    }
    match &m.prix_avec_son {
        Some(avec) => format!(
            "{base} sans son, {} avec son",
            prix_lisible(avec).trim_start_matches("≈ ")
        ),
        None => format!("{base}, vidéo seule"),
    }
}

/// Le prix d'un modèle en une ligne : « ≈ 0,08 $/s ».
pub fn prix_lisible(prix: &RegleDePrix) -> String {
    match prix {
        RegleDePrix::Gratuit => "gratuit".to_string(),
        RegleDePrix::ParSeconde { dollars } => format!("≈ {} $/s", dollars_texte(*dollars)),
        RegleDePrix::ParImage { dollars } => format!("≈ {} $/image", dollars_texte(*dollars)),
        RegleDePrix::ParMillierCaracteres { dollars } => {
            format!("≈ {} $/1 000 caractères", dollars_texte(*dollars))
        }
        RegleDePrix::Fixe { dollars } => format!("≈ {} $ par appel", dollars_texte(*dollars)),
    }
}

/// `0.08` → « 0,08 », `0.0004` → « 0,0004 », `12.0` → « 12,00 » : deux décimales au moins, sans rien perdre.
fn dollars_texte(dollars: f64) -> String {
    let micro = Montant::depuis_dollars(dollars).0;
    let mut decimales = format!("{:06}", micro % 1_000_000);
    while decimales.len() > 2 && decimales.ends_with('0') {
        decimales.pop();
    }
    format!("{},{decimales}", micro / 1_000_000)
}

/// Ce qui a été retenu pour une génération : le modèle, le prix et la demande prête à partir.
#[derive(Debug, Clone)]
pub struct Retenu {
    pub fournisseur: Fournisseur,
    pub modele: Modele,
    pub devis: Devis,
    /// Durée prise en compte pour le prix (vidéo).
    pub duree_s: Option<f64>,
    /// Voix retenue (voix).
    pub voix: Option<String>,
    /// Vidéo avec le son du modèle (toujours faux hors vidéo).
    pub son: bool,
    /// Le prix de l'autre choix (avec / sans son), quand le modèle sait faire les deux.
    pub devis_autre: Option<Devis>,
    /// Ce que l'app a décidé à la place de la personne, à lui dire.
    pub note: Option<String>,
    pub demande: DemandeGeneration,
}

/// Résultat de `choisir`.
#[derive(Debug, Clone)]
pub enum Choix {
    Retenu(Box<Retenu>),
    /// Aucune clé : un fournisseur possible par entrée.
    CleManquante(Vec<OptionCle>),
}

/// Ce qu'il faut savoir du projet pour préparer une génération.
pub struct Contexte<'a> {
    /// Dossier du projet (les images de référence en sont relatives).
    pub dossier: &'a Path,
    /// Voix de la marque du projet, s'il y en a une.
    pub voix_marque: Option<&'a Voix>,
}

/// Les fournisseurs dont une clé est rangée dans le coffre.
pub fn cles_presentes(catalogue: &Catalogue) -> Result<HashSet<String>, String> {
    let mut presentes = HashSet::new();
    for f in catalogue.fournisseurs() {
        if champ_secrets::presente(&f.id).map_err(|e| e.to_string())? {
            presentes.insert(f.id.clone());
        }
    }
    Ok(presentes)
}

fn format_en_texte(d: &DemandeGenerer) -> Option<String> {
    d.format
        .and_then(|f| serde_json::to_value(f).ok())
        .and_then(|v| v.as_str().map(str::to_string))
}

fn nombre(x: f64) -> String {
    format!("{x}").replace('.', ",")
}

/// Le son demandé par l'agent (vidéo seulement ; faux par défaut).
fn son_demande(d: &DemandeGenerer) -> bool {
    d.usage == UsageGeneration::Video && d.son == Some(true)
}

/// Le devis d'un modèle pour cette demande, avec la durée retenue et la note qui l'explique.
fn devis_pour(
    modele: &Modele,
    d: &DemandeGenerer,
    son: bool,
) -> Result<(Devis, Option<f64>, Option<String>), String> {
    let mut demande = DemandeDevis::pour(modele.usage);
    demande.son = son;
    let mut duree = None;
    let mut note = None;
    match d.usage {
        UsageGeneration::Video => {
            let p = &modele.parametres;
            let retenue = d.duree_s.unwrap_or_else(|| {
                let defaut = p.duree_min_s.unwrap_or(DUREE_PAR_DEFAUT_S);
                p.duree_max_s.map_or(defaut, |max| defaut.min(max))
            });
            if d.duree_s.is_none() {
                note = Some(format!(
                    "Durée non précisée : {} s retenues pour le prix.",
                    nombre(retenue)
                ));
            }
            duree = Some(retenue);
            demande.duree_s = Some(retenue);
        }
        UsageGeneration::Image => demande.nb_images = Some(1),
        UsageGeneration::Voix => {
            demande.nb_caracteres =
                Some(u32::try_from(d.texte.chars().count()).unwrap_or(u32::MAX));
        }
    }
    champ_providers::devis(modele, &demande)
        .map(|dv| (dv, duree, note))
        .map_err(|e| format!("Devis impossible avec « {} » : {e}.", modele.nom))
}

/// Le moins cher de ces modèles pour cette demande (le premier en cas d'égalité). Les modèles dont le devis
/// échoue sont écartés ; s'ils le sont tous, l'erreur du dernier.
fn moins_cher<'a>(
    candidats: &[(&'a Fournisseur, &'a Modele)],
    d: &DemandeGenerer,
) -> Result<(&'a Fournisseur, &'a Modele), String> {
    let mut meilleur: Option<(Montant, &Fournisseur, &Modele)> = None;
    let mut derniere = String::new();
    for (f, m) in candidats {
        match devis_pour(m, d, son_demande(d)) {
            Ok((dv, _, _)) => {
                if meilleur.is_none_or(|(prix, _, _)| dv.montant < prix) {
                    meilleur = Some((dv.montant, f, m));
                }
            }
            Err(e) => derniere = e,
        }
    }
    meilleur.map(|(_, f, m)| (f, m)).ok_or(derniere)
}

fn voix_par_defaut(
    modele: &Modele,
    fournisseur: &Fournisseur,
    d: &DemandeGenerer,
    ctx: &Contexte,
) -> Result<Option<String>, String> {
    if let Some(v) = &d.voix {
        if let Some(liste) = &modele.parametres.voix {
            if !liste.iter().any(|x| x.eq_ignore_ascii_case(v)) {
                return Err(format!(
                    "La voix « {v} » n'existe pas avec « {} ». Voix disponibles : {}.",
                    modele.nom,
                    liste.join(", ")
                ));
            }
        }
        return Ok(Some(v.clone()));
    }
    if let Some(v) = ctx
        .voix_marque
        .filter(|v| meme_fournisseur(&v.fournisseur, fournisseur))
    {
        return Ok(Some(v.nom.clone()));
    }
    Ok(modele
        .parametres
        .voix
        .as_ref()
        .and_then(|l| l.first().cloned()))
}

/// « Google Gemini TTS » (dans la marque) désigne-t-il le fournisseur « gemini » (nom « Gemini ») ?
pub fn meme_fournisseur(texte: &str, f: &Fournisseur) -> bool {
    let t = texte.trim().to_lowercase();
    [f.id.to_lowercase(), f.nom.to_lowercase()]
        .iter()
        .any(|x| !x.is_empty() && !t.is_empty() && (t == *x || t.contains(x) || x.contains(&t)))
}

/// Prépare la demande pour un modèle choisi : devis, voix, images de référence.
fn retenir(
    f: &Fournisseur,
    m: &Modele,
    d: &DemandeGenerer,
    ctx: &Contexte,
) -> Result<Retenu, String> {
    let son = son_demande(d);
    let (devis, duree_s, note) = devis_pour(m, d, son)?;
    let devis_autre = (d.usage == UsageGeneration::Video && m.prix_avec_son.is_some())
        .then(|| devis_pour(m, d, !son).ok().map(|(dv, _, _)| dv))
        .flatten();
    let voix = if d.usage == UsageGeneration::Voix {
        voix_par_defaut(m, f, d, ctx)?
    } else {
        None
    };
    let mut images = Vec::new();
    for rel in &d.images {
        let chemin = ctx.dossier.join(rel);
        if !chemin.is_file() {
            return Err(format!(
                "L'image de référence « {rel} » n'existe pas dans le projet."
            ));
        }
        images.push(chemin);
    }
    let demande = DemandeGeneration {
        usage: Some(m.usage),
        texte: d.texte.clone(),
        duree_s,
        format: format_en_texte(d),
        voix: voix.clone(),
        images,
        nb_images: (d.usage == UsageGeneration::Image).then_some(1),
        son: (d.usage == UsageGeneration::Video).then_some(son),
    };
    Ok(Retenu {
        fournisseur: f.clone(),
        modele: m.clone(),
        devis,
        duree_s,
        voix,
        son,
        devis_autre,
        note,
        demande,
    })
}

/// Le même modèle avec l'autre choix de son (la personne a basculé sur la carte de coût) : devis et demande
/// recalculés. `Err` : le modèle ne fait pas de son.
pub fn avec_son(retenu: &Retenu, d: &DemandeGenerer, son: bool) -> Result<Retenu, String> {
    if son == retenu.son {
        return Ok(retenu.clone());
    }
    if d.usage != UsageGeneration::Video || (son && retenu.modele.prix_avec_son.is_none()) {
        return Err(format!(
            "Le modèle « {} » ne fait pas de son : vidéo seule.",
            retenu.modele.nom
        ));
    }
    let (devis, _, _) = devis_pour(&retenu.modele, d, son)?;
    let mut r = retenu.clone();
    r.devis_autre = devis_pour(&retenu.modele, d, !son)
        .ok()
        .map(|(dv, _, _)| dv);
    r.devis = devis;
    r.son = son;
    r.demande.son = Some(son);
    Ok(r)
}

/// Un fournisseur possible par entrée : son modèle le moins cher, avec le devis de cette demande.
fn options_cle(
    candidats: &[(&Fournisseur, &Modele)],
    d: &DemandeGenerer,
) -> Result<Vec<OptionCle>, String> {
    let mut ids: Vec<&str> = Vec::new();
    for (f, _) in candidats {
        if !ids.contains(&f.id.as_str()) {
            ids.push(&f.id);
        }
    }
    let mut options = Vec::new();
    let mut derniere = String::new();
    for id in ids {
        let siens: Vec<_> = candidats
            .iter()
            .filter(|(f, _)| f.id == id)
            .copied()
            .collect();
        match moins_cher(&siens, d) {
            Ok((f, m)) => {
                let (dv, _, _) = devis_pour(m, d, son_demande(d))?;
                options.push(OptionCle {
                    fournisseur: f.id.clone(),
                    nom: f.nom.clone(),
                    lien: f.cle.lien.clone(),
                    aide: f.cle.aide.clone(),
                    modele: m.id.clone(),
                    nom_modele: m.nom.clone(),
                    devis: dv.montant,
                    detail: dv.detail,
                });
            }
            Err(e) => derniere = e,
        }
    }
    if options.is_empty() {
        return Err(derniere);
    }
    Ok(options)
}

fn noms_fournisseurs(candidats: &[(&Fournisseur, &Modele)]) -> String {
    let mut ids: Vec<&str> = Vec::new();
    for (f, _) in candidats {
        if !ids.contains(&f.id.as_str()) {
            ids.push(&f.id);
        }
    }
    ids.join(", ")
}

/// Pourquoi `fournisseur` / `modele` ne désignent rien d'utilisable pour cet usage.
fn explication(
    catalogue: &Catalogue,
    usage: Usage,
    candidats: &[(&Fournisseur, &Modele)],
    d: &DemandeGenerer,
) -> String {
    let dispo = format!(
        "Pour {}, il y a : {}.",
        libelle_usage(usage),
        noms_fournisseurs(candidats)
    );
    if let Some(fid) = &d.fournisseur {
        let Some(f) = catalogue.fournisseur(fid) else {
            return format!("Le fournisseur « {fid} » n'existe pas. {dispo}");
        };
        let modeles: Vec<&str> = f
            .modeles
            .iter()
            .filter(|m| m.usage == usage)
            .map(|m| m.id.as_str())
            .collect();
        if modeles.is_empty() {
            return format!(
                "Le fournisseur « {fid} » n'a pas de modèle pour {}. {dispo}",
                libelle_usage(usage)
            );
        }
        if let Some(mid) = &d.modele {
            return match f.modele(mid) {
                Some(m) => format!(
                    "Le modèle « {mid} » de « {fid} » sert à l'usage « {} », pas à « {} ».",
                    libelle_usage(m.usage),
                    libelle_usage(usage)
                ),
                None => format!(
                    "Le modèle « {mid} » n'existe pas chez « {fid} ». Modèles pour {} : {}.",
                    libelle_usage(usage),
                    modeles.join(", ")
                ),
            };
        }
    }
    if let Some(mid) = &d.modele {
        return format!(
            "Aucun modèle « {mid} » pour {}. Appelle fournisseurs_lire pour voir les modèles. {dispo}",
            libelle_usage(usage)
        );
    }
    dispo
}

/// Choisit le modèle (voir l'en-tête du module).
pub fn choisir(
    catalogue: &Catalogue,
    d: &DemandeGenerer,
    preference: Option<&str>,
    presentes: &HashSet<String>,
    ctx: &Contexte,
) -> Result<Choix, String> {
    let usage = usage_de(d.usage);
    let tous = catalogue.par_usage(usage);
    if tous.is_empty() {
        return Err(format!(
            "Aucun fournisseur n'est décrit pour {} : la personne peut en ajouter un dans le dossier \
             « fournisseurs » de son dossier de travail. Propose la voie gratuite.",
            libelle_usage(usage)
        ));
    }
    // Avec son : seuls les modèles qui en font.
    let candidats: Vec<_> = if son_demande(d) {
        tous.iter()
            .filter(|(_, m)| m.prix_avec_son.is_some())
            .copied()
            .collect()
    } else {
        tous.clone()
    };
    if candidats.is_empty() {
        return Err(
            "Aucun modèle de vidéo décrit ne fait de son. Génère sans son (retire « son »), ou propose \
             la voie gratuite."
                .to_string(),
        );
    }
    // 1. Ce que l'agent a demandé.
    if d.fournisseur.is_some() || d.modele.is_some() {
        let voulus: Vec<_> = candidats
            .iter()
            .filter(|(f, m)| {
                d.fournisseur.as_deref().is_none_or(|x| f.id == x)
                    && d.modele.as_deref().is_none_or(|x| m.id == x)
            })
            .copied()
            .collect();
        if voulus.is_empty() {
            let sans_son = tous.iter().any(|(f, m)| {
                d.fournisseur.as_deref().is_none_or(|x| f.id == x)
                    && d.modele.as_deref().is_none_or(|x| m.id == x)
            });
            if son_demande(d) && sans_son {
                let avec: Vec<String> = candidats
                    .iter()
                    .map(|(f, m)| format!("{}/{}", f.id, m.id))
                    .collect();
                return Err(format!(
                    "Ce modèle ne fait pas de son (vidéo seule). Modèles avec son : {}. Choisis l'un d'eux, \
                     ou génère sans son (retire « son »).",
                    avec.join(", ")
                ));
            }
            return Err(explication(catalogue, usage, &tous, d));
        }
        let avec_cle: Vec<_> = voulus
            .iter()
            .filter(|(f, _)| presentes.contains(&f.id))
            .copied()
            .collect();
        if avec_cle.is_empty() {
            return Ok(Choix::CleManquante(options_cle(&voulus, d)?));
        }
        let (f, m) = moins_cher(&avec_cle, d)?;
        return retenir(f, m, d, ctx).map(|r| Choix::Retenu(Box::new(r)));
    }
    // 2. La préférence du projet, si la clé est là.
    if let Some(pref) = preference {
        let (fid, mid) = match pref.split_once('/') {
            Some((f, m)) => (f, Some(m)),
            None => (pref, None),
        };
        let preferes: Vec<_> = candidats
            .iter()
            .filter(|(f, m)| {
                f.id == fid && mid.is_none_or(|x| m.id == x) && presentes.contains(&f.id)
            })
            .copied()
            .collect();
        if !preferes.is_empty() {
            if let Ok((f, m)) = moins_cher(&preferes, d) {
                return retenir(f, m, d, ctx).map(|r| Choix::Retenu(Box::new(r)));
            }
        }
    }
    // 3. Le moins cher parmi ceux dont la clé est présente.
    let avec_cle: Vec<_> = candidats
        .iter()
        .filter(|(f, _)| presentes.contains(&f.id))
        .copied()
        .collect();
    if !avec_cle.is_empty() {
        let (f, m) = moins_cher(&avec_cle, d)?;
        return retenir(f, m, d, ctx).map(|r| Choix::Retenu(Box::new(r)));
    }
    // 4. Aucune clé.
    Ok(Choix::CleManquante(options_cle(&candidats, d)?))
}

// ------------------------------------------------------------------------------------------ Budget

/// Où en est la dépense, et les plafonds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Budget {
    pub depense_projet: Montant,
    pub plafond_projet: Option<Montant>,
    pub depense_mois: Montant,
    pub plafond_mensuel: Option<Montant>,
}

/// « il reste 3,80 $ sur 5,00 $ » ou « pas de plafond ».
fn reste_texte(depense: Montant, plafond: Option<Montant>) -> String {
    match plafond {
        Some(p) => format!(
            "plafond {}, il reste {}",
            p.texte(),
            p.saturating_sub(depense).texte()
        ),
        None => "pas de plafond".to_string(),
    }
}

impl Budget {
    /// Une phrase pour l'agent.
    pub fn texte(&self, avec_projet: bool) -> String {
        let mois = format!(
            "ce mois-ci, tous projets : {} dépensés ({})",
            self.depense_mois.texte(),
            reste_texte(self.depense_mois, self.plafond_mensuel)
        );
        if !avec_projet {
            return format!("Budget : {mois}.");
        }
        format!(
            "Budget : ce projet a dépensé {} ({}) ; {mois}.",
            self.depense_projet.texte(),
            reste_texte(self.depense_projet, self.plafond_projet)
        )
    }
}

// ------------------------------------------------------------------------------------ Destination

/// Un mot sans accent ni majuscule, lettres et chiffres seulement.
fn replier(c: char, sortie: &mut String) {
    match c {
        'à' | 'â' | 'ä' | 'á' | 'À' | 'Â' | 'Ä' => sortie.push('a'),
        'é' | 'è' | 'ê' | 'ë' | 'É' | 'È' | 'Ê' | 'Ë' => sortie.push('e'),
        'î' | 'ï' | 'Î' | 'Ï' => sortie.push('i'),
        'ô' | 'ö' | 'Ô' | 'Ö' => sortie.push('o'),
        'ù' | 'û' | 'ü' | 'Ù' | 'Û' | 'Ü' => sortie.push('u'),
        'ç' | 'Ç' => sortie.push('c'),
        'œ' | 'Œ' => sortie.push_str("oe"),
        'æ' | 'Æ' => sortie.push_str("ae"),
        c if c.is_ascii_alphanumeric() => sortie.push(c.to_ascii_lowercase()),
        _ => sortie.push(' '),
    }
}

/// Les premiers mots du texte, en minuscules sans accent, reliés par des tirets (40 caractères au plus).
pub fn mots_du_texte(texte: &str) -> String {
    let mut plat = String::new();
    texte.chars().for_each(|c| replier(c, &mut plat));
    let mut nom = plat
        .split_whitespace()
        .take(6)
        .collect::<Vec<_>>()
        .join("-");
    nom.truncate(40);
    nom.trim_end_matches('-').to_string()
}

fn date_du_jour(maintenant: OffsetDateTime) -> String {
    let d = maintenant.to_offset(time::UtcOffset::UTC);
    format!("{:04}-{:02}-{:02}", d.year(), u8::from(d.month()), d.day())
}

fn nom_pris(dossier: &Path, nom: &str) -> bool {
    let debut = format!("{nom}.");
    std::fs::read_dir(dossier).is_ok_and(|entrees| {
        entrees
            .flatten()
            .any(|e| e.file_name().to_string_lossy().starts_with(&debut))
    })
}

/// `<dossier>/sources/genere/<nom ou AAAA-MM-JJ-mots>` sans extension, sans jamais écraser un fichier
/// (`-2`, `-3`… si le nom est pris, quelle que soit l'extension).
pub fn destination(
    dossier_projet: &Path,
    d: &DemandeGenerer,
    maintenant: OffsetDateTime,
) -> PathBuf {
    let dossier = dossier_projet.join(champ_mcp::fournisseurs::DOSSIER_GENERE);
    let base = match &d.nom {
        Some(n) => n.clone(),
        None => {
            let mots = mots_du_texte(&d.texte);
            let jour = date_du_jour(maintenant);
            if mots.is_empty() {
                jour
            } else {
                format!("{jour}-{mots}")
            }
        }
    };
    let mut nom = base.clone();
    let mut n = 2;
    while nom_pris(&dossier, &nom) {
        nom = format!("{base}-{n}");
        n += 1;
    }
    dossier.join(nom)
}

// ---------------------------------------------------------------------------------------- Exécution

/// Prépare les outils de génération (Node du pack, SDK) ; `Err` : le message à montrer.
pub type Preparer<'a> = &'a dyn Fn() -> Result<(), String>;

/// `generer`, avec un second essai si les outils de génération manquaient et que `preparer` les a installés.
#[allow(clippy::too_many_arguments)]
pub fn generer_en_preparant(
    f: &Fournisseur,
    m: &Modele,
    cle: &str,
    demande: &DemandeGeneration,
    destination: &Path,
    suivi: &mut dyn FnMut(Avancement),
    annulation: &Annulation,
    preparer: Option<Preparer>,
) -> Result<champ_providers::Resultat, ErreurGeneration> {
    let r = generer(f, m, cle, demande, destination, suivi, annulation);
    match (&r, preparer) {
        (Err(ErreurGeneration::OutilsAbsents), Some(p)) => {
            p().map_err(|e| ErreurGeneration::Demande(format!("préparation impossible : {e}")))?;
            generer(f, m, cle, demande, destination, suivi, annulation)
        }
        _ => r,
    }
}

/// Tout ce qu'il faut pour lancer une génération.
pub struct Execution<'a> {
    pub dossier: &'a Path,
    /// Chemin du projet dans le dossier de travail (clé du journal de l'app).
    pub cle_projet: &'a str,
    pub usage: UsageGeneration,
    pub brute: &'a DemandeGenerer,
    pub retenu: &'a Retenu,
    pub destination: &'a Path,
    pub journal: &'a JournalApp,
    pub annulation: &'a Annulation,
}

/// Comment une génération s'est terminée.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Issue {
    /// `rel` : chemin du fichier relatif au projet ; `montant` : ce qui est compté.
    Reussie {
        rel: String,
        montant: Montant,
    },
    Annulee,
    Echouee(String),
}

/// Nombre de générations en cours dans toute l'app (tous projets confondus).
static GENERATIONS_ACTIVES: AtomicUsize = AtomicUsize::new(0);

/// Compte une génération tant qu'elle vit (même si elle s'arrête par une panique).
struct GenerationActive;

impl GenerationActive {
    fn debut() -> Self {
        GENERATIONS_ACTIVES.fetch_add(1, Ordering::SeqCst);
        Self
    }
}

impl Drop for GenerationActive {
    fn drop(&mut self) {
        GENERATIONS_ACTIVES.fetch_sub(1, Ordering::SeqCst);
    }
}

/// Une génération tourne-t-elle, dans n'importe quel projet ?
pub fn generation_en_cours() -> bool {
    GENERATIONS_ACTIVES.load(Ordering::SeqCst) > 0
}

/// Génère, écrit la fiche et note le journal du projet et celui de l'app (réussie, échouée ou annulée).
/// La clé est lue dans le coffre au dernier moment.
pub fn executer(
    e: &Execution,
    suivi: &mut dyn FnMut(Avancement),
    preparer: Option<Preparer>,
) -> Issue {
    let _active = GenerationActive::debut();
    let debut = OffsetDateTime::now_utc();
    let r = e.retenu;
    let resultat = match champ_secrets::lire(&r.fournisseur.id) {
        Ok(Some(cle)) => generer_en_preparant(
            &r.fournisseur,
            &r.modele,
            cle.exposer(),
            &r.demande,
            e.destination,
            suivi,
            e.annulation,
            preparer,
        ),
        Ok(None) => Err(ErreurGeneration::Demande(format!(
            "aucune clé n'est rangée pour {}",
            r.fournisseur.nom
        ))),
        Err(err) => Err(ErreurGeneration::Demande(err.to_string())),
    };
    let relatif = |fichier: &Path| {
        fichier
            .strip_prefix(e.dossier)
            .unwrap_or(fichier)
            .to_string_lossy()
            .replace('\\', "/")
    };
    let (statut, reel, fichier, issue) = match &resultat {
        Ok(res) => {
            let rel = relatif(&res.fichier);
            let montant = res.cout_reel.unwrap_or(r.devis.montant);
            (
                StatutCout::Reussie,
                res.cout_reel,
                Some(rel.clone()),
                Issue::Reussie { rel, montant },
            )
        }
        Err(ErreurGeneration::Annulee) => (StatutCout::Annulee, None, None, Issue::Annulee),
        Err(err) => (
            StatutCout::Echouee,
            None,
            None,
            Issue::Echouee(err.to_string()),
        ),
    };
    if let Ok(res) = &resultat {
        ecrire_fiche(e, res, debut);
    }
    let ligne = LigneCout {
        date: debut,
        fournisseur: r.fournisseur.id.clone(),
        modele: r.modele.id.clone(),
        usage: r.modele.usage.nom().to_string(),
        devis: r.devis.montant,
        reel,
        fichier,
        statut,
        son: (r.modele.usage == Usage::Video).then_some(r.son),
    };
    if let Err(err) = budget::ajouter_ligne(e.dossier, &ligne) {
        eprintln!("Coûts : journal du projet non mis à jour : {err}");
    }
    if let Err(err) = e.journal.ajouter(e.cle_projet, &ligne) {
        eprintln!("Coûts : journal de l'app non mis à jour : {err}");
    }
    issue
}

/// La fiche `<fichier sans extension>.fiche.json` : de quoi savoir d'où vient le fichier et ce qu'il a coûté.
fn ecrire_fiche(e: &Execution, res: &champ_providers::Resultat, date: OffsetDateTime) {
    let r = e.retenu;
    let b = e.brute;
    let date = date
        .format(&time::format_description::well_known::Rfc3339)
        .unwrap_or_default();
    let fiche = json!({
        "demande": {
            "usage": b.usage,
            "texte": b.texte,
            "raison": b.raison,
            "duree_s": r.duree_s,
            "son": (r.modele.usage == Usage::Video).then_some(r.son),
            "format": r.demande.format,
            "voix": r.voix,
            "images": b.images,
            "nom": b.nom,
        },
        "fournisseur": r.fournisseur.id,
        "nom_fournisseur": r.fournisseur.nom,
        "modele": r.modele.id,
        "nom_modele": r.modele.nom,
        "devis": r.devis.montant,
        "detail_devis": r.devis.detail,
        "cout_reel": res.cout_reel,
        "identifiant_tache": res.identifiant_tache,
        "date": date,
        "fichier": res.fichier.file_name().map(|n| n.to_string_lossy().into_owned()),
    });
    let chemin = PathBuf::from(format!("{}{SUFFIXE_FICHE}", e.destination.display()));
    let ecrit = serde_json::to_string_pretty(&fiche)
        .map_err(|err| err.to_string())
        .and_then(|t| std::fs::write(&chemin, t + "\n").map_err(|err| err.to_string()));
    if let Err(err) = ecrit {
        eprintln!("Génération : fiche {} non écrite : {err}", chemin.display());
    }
}

// ------------------------------------------------------------------------------------ Lot d'images

/// Les fichiers d'un storyboard : `(dossier, un chemin sans extension par image)`.
///
/// Le dossier est `sources/genere/storyboard`, ou `storyboard-2`, `storyboard-3`… s'il contient déjà des
/// fichiers : un storyboard précédent n'est jamais écrasé. Chaque image prend son `nom`, sinon son rang sur
/// deux chiffres (`01`, `02`…) ; deux images ne portent jamais le même nom.
pub fn destinations_lot(dossier_projet: &Path, lot: &DemandeLot) -> (PathBuf, Vec<PathBuf>) {
    let genere = dossier_projet.join(champ_mcp::fournisseurs::DOSSIER_GENERE);
    let base = champ_mcp::fournisseurs::DOSSIER_STORYBOARD;
    let est_libre = |nom: &str| {
        let d = genere.join(nom);
        !d.exists() || std::fs::read_dir(&d).is_ok_and(|mut e| e.next().is_none())
    };
    let mut nom = base.to_string();
    let mut n = 2;
    while !est_libre(&nom) {
        nom = format!("{base}-{n}");
        n += 1;
    }
    let dossier = genere.join(nom);
    let mut pris: Vec<String> = Vec::new();
    let chemins = lot
        .images
        .iter()
        .enumerate()
        .map(|(i, image)| {
            let souhaite = image.nom.clone().unwrap_or_else(|| format!("{:02}", i + 1));
            let mut nom = souhaite.clone();
            let mut n = 2;
            while pris.iter().any(|p| p.eq_ignore_ascii_case(&nom)) {
                nom = format!("{souhaite}-{n}");
                n += 1;
            }
            pris.push(nom.clone());
            dossier.join(nom)
        })
        .collect();
    (dossier, chemins)
}

// ------------------------------------------------------------------------------------- Choix de voix

fn fournisseur_de_voix<'a>(catalogue: &'a Catalogue, texte: &str) -> Option<&'a Fournisseur> {
    let voix: Vec<&Fournisseur> = catalogue
        .fournisseurs()
        .iter()
        .filter(|f| f.modeles.iter().any(|m| m.usage == Usage::Voix))
        .collect();
    let t = texte.trim().to_lowercase();
    voix.iter()
        .find(|f| f.id.to_lowercase() == t || f.nom.to_lowercase() == t)
        .or_else(|| voix.iter().find(|f| meme_fournisseur(texte, f)))
        .copied()
}

fn voix_carte(
    catalogue: &Catalogue,
    fournisseur: &str,
    voix: &str,
    modele: Option<&str>,
) -> VoixCarte {
    let f = fournisseur_de_voix(catalogue, fournisseur);
    let m = f.and_then(|f| {
        modele.and_then(|x| {
            f.modeles.iter().find(|m| {
                m.usage == Usage::Voix && (m.id == x || m.nom.eq_ignore_ascii_case(x.trim()))
            })
        })
    });
    VoixCarte {
        fournisseur: f.map_or_else(|| fournisseur.to_string(), |f| f.id.clone()),
        nom_fournisseur: f.map_or_else(|| fournisseur.to_string(), |f| f.nom.clone()),
        connu: f.is_some(),
        voix: voix.to_string(),
        modele: m
            .map(|m| m.id.clone())
            .or_else(|| modele.map(str::to_string)),
        nom_modele: m
            .map(|m| m.nom.clone())
            .or_else(|| modele.map(str::to_string)),
        pourquoi: None,
        marque: false,
    }
}

/// La carte « Choisis une voix » : les voix de l'agent, les fournisseurs reconnus dans le catalogue, et la
/// voix de la marque présélectionnée (si elle est déjà dans la liste) ou ajoutée en tête.
pub fn carte_choix_voix(
    catalogue: &Catalogue,
    proposition: &PropositionVoix,
    voix_marque: Option<&Voix>,
) -> CarteChoixVoix {
    let mut voix: Vec<VoixCarte> = proposition
        .voix
        .iter()
        .map(|v| VoixCarte {
            pourquoi: v.pourquoi.clone(),
            ..voix_carte(catalogue, &v.fournisseur, &v.voix, v.modele.as_deref())
        })
        .collect();
    let mut preselection = None;
    if let Some(m) = voix_marque.filter(|v| !v.nom.trim().is_empty()) {
        let marque = voix_carte(catalogue, &m.fournisseur, m.nom.trim(), None);
        let deja = voix.iter().position(|v| {
            v.voix.eq_ignore_ascii_case(&marque.voix)
                && if marque.connu && v.connu {
                    v.fournisseur == marque.fournisseur
                } else {
                    v.fournisseur.eq_ignore_ascii_case(&marque.fournisseur)
                }
        });
        match deja {
            Some(i) => {
                voix[i].marque = true;
                preselection = Some(i);
            }
            None => {
                voix.insert(
                    0,
                    VoixCarte {
                        marque: true,
                        pourquoi: Some("La voix de la marque.".into()),
                        ..marque
                    },
                );
                preselection = Some(0);
            }
        }
    }
    CarteChoixVoix {
        voix,
        texte_essai: proposition.texte_essai.clone(),
        preselection,
    }
}

// ------------------------------------------------------------------------------- Texte pour l'agent

/// La réponse de `fournisseurs_lire` : la voie gratuite, les modèles avec leur prix, la présence d'une clé
/// (jamais la clé) et le budget. `voix_marque` : la voix de la marque du projet, s'il y en a une.
pub fn texte_lire(
    catalogue: &Catalogue,
    presentes: &HashSet<String>,
    usage: Option<UsageGeneration>,
    preferences: &BTreeMap<String, String>,
    voix_marque: Option<&Voix>,
    budget: &Budget,
    avec_projet: bool,
) -> String {
    let usages = match usage {
        Some(u) => vec![u],
        None => vec![
            UsageGeneration::Video,
            UsageGeneration::Image,
            UsageGeneration::Voix,
        ],
    };
    let mut t = String::new();
    for u in usages {
        let us = usage_de(u);
        t.push_str(&format!("## {}\n", majuscule(u.libelle())));
        t.push_str(&format!("- Voie gratuite : {}\n", voie_gratuite(u)));
        let modeles = catalogue.par_usage(us);
        if modeles.is_empty() {
            t.push_str("- Aucun fournisseur décrit pour cet usage.\n");
        }
        for (f, m) in modeles {
            let cle = if presentes.contains(&f.id) {
                "clé présente"
            } else {
                "clé absente"
            };
            let mut ligne = format!(
                "- {} ({cle}) : {} — fournisseur=\"{}\", modele=\"{}\" — {}",
                f.nom,
                m.nom,
                f.id,
                m.id,
                prix_modele_lisible(m)
            );
            let p = &m.parametres;
            match (p.duree_min_s, p.duree_max_s) {
                (Some(a), Some(b)) => {
                    ligne.push_str(&format!(", durée de {} à {} s", nombre(a), nombre(b)))
                }
                (Some(a), None) => ligne.push_str(&format!(", durée d'au moins {} s", nombre(a))),
                (None, Some(b)) => ligne.push_str(&format!(", durée d'au plus {} s", nombre(b))),
                (None, None) => {}
            }
            if let Some(formats) = &p.formats {
                ligne.push_str(&format!(", formats {}", formats.join(" ")));
            }
            if let Some(voix) = &p.voix {
                ligne.push_str(&format!(", voix : {}", voix.join(", ")));
            }
            if let Some(g) = &m.gratuit_jusqu_a {
                ligne.push_str(&format!(" ({g})"));
            }
            ligne.push_str(&format!(" [prix relevés le {}]", f.prix_verifies_le));
            t.push_str(&ligne);
            t.push('\n');
        }
        if let Some(pref) = preferences.get(us.nom()) {
            t.push_str(&format!("- Préférence du projet : {pref}\n"));
        }
        if u == UsageGeneration::Voix {
            if let Some(v) = voix_marque {
                t.push_str(&format!(
                    "- Voix de la marque : {} ({})\n",
                    v.nom, v.fournisseur
                ));
            }
        }
        t.push('\n');
    }
    t.push_str(&budget.texte(avec_projet));
    t.push_str(
        "\n\nPropose toujours aussi la voie gratuite. La personne voit le prix avant tout appel.",
    );
    t
}

fn majuscule(s: &str) -> String {
    let mut c = s.chars();
    c.next()
        .map(|p| p.to_uppercase().collect::<String>() + c.as_str())
        .unwrap_or_default()
}

/// La voie sans fournisseur, par usage.
pub fn voie_gratuite(u: UsageGeneration) -> &'static str {
    match u {
        UsageGeneration::Video => {
            "composer avec les images, les vidéos et le texte animé du projet (rien à payer)."
        }
        UsageGeneration::Image => {
            "partir des images des sources du projet, ou dessiner avec des formes et du texte."
        }
        UsageGeneration::Voix => {
            "pas de voix de synthèse : la voix de la personne, des sous-titres ou du texte à l'écran."
        }
    }
}

/// Les requêtes reçues par le faux SDK jusqu'ici, une par génération (voir `faux-generer.mjs`).
#[cfg(test)]
pub(crate) fn requetes_du_faux_sdk() -> Vec<serde_json::Value> {
    let chemin = std::env::var("CHAMP_FAUX_REQUETES").unwrap_or_default();
    std::fs::read_to_string(chemin)
        .unwrap_or_default()
        .lines()
        .filter_map(|l| serde_json::from_str(l).ok())
        .collect()
}

/// Un faux SDK (script Node de `tests/support/faux-generer.mjs`) configuré pour tout le processus de test :
/// aucune installation npm, aucun réseau.
#[cfg(test)]
pub(crate) mod faux_sdk {
    use std::sync::Once;

    const FAUX: &str = include_str!("../tests/support/faux-generer.mjs");

    /// Le SDK installé de façade (`node_modules/ai`), et un Node qui charge d'abord le faux script : il
    /// répond à la requête et s'arrête avant que le vrai `generer.mjs` ne démarre.
    pub(crate) fn configurer() {
        static UNE_FOIS: Once = Once::new();
        UNE_FOIS.call_once(|| {
            let dossier = tempfile::tempdir().unwrap().keep();
            std::fs::create_dir_all(dossier.join("node_modules/ai")).unwrap();
            std::fs::write(dossier.join("node_modules/ai/package.json"), "{}").unwrap();
            std::fs::write(dossier.join("generer.mjs"), "").unwrap();
            let faux = dossier.join("faux-generer.mjs");
            std::fs::write(&faux, FAUX).unwrap();
            let chemin = faux.to_string_lossy().replace('\\', "/");
            let url = if chemin.starts_with('/') {
                format!("file://{chemin}")
            } else {
                format!("file:///{chemin}")
            };
            std::env::set_var("CHAMP_FAUX_REQUETES", dossier.join("requetes.jsonl"));
            std::env::set_var("NODE_OPTIONS", format!("--import {url}"));
            champ_providers::configurer_sdk(champ_providers::EnvironnementSdk {
                node: "node".into(),
                dossier_installation: dossier,
            });
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use champ_providers::description::lire_fournisseur;

    fn fournisseur(id: &str, modeles: &str) -> Fournisseur {
        let texte = format!(
            r#"nom = "{id}"
site = "https://exemple.test"
protocole = "ai-sdk"
paquet = "fal"
adresse_base = "http://127.0.0.1:1"
prix_verifies_le = "2026-11-30"
[cle]
libelle = "Clé"
lien = "https://exemple.test/cles"
{modeles}"#
        );
        lire_fournisseur(id, "f.toml", &texte).unwrap()
    }

    fn demande(usage: UsageGeneration) -> DemandeGenerer {
        DemandeGenerer {
            usage,
            texte: "Un phare sous la tempête".into(),
            fournisseur: None,
            modele: None,
            duree_s: None,
            son: None,
            format: None,
            voix: None,
            images: vec![],
            nom: None,
            raison: None,
        }
    }

    #[test]
    fn prix_lisibles() {
        assert_eq!(
            prix_lisible(&RegleDePrix::ParSeconde { dollars: 0.08 }),
            "≈ 0,08 $/s"
        );
        assert_eq!(
            prix_lisible(&RegleDePrix::ParImage { dollars: 0.0004 }),
            "≈ 0,0004 $/image"
        );
        assert_eq!(
            prix_lisible(&RegleDePrix::Fixe { dollars: 12.0 }),
            "≈ 12,00 $ par appel"
        );
        assert_eq!(prix_lisible(&RegleDePrix::Gratuit), "gratuit");
    }

    #[test]
    fn noms_de_fichier_portables_sans_accent() {
        assert_eq!(
            mots_du_texte("Un phare, sous la TEMPÊTE : plan large à l'aube !"),
            "un-phare-sous-la-tempete-plan"
        );
        assert_eq!(mots_du_texte("???"), "");
        assert!(mots_du_texte(&"abcdefghij ".repeat(20)).len() <= 40);
    }

    #[test]
    fn la_destination_n_ecrase_rien() {
        let t = tempfile::tempdir().unwrap();
        let d = demande(UsageGeneration::Image);
        let maintenant = OffsetDateTime::parse(
            "2026-11-30T10:00:00Z",
            &time::format_description::well_known::Rfc3339,
        )
        .unwrap();
        let un = destination(t.path(), &d, maintenant);
        assert_eq!(
            un,
            t.path()
                .join("sources/genere/2026-11-30-un-phare-sous-la-tempete")
        );
        std::fs::create_dir_all(t.path().join("sources/genere")).unwrap();
        std::fs::write(format!("{}.png", un.display()), b"x").unwrap();
        let deux = destination(t.path(), &d, maintenant);
        assert_eq!(
            deux.file_name().unwrap().to_string_lossy(),
            "2026-11-30-un-phare-sous-la-tempete-2"
        );
        let mut avec_nom = demande(UsageGeneration::Image);
        avec_nom.nom = Some("phare".into());
        assert!(destination(t.path(), &avec_nom, maintenant).ends_with("sources/genere/phare"));
    }

    #[test]
    fn video_sans_duree_prend_le_minimum_du_modele_ou_cinq_secondes() {
        let f = fournisseur(
            "f",
            r#"
[[modeles]]
id = "a"
nom = "A"
usage = "video"
prix = { regle = "par_seconde", dollars = 0.1 }
parametres = { duree_min_s = 4.0, duree_max_s = 8.0 }
[[modeles]]
id = "b"
nom = "B"
usage = "video"
prix = { regle = "par_seconde", dollars = 0.1 }
"#,
        );
        let d = demande(UsageGeneration::Video);
        let (dv, duree, note) = devis_pour(f.modele("a").unwrap(), &d, false).unwrap();
        assert_eq!((duree, dv.montant), (Some(4.0), Montant(400_000)));
        assert!(note.unwrap().contains("4 s"));
        let (dv, duree, _) = devis_pour(f.modele("b").unwrap(), &d, false).unwrap();
        assert_eq!((duree, dv.montant), (Some(5.0), Montant(500_000)));
        let mut precise = d.clone();
        precise.duree_s = Some(8.0);
        let (dv, _, note) = devis_pour(f.modele("a").unwrap(), &precise, false).unwrap();
        assert_eq!(dv.montant, Montant(800_000));
        assert!(note.is_none());
        precise.duree_s = Some(30.0);
        assert!(devis_pour(f.modele("a").unwrap(), &precise, false)
            .unwrap_err()
            .contains("Devis impossible"));
    }

    /// Un catalogue de vidéos : un modèle muet (le moins cher) et un modèle qui fait le son.
    fn catalogue_video(avec_modele_sonore: bool) -> Catalogue {
        let t = tempfile::tempdir().unwrap();
        let dossier = t.path().join("fournisseurs");
        std::fs::create_dir_all(&dossier).unwrap();
        let entete = |nom: &str| {
            format!(
                "nom = \"{nom}\"\nsite = \"https://x.test\"\nprotocole = \"ai-sdk\"\npaquet = \"fal\"\nadresse_base = \"http://127.0.0.1:1\"\nprix_verifies_le = \"2026-11-30\"\n[cle]\nlibelle = \"C\"\nlien = \"https://x.test/c\"\n"
            )
        };
        std::fs::write(
            dossier.join("muet.toml"),
            entete("Muet")
                + "[[modeles]]\nid = \"muet/v\"\nnom = \"Vidéo muette\"\nusage = \"video\"\nprix = { regle = \"par_seconde\", dollars = 0.05 }\n",
        )
        .unwrap();
        if avec_modele_sonore {
            std::fs::write(
                dossier.join("sonore.toml"),
                entete("Sonore")
                    + "[[modeles]]\nid = \"sonore/v\"\nnom = \"Vidéo sonore\"\nusage = \"video\"\nprix = { regle = \"par_seconde\", dollars = 0.1 }\nprix_avec_son = { regle = \"par_seconde\", dollars = 0.15 }\nparametres = { durees = [4, 8] }\n",
            )
            .unwrap();
        }
        let (c, w) = Catalogue::charger_avec(&[], Some(&dossier));
        assert!(w.is_empty(), "{w:?}");
        c
    }

    #[test]
    fn prix_de_modele_avec_et_sans_son() {
        let c = catalogue_video(true);
        assert_eq!(
            prix_modele_lisible(c.modele("sonore", "sonore/v").unwrap()),
            "≈ 0,10 $/s sans son, 0,15 $/s avec son"
        );
        assert_eq!(
            prix_modele_lisible(c.modele("muet", "muet/v").unwrap()),
            "≈ 0,05 $/s, vidéo seule"
        );
        let c = catalogue_de_test();
        assert_eq!(
            prix_modele_lisible(c.modele("bon", "bon/img").unwrap()),
            "≈ 0,02 $/image"
        );
    }

    #[test]
    fn avec_son_ne_garde_que_les_modeles_qui_en_font() {
        let c = catalogue_video(true);
        let t = tempfile::tempdir().unwrap();
        let toutes: HashSet<String> = ["muet".to_string(), "sonore".to_string()].into();
        let mut d = demande(UsageGeneration::Video);
        d.duree_s = Some(8.0);
        // Sans demande de son : le moins cher, le muet, au prix sans son.
        let Choix::Retenu(r) = choisir(&c, &d, None, &toutes, &ctx(t.path())).unwrap() else {
            panic!("retenu attendu")
        };
        assert_eq!((r.modele.id.as_str(), r.son), ("muet/v", false));
        assert!(r.devis_autre.is_none(), "le muet n'a pas d'autre choix");
        assert_eq!(r.demande.son, Some(false));

        // Avec son : seul le modèle sonore, prix avec son, et l'autre choix à côté.
        d.son = Some(true);
        let Choix::Retenu(r) = choisir(&c, &d, Some("muet"), &toutes, &ctx(t.path())).unwrap()
        else {
            panic!("retenu attendu")
        };
        assert_eq!((r.modele.id.as_str(), r.son), ("sonore/v", true));
        assert_eq!(r.devis.montant, Montant(1_200_000));
        assert_eq!(r.devis.detail, "8 s × 0,15 $/s (avec son) = 1,20 $");
        assert_eq!(r.devis_autre.as_ref().unwrap().montant, Montant(800_000));
        assert_eq!(r.demande.son, Some(true));

        // Bascule sur la carte : devis recalculé, retour possible.
        let sans = avec_son(&r, &d, false).unwrap();
        assert!(!sans.son && sans.demande.son == Some(false));
        assert_eq!(sans.devis.montant, Montant(800_000));
        assert_eq!(
            sans.devis_autre.as_ref().unwrap().montant,
            Montant(1_200_000)
        );
        assert_eq!(avec_son(&sans, &d, true).unwrap().devis, r.devis);
        // Le muet ne sait pas faire le son.
        let Choix::Retenu(muet) =
            choisir(&c, &demande_muette(), None, &toutes, &ctx(t.path())).unwrap()
        else {
            panic!("retenu attendu")
        };
        assert!(avec_son(&muet, &d, true)
            .unwrap_err()
            .contains("ne fait pas de son"));
    }

    fn demande_muette() -> DemandeGenerer {
        DemandeGenerer {
            duree_s: Some(8.0),
            ..demande(UsageGeneration::Video)
        }
    }

    #[test]
    fn avec_son_clef_manquante_et_modele_sans_son() {
        let c = catalogue_video(true);
        let t = tempfile::tempdir().unwrap();
        let mut d = demande(UsageGeneration::Video);
        d.duree_s = Some(8.0);
        d.son = Some(true);
        // Sans clé : les options sont filtrées aussi (pas de fournisseur muet).
        match choisir(&c, &d, None, &HashSet::new(), &ctx(t.path())).unwrap() {
            Choix::CleManquante(o) => {
                let noms: Vec<_> = o.iter().map(|o| o.fournisseur.as_str()).collect();
                assert_eq!(noms, ["sonore"]);
                assert_eq!(o[0].devis, Montant(1_200_000));
                assert!(o[0].detail.contains("(avec son)"));
            }
            autre => panic!("{autre:?}"),
        }
        // Un modèle muet demandé avec son : message clair, avec les modèles qui en font.
        d.modele = Some("muet/v".into());
        let e = choisir(&c, &d, None, &HashSet::new(), &ctx(t.path())).unwrap_err();
        assert!(
            e.contains("ne fait pas de son") && e.contains("sonore/sonore/v"),
            "{e}"
        );
    }

    #[test]
    fn aucun_modele_avec_son_est_une_reponse_claire() {
        let c = catalogue_video(false);
        let t = tempfile::tempdir().unwrap();
        let mut d = demande(UsageGeneration::Video);
        d.duree_s = Some(8.0);
        d.son = Some(true);
        let e = choisir(&c, &d, None, &["muet".to_string()].into(), &ctx(t.path())).unwrap_err();
        assert!(
            e.contains("ne fait de son") && e.contains("retire « son »"),
            "{e}"
        );
    }

    #[test]
    fn le_texte_pour_l_agent_donne_les_deux_prix() {
        let c = catalogue_video(true);
        let t = texte_lire(
            &c,
            &HashSet::new(),
            Some(UsageGeneration::Video),
            &BTreeMap::new(),
            None,
            &Budget {
                depense_projet: Montant::ZERO,
                plafond_projet: None,
                depense_mois: Montant::ZERO,
                plafond_mensuel: None,
            },
            true,
        );
        assert!(t.contains("≈ 0,10 $/s sans son, 0,15 $/s avec son"), "{t}");
        assert!(t.contains("≈ 0,05 $/s, vidéo seule"), "{t}");
    }

    fn catalogue_de_test() -> Catalogue {
        let t = tempfile::tempdir().unwrap();
        let dossier = t.path().join("fournisseurs");
        std::fs::create_dir_all(&dossier).unwrap();
        let entete = |nom: &str| {
            format!(
                "nom = \"{nom}\"\nsite = \"https://x.test\"\nprotocole = \"ai-sdk\"\npaquet = \"fal\"\nadresse_base = \"http://127.0.0.1:1\"\nprix_verifies_le = \"2026-11-30\"\n[cle]\nlibelle = \"C\"\nlien = \"https://x.test/c\"\n"
            )
        };
        std::fs::write(
            dossier.join("cher.toml"),
            entete("Cher")
                + "[[modeles]]\nid = \"cher/img\"\nnom = \"Image chère\"\nusage = \"image\"\nprix = { regle = \"par_image\", dollars = 0.1 }\n[[modeles]]\nid = \"cher/voix\"\nnom = \"Voix\"\nusage = \"voix\"\nprix = { regle = \"par_millier_caracteres\", dollars = 0.2 }\nparametres = { voix = [\"Ana\", \"Bob\"] }\n",
        )
        .unwrap();
        std::fs::write(
            dossier.join("bon.toml"),
            entete("Bon marché")
                + "[[modeles]]\nid = \"bon/img\"\nnom = \"Image pas chère\"\nusage = \"image\"\nprix = { regle = \"par_image\", dollars = 0.02 }\n",
        )
        .unwrap();
        let (c, w) = Catalogue::charger_avec(&[], Some(&dossier));
        assert!(w.is_empty(), "{w:?}");
        c
    }

    fn ctx(dossier: &Path) -> Contexte<'_> {
        Contexte {
            dossier,
            voix_marque: None,
        }
    }

    fn id_choisi(c: Choix) -> String {
        match c {
            Choix::Retenu(r) => format!("{}/{}", r.fournisseur.id, r.modele.id),
            Choix::CleManquante(o) => panic!("clé manquante : {o:?}"),
        }
    }

    #[test]
    fn le_choix_suit_la_demande_puis_la_preference_puis_le_prix() {
        let c = catalogue_de_test();
        let t = tempfile::tempdir().unwrap();
        let d = demande(UsageGeneration::Image);
        let toutes: HashSet<String> = ["cher".to_string(), "bon".to_string()].into();

        // Sans préférence : le moins cher.
        assert_eq!(
            id_choisi(choisir(&c, &d, None, &toutes, &ctx(t.path())).unwrap()),
            "bon/bon/img"
        );
        // La préférence du projet l'emporte, par fournisseur ou par fournisseur/modèle.
        assert_eq!(
            id_choisi(choisir(&c, &d, Some("cher"), &toutes, &ctx(t.path())).unwrap()),
            "cher/cher/img"
        );
        assert_eq!(
            id_choisi(choisir(&c, &d, Some("cher/cher/img"), &toutes, &ctx(t.path())).unwrap()),
            "cher/cher/img"
        );
        // Une préférence sans clé est ignorée.
        let seul_bon: HashSet<String> = ["bon".to_string()].into();
        assert_eq!(
            id_choisi(choisir(&c, &d, Some("cher"), &seul_bon, &ctx(t.path())).unwrap()),
            "bon/bon/img"
        );
        // Ce que l'agent demande l'emporte.
        let mut explicite = d.clone();
        explicite.fournisseur = Some("cher".into());
        assert_eq!(
            id_choisi(choisir(&c, &explicite, Some("bon"), &toutes, &ctx(t.path())).unwrap()),
            "cher/cher/img"
        );
    }

    #[test]
    fn sans_cle_on_propose_chaque_fournisseur_avec_son_devis() {
        let c = catalogue_de_test();
        let t = tempfile::tempdir().unwrap();
        let d = demande(UsageGeneration::Image);
        match choisir(&c, &d, None, &HashSet::new(), &ctx(t.path())).unwrap() {
            Choix::CleManquante(o) => {
                let noms: Vec<_> = o.iter().map(|o| o.fournisseur.as_str()).collect();
                assert_eq!(noms, ["bon", "cher"]);
                assert_eq!(o[0].devis, Montant(20_000));
                assert_eq!(o[1].devis, Montant(100_000));
                assert_eq!(o[0].lien, "https://x.test/c");
            }
            autre => panic!("{autre:?}"),
        }
        // Un fournisseur demandé, sans clé : une seule option.
        let mut precis = d.clone();
        precis.fournisseur = Some("cher".into());
        match choisir(&c, &precis, None, &HashSet::new(), &ctx(t.path())).unwrap() {
            Choix::CleManquante(o) => assert_eq!(o.len(), 1),
            autre => panic!("{autre:?}"),
        }
    }

    #[test]
    fn erreurs_claires_pour_un_fournisseur_ou_un_modele_inconnu() {
        let c = catalogue_de_test();
        let t = tempfile::tempdir().unwrap();
        let toutes: HashSet<String> = ["cher".to_string(), "bon".to_string()].into();
        let mut d = demande(UsageGeneration::Image);
        d.fournisseur = Some("nimporte".into());
        let e = choisir(&c, &d, None, &toutes, &ctx(t.path())).unwrap_err();
        assert!(e.contains("n'existe pas") && e.contains("bon, cher"), "{e}");
        d.fournisseur = Some("cher".into());
        d.modele = Some("cher/voix".into());
        let e = choisir(&c, &d, None, &toutes, &ctx(t.path())).unwrap_err();
        assert!(e.contains("sert à l'usage « voix »"), "{e}");
        d.modele = Some("zzz".into());
        let e = choisir(&c, &d, None, &toutes, &ctx(t.path())).unwrap_err();
        assert!(e.contains("n'existe pas chez « cher »"), "{e}");
        // Aucun fournisseur pour la vidéo.
        let e = choisir(
            &c,
            &demande(UsageGeneration::Video),
            None,
            &toutes,
            &ctx(t.path()),
        )
        .unwrap_err();
        assert!(e.contains("Aucun fournisseur"), "{e}");
    }

    #[test]
    fn la_voix_vient_de_la_marque_si_le_fournisseur_correspond() {
        let c = catalogue_de_test();
        let t = tempfile::tempdir().unwrap();
        let toutes: HashSet<String> = ["cher".to_string()].into();
        let d = demande(UsageGeneration::Voix);
        let marque = Voix {
            fournisseur: "Cher".into(),
            nom: "Bob".into(),
        };
        let avec = Contexte {
            dossier: t.path(),
            voix_marque: Some(&marque),
        };
        let Choix::Retenu(r) = choisir(&c, &d, None, &toutes, &avec).unwrap() else {
            panic!()
        };
        assert_eq!(r.voix.as_deref(), Some("Bob"));
        assert_eq!(r.devis.montant, Montant(4_800)); // 24 caractères × 0,20 $/1 000.

        let autre = Voix {
            fournisseur: "Autre".into(),
            nom: "Zoé".into(),
        };
        let avec = Contexte {
            dossier: t.path(),
            voix_marque: Some(&autre),
        };
        let Choix::Retenu(r) = choisir(&c, &d, None, &toutes, &avec).unwrap() else {
            panic!()
        };
        assert_eq!(r.voix.as_deref(), Some("Ana"), "première voix du modèle");

        let mut inconnue = d.clone();
        inconnue.voix = Some("Zoé".into());
        let e = choisir(&c, &inconnue, None, &toutes, &avec).unwrap_err();
        assert!(e.contains("Ana, Bob"), "{e}");
    }

    #[test]
    fn une_image_de_reference_absente_est_une_erreur_claire() {
        let c = catalogue_de_test();
        let t = tempfile::tempdir().unwrap();
        let toutes: HashSet<String> = ["bon".to_string()].into();
        let mut d = demande(UsageGeneration::Image);
        d.images = vec!["sources/absente.png".into()];
        let e = choisir(&c, &d, None, &toutes, &ctx(t.path())).unwrap_err();
        assert!(e.contains("sources/absente.png"), "{e}");
    }

    #[test]
    fn le_texte_pour_l_agent_n_a_jamais_la_cle() {
        let c = catalogue_de_test();
        let presentes: HashSet<String> = ["bon".to_string()].into();
        let budget = Budget {
            depense_projet: Montant(1_200_000),
            plafond_projet: Some(Montant(5_000_000)),
            depense_mois: Montant(4_000_000),
            plafond_mensuel: None,
        };
        let t = texte_lire(
            &c,
            &presentes,
            None,
            &BTreeMap::from([("image".to_string(), "bon".to_string())]),
            None,
            &budget,
            true,
        );
        assert!(t.contains("Voie gratuite"));
        assert!(t.contains("Bon marché (clé présente)"));
        assert!(t.contains("Cher (clé absente)"));
        assert!(t.contains("≈ 0,02 $/image"));
        assert!(t.contains("il reste 3,80 $"));
        assert!(t.contains("pas de plafond"));
        assert!(t.contains("Préférence du projet : bon"));
        assert!(t.contains(
            "Propose toujours aussi la voie gratuite. La personne voit le prix avant tout appel."
        ));
    }

    #[test]
    fn la_generation_est_comptee_tant_qu_elle_vit() {
        // D'autres tests lancent des générations en parallèle : on ne vérifie que le « vrai » tant que la garde vit.
        let avant = GENERATIONS_ACTIVES.load(Ordering::SeqCst);
        let garde = GenerationActive::debut();
        assert!(generation_en_cours());
        assert!(GENERATIONS_ACTIVES.load(Ordering::SeqCst) > avant.saturating_sub(1));
        drop(garde);
    }
}
