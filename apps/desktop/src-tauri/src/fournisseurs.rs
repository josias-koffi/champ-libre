//! Les fournisseurs de génération côté app : catalogue, clés, budget et écoute d'une voix.
//!
//! # Pour l'interface
//!
//! Les clés vont **de l'interface au coffre du système** par `cle_enregistrer`, jamais par l'agent ni par
//! une réponse d'outil ; aucune commande ne rend une clé (seulement `cle_presente` et un `apercu` « …a1b2 »).
//!
//! Commandes :
//! - `fournisseurs_lister() -> VueFournisseurs` : par usage (vidéo, image, voix, transcription), la voie
//!   gratuite d'abord, puis chaque fournisseur avec ses modèles, leur prix lisible (« ≈ 0,08 $/s »), si sa
//!   clé est présente, son aperçu, le lien et l'aide pour la trouver ; plus les fichiers invalides ;
//! - `fournisseurs_recharger() -> VueFournisseurs` : relit `<dossier de travail>/fournisseurs/` ;
//! - `cle_enregistrer(fournisseur, cle, sans_test?) -> VueCle` : teste la clé (requête légère et gratuite)
//!   puis la range. En cas d'échec l'erreur est un [`ErreurCle`] : `genre` = `refusee` (clé refusée : ne pas
//!   l'enregistrer), `injoignable` (réseau) ou `autre` ; si `peut_forcer`, l'interface peut proposer
//!   « Enregistrer quand même » en rappelant avec `sans_test: true` ;
//! - `cle_tester(fournisseur)` : reteste la clé rangée ; `cle_retirer(fournisseur)` ;
//! - `budget_lire(projet?) -> VueBudget` ; `plafond_mensuel_ecrire(montant | null)` ;
//!   `projet_plafond_ecrire(projet, montant | null)` ; `couts_lire(projet) -> LigneCout[]` ;
//! - `voix_ecouter(fournisseur, modele?, voix, texte?, accepter) -> ResultatEcoute` : voir [`ResultatEcoute`] ;
//!   en cas d'échec l'erreur est une [`ErreurEcoute`] (`genre` : `cle_manquante`, `plafond`, `preparation`, `autre`).
//!
//! Les montants sont des `Montant` (micro-dollars, un nombre côté TypeScript) ; l'interface les affiche avec
//! sa propre mise en forme ou avec le `texte` quand il est fourni.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, RwLock};

use champ_core::budget::{self, controler, JournalApp, LigneCout, Montant, StatutCout};
use champ_core::projet;
use champ_core::reglages;
use champ_providers::{
    tester_cle, Annulation, AvertissementFichier, Catalogue, DemandeDevis, DemandeGeneration,
    ErreurGeneration, Fournisseur, Modele, Usage,
};
use serde::Serialize;
use tauri::State;
use time::OffsetDateTime;

use crate::apercu::Apercu;
use crate::espace::EtatEspace;
use crate::generation::{self, Budget};
use crate::EtatReglages;

/// Dossier des fichiers de fournisseurs de la personne, dans le dossier de travail.
pub const DOSSIER_FOURNISSEURS: &str = "fournisseurs";

/// Phrase par défaut d'une écoute.
pub const PHRASE_ECOUTE: &str = "Bonjour, voici la voix de ta marque.";

/// Clé du journal de l'app pour les écoutes (elles n'appartiennent à aucun projet).
const PROJET_ECOUTES: &str = "(écoute d'une voix)";

// ---------------------------------------------------------------------------------------------------
// L'état : catalogue, journal, cache

struct Interne {
    dossier_config: PathBuf,
    cache_ecoutes: PathBuf,
    journal: JournalApp,
    catalogue: RwLock<Arc<Catalogue>>,
    avertissements: RwLock<Vec<AvertissementFichier>>,
    travail: Mutex<Option<PathBuf>>,
}

/// Le catalogue des fournisseurs, le journal des coûts de l'app et le cache des écoutes. Se copie à peu de
/// frais (état partagé).
#[derive(Clone)]
pub struct EtatFournisseurs {
    c: Arc<Interne>,
}

impl EtatFournisseurs {
    /// `dossier_config` : celui des réglages (le journal `couts.jsonl` y vit) ; `cache_ecoutes` : dossier
    /// où tombent les écoutes de voix. Le catalogue ne contient que les fichiers livrés tant que
    /// `recharger` n'a pas reçu un dossier de travail.
    pub fn nouveau(dossier_config: PathBuf, cache_ecoutes: PathBuf) -> Self {
        let (catalogue, avertissements) = Catalogue::charger(None);
        Self {
            c: Arc::new(Interne {
                journal: JournalApp::ouvrir(&dossier_config),
                dossier_config,
                cache_ecoutes,
                catalogue: RwLock::new(Arc::new(catalogue)),
                avertissements: RwLock::new(avertissements),
                travail: Mutex::new(None),
            }),
        }
    }

    /// Recharge le catalogue : les fichiers livrés, puis ceux de `<travail>/fournisseurs/`. À appeler au
    /// démarrage et quand le dossier de travail change.
    pub fn recharger(&self, travail: Option<&Path>) {
        *self.c.travail.lock().unwrap_or_else(|e| e.into_inner()) = travail.map(Path::to_path_buf);
        self.recharger_courant();
    }

    /// Relit les fichiers du dossier de travail déjà retenu.
    pub fn recharger_courant(&self) {
        let travail = self
            .c
            .travail
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        let dossier = travail.map(|t| t.join(DOSSIER_FOURNISSEURS));
        let (catalogue, avertissements) = Catalogue::charger(dossier.as_deref());
        *self.c.catalogue.write().unwrap_or_else(|e| e.into_inner()) = Arc::new(catalogue);
        *self
            .c
            .avertissements
            .write()
            .unwrap_or_else(|e| e.into_inner()) = avertissements;
    }

    /// Le catalogue courant.
    pub fn catalogue(&self) -> Arc<Catalogue> {
        self.c
            .catalogue
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    /// Les fichiers de fournisseur qui n'ont pas pu être lus.
    pub fn avertissements(&self) -> Vec<AvertissementFichier> {
        self.c
            .avertissements
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    /// Le journal des coûts de l'app.
    pub fn journal(&self) -> &JournalApp {
        &self.c.journal
    }

    /// Plafond mensuel des réglages (relu sur le disque : toujours à jour).
    pub fn plafond_mensuel(&self) -> Option<Montant> {
        reglages::lire(&self.c.dossier_config)
            .ok()
            .and_then(|r| r.plafond_mensuel)
    }

    /// Où en est la dépense : pour un projet (son dossier) ou, sans projet, seulement pour le mois.
    pub fn budget(&self, dossier_projet: Option<&Path>) -> Budget {
        Budget {
            depense_projet: dossier_projet.map_or(Montant::ZERO, budget::depense_projet),
            plafond_projet: dossier_projet
                .and_then(|d| projet::lire(d).ok())
                .and_then(|p| p.plafond),
            depense_mois: self.c.journal.depense_mois_courant(),
            plafond_mensuel: self.plafond_mensuel(),
        }
    }

    /// Dossier de configuration (réglages, journal des coûts).
    pub fn dossier_config(&self) -> &Path {
        &self.c.dossier_config
    }

    /// Dossier des écoutes (cache de l'app).
    pub fn cache_ecoutes(&self) -> &Path {
        &self.c.cache_ecoutes
    }

    /// Nettoyage du journal de l'app au démarrage (24 mois gardés).
    pub fn nettoyer_journal(&self) {
        if let Err(e) = self.c.journal.nettoyer(OffsetDateTime::now_utc()) {
            eprintln!("Coûts : nettoyage du journal impossible : {e}");
        }
    }
}

// ---------------------------------------------------------------------------------------------------
// Les vues

/// Une voie sans fournisseur payant.
#[derive(Debug, Clone, PartialEq, Serialize, ts_rs::TS)]
#[ts(export)]
pub struct VueVoieGratuite {
    /// « Composer avec tes images et du texte animé »
    pub libelle: String,
    /// Une phrase pour dire ce que ça fait.
    pub detail: String,
}

/// Un modèle d'un fournisseur.
#[derive(Debug, Clone, PartialEq, Serialize, ts_rs::TS)]
#[ts(export)]
pub struct VueModele {
    pub id: String,
    pub nom: String,
    pub description: Option<String>,
    /// « ≈ 0,08 $/s » ; vidéo : « ≈ 0,10 $/s sans son, 0,15 $/s avec son », ou « ≈ 0,045 $/s, vidéo seule ».
    pub prix: String,
    /// Le modèle ne coûte rien.
    pub gratuit: bool,
    /// « offre gratuite, limitée par jour »
    pub gratuit_jusqu_a: Option<String>,
    pub duree_min_s: Option<f64>,
    pub duree_max_s: Option<f64>,
    pub formats: Vec<String>,
    pub voix: Vec<String>,
}

/// Un fournisseur, avec les modèles d'un usage.
#[derive(Debug, Clone, PartialEq, Serialize, ts_rs::TS)]
#[ts(export)]
pub struct VueFournisseur {
    /// Identifiant (nom du fichier) : à passer aux commandes de clé.
    pub id: String,
    pub nom: String,
    pub description: String,
    pub site: String,
    /// Prix relevés le (AAAA-MM-JJ).
    pub prix_verifies_le: String,
    /// « Clé API fal »
    pub libelle_cle: String,
    /// « Où trouver ma clé ? »
    pub lien_cle: String,
    pub aide_cle: Option<String>,
    pub cle_presente: bool,
    /// « …a1b2 » quand la clé est présente.
    pub apercu_cle: Option<String>,
    pub modeles: Vec<VueModele>,
}

/// Un usage : la voie gratuite d'abord, puis les fournisseurs.
#[derive(Debug, Clone, PartialEq, Serialize, ts_rs::TS)]
#[ts(export)]
pub struct VueUsage {
    pub usage: Usage,
    /// « Vidéo », « Image », « Voix », « Transcription »
    pub titre: String,
    pub voie_gratuite: VueVoieGratuite,
    pub fournisseurs: Vec<VueFournisseur>,
}

/// Tout l'écran des fournisseurs.
#[derive(Debug, Clone, PartialEq, Serialize, ts_rs::TS)]
#[ts(export)]
pub struct VueFournisseurs {
    pub usages: Vec<VueUsage>,
    /// Fichiers de fournisseur illisibles ou invalides, avec la raison.
    pub avertissements: Vec<AvertissementFichier>,
    /// Le coffre de clés est indisponible : le message dit quoi faire.
    pub coffre_indisponible: Option<String>,
    /// Dossier où la personne dépose ses fichiers de fournisseur.
    pub dossier_fichiers: Option<String>,
}

fn titre_usage(u: Usage) -> &'static str {
    match u {
        Usage::Video => "Vidéo",
        Usage::Image => "Image",
        Usage::Voix => "Voix",
        Usage::Transcription => "Transcription",
    }
}

fn voie_gratuite(u: Usage) -> VueVoieGratuite {
    let (libelle, detail) = match u {
        Usage::Video => (
            "Composer avec tes images et du texte animé",
            "L'agent monte tes sources, tes images et du texte animé, sur ton ordinateur. Rien à payer.",
        ),
        Usage::Image => (
            "Partir de tes images et de formes dessinées",
            "L'agent réutilise les images de tes sources, ou dessine avec des formes et du texte. Rien à payer.",
        ),
        Usage::Voix => (
            "Ta propre voix, ou du texte à l'écran",
            "Pas de voix de synthèse : ta voix, des sous-titres ou du texte à l'écran. Rien à payer.",
        ),
        Usage::Transcription => (
            "Whisper sur ton ordinateur",
            "La transcription se fait chez toi, sans envoyer tes fichiers ni payer.",
        ),
    };
    VueVoieGratuite {
        libelle: libelle.into(),
        detail: detail.into(),
    }
}

fn vue_modele(m: &Modele) -> VueModele {
    VueModele {
        id: m.id.clone(),
        nom: m.nom.clone(),
        description: m.description.clone(),
        prix: generation::prix_modele_lisible(m),
        gratuit: matches!(m.prix, champ_providers::RegleDePrix::Gratuit),
        gratuit_jusqu_a: m.gratuit_jusqu_a.clone(),
        duree_min_s: m.parametres.duree_min_s,
        duree_max_s: m.parametres.duree_max_s,
        formats: m.parametres.formats.clone().unwrap_or_default(),
        voix: m.parametres.voix.clone().unwrap_or_default(),
    }
}

/// L'écran des fournisseurs. Une clé illisible (coffre fermé) compte comme absente et le dit.
pub fn lister(etat: &EtatFournisseurs) -> VueFournisseurs {
    let catalogue = etat.catalogue();
    let mut coffre_indisponible = None;
    // Une fois par fournisseur : un coffre qui échoue ne doit pas être interrogé quatre fois.
    let mut cles: std::collections::HashMap<String, (bool, Option<String>)> = Default::default();
    for f in catalogue.fournisseurs() {
        let lue = champ_secrets::lire(&f.id);
        let vue = match lue {
            Ok(Some(c)) => (true, Some(champ_secrets::apercu(&c))),
            Ok(None) => (false, None),
            Err(e) => {
                coffre_indisponible.get_or_insert_with(|| e.to_string());
                (false, None)
            }
        };
        cles.insert(f.id.clone(), vue);
    }
    let usages = Usage::TOUS
        .into_iter()
        .map(|usage| {
            let mut fournisseurs: Vec<VueFournisseur> = Vec::new();
            for (f, m) in catalogue.par_usage(usage) {
                if let Some(v) = fournisseurs.iter_mut().find(|v| v.id == f.id) {
                    v.modeles.push(vue_modele(m));
                    continue;
                }
                let (presente, apercu) = cles.get(&f.id).cloned().unwrap_or_default();
                fournisseurs.push(VueFournisseur {
                    id: f.id.clone(),
                    nom: f.nom.clone(),
                    description: f.description.clone(),
                    site: f.site.clone(),
                    prix_verifies_le: f.prix_verifies_le.clone(),
                    libelle_cle: f.cle.libelle.clone(),
                    lien_cle: f.cle.lien.clone(),
                    aide_cle: f.cle.aide.clone(),
                    cle_presente: presente,
                    apercu_cle: apercu,
                    modeles: vec![vue_modele(m)],
                });
            }
            VueUsage {
                usage,
                titre: titre_usage(usage).into(),
                voie_gratuite: voie_gratuite(usage),
                fournisseurs,
            }
        })
        .collect();
    VueFournisseurs {
        usages,
        avertissements: etat.avertissements(),
        coffre_indisponible,
        dossier_fichiers: etat
            .c
            .travail
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()
            .map(|t| t.join(DOSSIER_FOURNISSEURS).to_string_lossy().into_owned()),
    }
}

// ---------------------------------------------------------------------------------------------------
// Les clés

/// Pourquoi une clé n'a pas été rangée.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, ts_rs::TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum GenreErreurCle {
    /// Le fournisseur refuse la clé : ne pas l'enregistrer.
    Refusee,
    /// Le fournisseur n'a pas pu être joint (réseau coupé, délai dépassé).
    Injoignable,
    /// Autre réponse du fournisseur (quota, réponse inattendue) : la clé est peut-être bonne.
    Autre,
    /// Le coffre de clés du système ou le fournisseur lui-même pose problème.
    Coffre,
}

/// L'erreur d'une commande de clé.
#[derive(Debug, Clone, PartialEq, Serialize, ts_rs::TS)]
#[ts(export)]
pub struct ErreurCle {
    pub genre: GenreErreurCle,
    /// Phrase à montrer.
    pub message: String,
    /// L'interface peut proposer « Enregistrer quand même » (rappel avec `sans_test: true`).
    pub peut_forcer: bool,
}

impl ErreurCle {
    fn coffre(message: impl Into<String>) -> Self {
        Self {
            genre: GenreErreurCle::Coffre,
            message: message.into(),
            peut_forcer: false,
        }
    }
}

/// Ce que l'interface sait d'une clé rangée.
#[derive(Debug, Clone, PartialEq, Serialize, ts_rs::TS)]
#[ts(export)]
pub struct VueCle {
    pub fournisseur: String,
    pub cle_presente: bool,
    /// « …a1b2 »
    pub apercu: Option<String>,
}

fn fournisseur_de(etat: &EtatFournisseurs, id: &str) -> Result<Fournisseur, ErreurCle> {
    etat.catalogue()
        .fournisseur(id)
        .cloned()
        .ok_or_else(|| ErreurCle::coffre(format!("Le fournisseur « {id} » n'existe pas.")))
}

fn erreur_du_test(f: &Fournisseur, e: &ErreurGeneration) -> ErreurCle {
    match e {
        ErreurGeneration::CleRefusee { .. } => ErreurCle {
            genre: GenreErreurCle::Refusee,
            message: format!(
                "{} refuse cette clé. Vérifie que tu as copié la clé en entier (« {} »).",
                f.nom, f.cle.libelle
            ),
            peut_forcer: false,
        },
        ErreurGeneration::Reseau { .. } | ErreurGeneration::DelaiDepasse { .. } => ErreurCle {
            genre: GenreErreurCle::Injoignable,
            message: format!(
                "{} n'a pas répondu, la clé n'a pas pu être vérifiée ({e}). Tu peux l'enregistrer quand même.",
                f.nom
            ),
            peut_forcer: true,
        },
        autre => ErreurCle {
            genre: GenreErreurCle::Autre,
            message: format!(
                "{} n'a pas confirmé la clé ({autre}). Tu peux l'enregistrer quand même.",
                f.nom
            ),
            peut_forcer: true,
        },
    }
}

/// Teste la clé (sauf `sans_test`) puis la range dans le coffre. Bloquant : le test fait une requête.
pub fn cle_enregistrer_sync(
    etat: &EtatFournisseurs,
    fournisseur: &str,
    cle: &str,
    sans_test: bool,
) -> Result<VueCle, ErreurCle> {
    let f = fournisseur_de(etat, fournisseur)?;
    let nette = cle.trim();
    if nette.is_empty() {
        return Err(ErreurCle::coffre("La clé est vide."));
    }
    if nette.contains(['\n', '\r']) {
        return Err(ErreurCle::coffre(
            "La clé contient un retour à la ligne : colle-la sur une seule ligne.",
        ));
    }
    if !sans_test {
        tester_cle(&f, nette).map_err(|e| erreur_du_test(&f, &e))?;
    }
    champ_secrets::enregistrer(&f.id, nette).map_err(|e| ErreurCle::coffre(e.to_string()))?;
    vue_cle(&f.id)
}

fn vue_cle(id: &str) -> Result<VueCle, ErreurCle> {
    let cle = champ_secrets::lire(id).map_err(|e| ErreurCle::coffre(e.to_string()))?;
    Ok(VueCle {
        fournisseur: id.to_string(),
        cle_presente: cle.is_some(),
        apercu: cle.as_ref().map(champ_secrets::apercu),
    })
}

/// Reteste la clé rangée. Bloquant.
pub fn cle_tester_sync(etat: &EtatFournisseurs, fournisseur: &str) -> Result<(), ErreurCle> {
    let f = fournisseur_de(etat, fournisseur)?;
    let cle = champ_secrets::lire(&f.id)
        .map_err(|e| ErreurCle::coffre(e.to_string()))?
        .ok_or_else(|| ErreurCle::coffre(format!("Aucune clé n'est rangée pour {}.", f.nom)))?;
    tester_cle(&f, cle.exposer()).map_err(|e| erreur_du_test(&f, &e))
}

// ---------------------------------------------------------------------------------------------------
// Le budget

/// Dépense et plafond du mois, ou d'un projet.
#[derive(Debug, Clone, PartialEq, Serialize, ts_rs::TS)]
#[ts(export)]
pub struct VueBudgetProjet {
    /// Chemin du projet, relatif au dossier de travail.
    pub projet: String,
    pub depense: Montant,
    pub plafond: Option<Montant>,
}

/// L'écran du budget.
#[derive(Debug, Clone, PartialEq, Serialize, ts_rs::TS)]
#[ts(export)]
pub struct VueBudget {
    /// Dépensé ce mois-ci (UTC), tous projets.
    pub depense_mois: Montant,
    /// Plafond mensuel ; `null` : pas de plafond.
    pub plafond_mensuel: Option<Montant>,
    /// Plafond que l'interface propose (30 $), sans jamais l'imposer.
    pub plafond_suggere: Montant,
    /// Le projet demandé.
    pub projet: Option<VueBudgetProjet>,
}

/// Le budget du mois et, si `projet` est donné (chemin et dossier), celui du projet.
pub fn budget_lire_sync(etat: &EtatFournisseurs, projet: Option<(&str, &Path)>) -> VueBudget {
    let b = etat.budget(projet.map(|(_, d)| d));
    VueBudget {
        depense_mois: b.depense_mois,
        plafond_mensuel: b.plafond_mensuel,
        plafond_suggere: budget::PLAFOND_MENSUEL_SUGGERE,
        projet: projet.map(|(chemin, _)| VueBudgetProjet {
            projet: chemin.to_string(),
            depense: b.depense_projet,
            plafond: b.plafond_projet,
        }),
    }
}

/// Écrit le plafond mensuel (disque d'abord, puis mémoire) ; `None` le retire.
pub(crate) fn plafond_mensuel_ecrire_sync(
    etat: &EtatReglages,
    montant: Option<Montant>,
) -> Result<(), String> {
    reglages::mettre_de_cote_si_illisible(&etat.dossier_config).map_err(|e| e.to_string())?;
    let mut garde = etat
        .reglages
        .lock()
        .map_err(|_| "les réglages sont inaccessibles".to_string())?;
    let mut nouveaux = garde.clone();
    nouveaux.plafond_mensuel = montant;
    reglages::ecrire(&etat.dossier_config, &nouveaux).map_err(|e| e.to_string())?;
    *garde = nouveaux;
    Ok(())
}

/// Écrit le plafond d'un projet dans son `projet.json` (les autres champs sont conservés).
pub fn projet_plafond_ecrire_sync(dossier: &Path, montant: Option<Montant>) -> Result<(), String> {
    let mut p = projet::lire(dossier).map_err(|e| e.to_string())?;
    p.plafond = montant;
    projet::ecrire(dossier, &p).map_err(|e| e.to_string())
}

// ---------------------------------------------------------------------------------------------------
// Écouter une voix

/// Réponse de `voix_ecouter`.
///
/// - `accord_requis: true` : l'écoute est payante et `accepter` était faux ; rien n'est parti. L'interface
///   demande « Écouter coûte {devis} ? » puis rappelle avec `accepter: true`.
/// - sinon `url` est l'adresse du fichier son, servie par le serveur local à jeton de l'app : l'interface la
///   met dans un `<audio src>` (comme l'aperçu et `media_url`). `depuis_cache: true` : la même écoute avait
///   déjà été faite, rien n'a été dépensé.
#[derive(Debug, Clone, PartialEq, Serialize, ts_rs::TS)]
#[ts(export)]
pub struct ResultatEcoute {
    pub accord_requis: bool,
    pub devis: Montant,
    /// Le calcul en clair.
    pub detail: String,
    pub fournisseur: String,
    pub nom_fournisseur: String,
    pub modele: String,
    pub nom_modele: String,
    pub url: Option<String>,
    pub depuis_cache: bool,
}

/// Pourquoi une écoute n'a pas eu lieu.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, ts_rs::TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum GenreErreurEcoute {
    /// Aucune clé n'est rangée pour ce fournisseur : l'interface propose d'ouvrir les réglages.
    CleManquante,
    /// Le plafond mensuel bloque l'écoute.
    Plafond,
    /// La préparation des outils de génération a échoué.
    Preparation,
    /// Toute autre erreur : le `message` suffit.
    Autre,
}

/// L'erreur de `voix_ecouter` : le `genre` dit quoi faire, le `message` (en français) est à montrer tel quel.
#[derive(Debug, Clone, PartialEq, Serialize, ts_rs::TS)]
#[ts(export)]
pub struct ErreurEcoute {
    pub genre: GenreErreurEcoute,
    pub message: String,
    /// Le fournisseur concerné (son identifiant), quand l'erreur le concerne.
    pub fournisseur: Option<String>,
}

impl ErreurEcoute {
    fn autre(message: impl Into<String>) -> Self {
        Self {
            genre: GenreErreurEcoute::Autre,
            message: message.into(),
            fournisseur: None,
        }
    }
}

impl From<String> for ErreurEcoute {
    fn from(message: String) -> Self {
        Self::autre(message)
    }
}

impl std::fmt::Display for ErreurEcoute {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

/// Ce que `ecouter_sync` a fait.
pub enum Ecoute {
    /// Il faut l'accord de la personne.
    Accord(ResultatEcoute),
    /// Le fichier son (dans le cache).
    Fichier(PathBuf, ResultatEcoute),
}

fn empreinte(texte: &str) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for o in texte.bytes() {
        h ^= u64::from(o);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    format!("{h:016x}")
}

fn fichier_du_cache(dossier: &Path, empreinte: &str) -> Option<PathBuf> {
    let debut = format!("{empreinte}.");
    std::fs::read_dir(dossier)
        .ok()?
        .flatten()
        .find(|e| e.file_name().to_string_lossy().starts_with(&debut))
        .map(|e| e.path())
}

/// Prépare une écoute et, si elle est permise, la fait. Bloquant (appel au fournisseur).
pub fn ecouter_sync(
    etat: &EtatFournisseurs,
    fournisseur: &str,
    modele: Option<&str>,
    voix: &str,
    texte: Option<&str>,
    accepter: bool,
    preparer: Option<generation::Preparer>,
) -> Result<Ecoute, ErreurEcoute> {
    let catalogue = etat.catalogue();
    let f = catalogue
        .fournisseur(fournisseur)
        .ok_or_else(|| format!("Le fournisseur « {fournisseur} » n'existe pas."))?;
    let texte = texte
        .map(str::trim)
        .filter(|t| !t.is_empty())
        .unwrap_or(PHRASE_ECOUTE);
    if texte.chars().count() > 400 {
        return Err(ErreurEcoute::autre(
            "Le texte d'une écoute est limité à 400 caractères.",
        ));
    }
    let demande_devis = DemandeDevis {
        nb_caracteres: Some(u32::try_from(texte.chars().count()).unwrap_or(u32::MAX)),
        ..DemandeDevis::pour(Usage::Voix)
    };
    let modeles: Vec<&Modele> = f
        .modeles
        .iter()
        .filter(|m| m.usage == Usage::Voix && modele.is_none_or(|x| m.id == x))
        .collect();
    let mut choisi: Option<(&Modele, champ_providers::Devis)> = None;
    for m in modeles {
        if let Ok(d) = champ_providers::devis(m, &demande_devis) {
            if choisi.as_ref().is_none_or(|(_, c)| d.montant < c.montant) {
                choisi = Some((m, d));
            }
        }
    }
    let (m, devis) = choisi.ok_or_else(|| match modele {
        Some(x) => format!("« {x} » n'est pas un modèle de voix de {}.", f.nom),
        None => format!("{} n'a pas de modèle de voix.", f.nom),
    })?;
    let resume = |accord: bool, url: Option<String>, cache: bool| ResultatEcoute {
        accord_requis: accord,
        devis: devis.montant,
        detail: devis.detail.clone(),
        fournisseur: f.id.clone(),
        nom_fournisseur: f.nom.clone(),
        modele: m.id.clone(),
        nom_modele: m.nom.clone(),
        url,
        depuis_cache: cache,
    };
    let nom_fichier = empreinte(&format!("{}|{}|{voix}|{texte}", f.id, m.id));
    if let Some(existant) = fichier_du_cache(etat.cache_ecoutes(), &nom_fichier) {
        return Ok(Ecoute::Fichier(existant, resume(false, None, true)));
    }
    let cle = champ_secrets::lire(&f.id)
        .map_err(|e| ErreurEcoute::autre(e.to_string()))?
        .ok_or_else(|| ErreurEcoute {
            genre: GenreErreurEcoute::CleManquante,
            message: format!(
                "Aucune clé n'est rangée pour {} : ajoute-la d'abord (réglages des fournisseurs).",
                f.nom
            ),
            fournisseur: Some(f.id.clone()),
        })?;
    let payant = devis.montant > Montant::ZERO;
    if payant {
        let b = etat.budget(None);
        controler(
            devis.montant,
            Montant::ZERO,
            None,
            b.depense_mois,
            b.plafond_mensuel,
        )
        .map_err(|blocage| ErreurEcoute {
            genre: GenreErreurEcoute::Plafond,
            message: generation_bloquee(&blocage),
            fournisseur: Some(f.id.clone()),
        })?;
        if !accepter {
            return Ok(Ecoute::Accord(resume(true, None, false)));
        }
    }
    std::fs::create_dir_all(etat.cache_ecoutes())
        .map_err(|e| ErreurEcoute::autre(e.to_string()))?;
    let destination = etat.cache_ecoutes().join(&nom_fichier);
    let demande = DemandeGeneration {
        usage: Some(Usage::Voix),
        texte: texte.to_string(),
        voix: Some(voix.to_string()),
        ..Default::default()
    };
    let debut = OffsetDateTime::now_utc();
    let resultat = generation::generer_en_preparant(
        f,
        m,
        cle.exposer(),
        &demande,
        &destination,
        &mut |_| {},
        &Annulation::new(),
        preparer,
    );
    let (statut, reel) = match &resultat {
        Ok(r) => (StatutCout::Reussie, r.cout_reel),
        Err(ErreurGeneration::Annulee) => (StatutCout::Annulee, None),
        Err(_) => (StatutCout::Echouee, None),
    };
    let ligne = LigneCout {
        date: debut,
        fournisseur: f.id.clone(),
        modele: m.id.clone(),
        usage: "voix".into(),
        devis: devis.montant,
        reel,
        fichier: None,
        statut,
        son: None,
    };
    if let Err(e) = etat.journal().ajouter(PROJET_ECOUTES, &ligne) {
        eprintln!("Coûts : journal de l'app non mis à jour : {e}");
    }
    let res = resultat.map_err(|e| ErreurEcoute {
        genre: match &e {
            ErreurGeneration::OutilsAbsents => GenreErreurEcoute::Preparation,
            ErreurGeneration::Demande(m) if m.starts_with("préparation impossible") => {
                GenreErreurEcoute::Preparation
            }
            _ => GenreErreurEcoute::Autre,
        },
        message: e.to_string(),
        fournisseur: Some(f.id.clone()),
    })?;
    Ok(Ecoute::Fichier(res.fichier, resume(false, None, false)))
}

fn generation_bloquee(b: &budget::Blocage) -> String {
    format!("Écoute bloquée : {}", b.texte())
}

// ---------------------------------------------------------------------------------------------------
// Commandes Tauri

fn erreur_tache(e: tauri::Error) -> String {
    format!("La tâche s'est arrêtée sans résultat : {e}")
}

/// Les fournisseurs, par usage, avec leurs modèles, leurs prix et la présence de leur clé.
#[tauri::command]
pub async fn fournisseurs_lister(
    etat: State<'_, EtatFournisseurs>,
) -> Result<VueFournisseurs, String> {
    let etat = etat.inner().clone();
    tauri::async_runtime::spawn_blocking(move || lister(&etat))
        .await
        .map_err(erreur_tache)
}

/// Relit `<dossier de travail>/fournisseurs/` et rend la nouvelle vue.
#[tauri::command]
pub async fn fournisseurs_recharger(
    etat: State<'_, EtatFournisseurs>,
) -> Result<VueFournisseurs, String> {
    let etat = etat.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        etat.recharger_courant();
        lister(&etat)
    })
    .await
    .map_err(erreur_tache)
}

/// Teste la clé (sauf `sans_test`) puis la range dans le coffre du système.
#[tauri::command]
pub async fn cle_enregistrer(
    fournisseur: String,
    cle: String,
    sans_test: Option<bool>,
    etat: State<'_, EtatFournisseurs>,
) -> Result<VueCle, ErreurCle> {
    let etat = etat.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        cle_enregistrer_sync(&etat, &fournisseur, &cle, sans_test.unwrap_or(false))
    })
    .await
    .map_err(|e| ErreurCle::coffre(erreur_tache(e)))?
}

/// Reteste la clé rangée pour ce fournisseur.
#[tauri::command]
pub async fn cle_tester(
    fournisseur: String,
    etat: State<'_, EtatFournisseurs>,
) -> Result<(), ErreurCle> {
    let etat = etat.inner().clone();
    tauri::async_runtime::spawn_blocking(move || cle_tester_sync(&etat, &fournisseur))
        .await
        .map_err(|e| ErreurCle::coffre(erreur_tache(e)))?
}

/// Retire la clé du coffre (sans erreur si elle n'y était pas).
#[tauri::command]
pub async fn cle_retirer(
    fournisseur: String,
    etat: State<'_, EtatFournisseurs>,
) -> Result<VueCle, ErreurCle> {
    let f = fournisseur_de(&etat, &fournisseur)?;
    champ_secrets::retirer(&f.id).map_err(|e| ErreurCle::coffre(e.to_string()))?;
    vue_cle(&f.id)
}

/// Dépense du mois et plafond mensuel ; avec `projet`, sa dépense et son plafond.
#[tauri::command]
pub async fn budget_lire(
    projet: Option<String>,
    etat: State<'_, EtatFournisseurs>,
    espace: State<'_, EtatEspace>,
) -> Result<VueBudget, String> {
    let resolu = projet
        .as_deref()
        .map(|p| espace.dossier_projet(p))
        .transpose()?;
    let etat = etat.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        budget_lire_sync(
            &etat,
            resolu.as_ref().map(|(c, d)| (c.as_str(), d.as_path())),
        )
    })
    .await
    .map_err(erreur_tache)
}

/// Règle le plafond mensuel (`null` : pas de plafond).
#[tauri::command]
pub(crate) async fn plafond_mensuel_ecrire(
    montant: Option<Montant>,
    etat: State<'_, EtatReglages>,
) -> Result<(), String> {
    plafond_mensuel_ecrire_sync(&etat, montant)
}

/// Règle le plafond d'un projet (`null` : pas de plafond).
#[tauri::command]
pub async fn projet_plafond_ecrire(
    projet: String,
    montant: Option<Montant>,
    espace: State<'_, EtatEspace>,
) -> Result<(), String> {
    let (_, dossier) = espace.dossier_projet(&projet)?;
    projet_plafond_ecrire_sync(&dossier, montant)
}

/// Le journal des coûts d'un projet, dans l'ordre.
#[tauri::command]
pub async fn couts_lire(
    projet: String,
    espace: State<'_, EtatEspace>,
) -> Result<Vec<LigneCout>, String> {
    let (_, dossier) = espace.dossier_projet(&projet)?;
    Ok(budget::lire_journal(&dossier))
}

/// Écoute une voix : phrase courte par défaut. Voir [`ResultatEcoute`].
#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn voix_ecouter(
    fournisseur: String,
    modele: Option<String>,
    voix: String,
    texte: Option<String>,
    accepter: bool,
    etat: State<'_, EtatFournisseurs>,
    outils: State<'_, crate::outils_generation::OutilsGeneration>,
    apercu: State<'_, Apercu>,
) -> Result<ResultatEcoute, ErreurEcoute> {
    let etat = etat.inner().clone();
    let outils = outils.inner().clone();
    let cache = etat.cache_ecoutes().to_path_buf();
    let fait = tauri::async_runtime::spawn_blocking(move || {
        ecouter_sync(
            &etat,
            &fournisseur,
            modele.as_deref(),
            &voix,
            texte.as_deref(),
            accepter,
            Some(&|| outils.assurer_bloquant()),
        )
    })
    .await
    .map_err(|e| ErreurEcoute::autre(erreur_tache(e)))??;
    match fait {
        Ecoute::Accord(r) => Ok(r),
        Ecoute::Fichier(chemin, mut r) => {
            let nom = chemin
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .ok_or_else(|| ErreurEcoute::autre("Fichier son illisible."))?;
            r.url = Some(
                apercu
                    .url_ecoute(&cache, &nom)
                    .await
                    .map_err(ErreurEcoute::autre)?,
            );
            Ok(r)
        }
    }
}

/// Les identifiants de fournisseur dont la clé est présente (pour les tests et les sessions).
pub fn presentes(etat: &EtatFournisseurs) -> Result<HashSet<String>, String> {
    generation::cles_presentes(&etat.catalogue())
}

#[cfg(test)]
mod tests {
    use super::*;
    use champ_providers::faux::FauxServeur;
    use tempfile::TempDir;

    fn fichier(adresse: &str) -> String {
        format!(
            r#"nom = "Faux"
description = "Fournisseur d'essai."
site = "https://exemple.test"
protocole = "ai-sdk"
paquet = "fal"
adresse_base = "{adresse}"
prix_verifies_le = "2026-11-30"
[cle]
libelle = "Clé API faux"
lien = "https://exemple.test/cles"
aide = "Elle commence par fx_."
[[modeles]]
id = "ex/video-1"
nom = "Vidéo"
usage = "video"
prix = {{ regle = "par_seconde", dollars = 0.08 }}
[[modeles]]
id = "ex/image-1"
nom = "Image"
usage = "image"
prix = {{ regle = "par_image", dollars = 0.025 }}
[[modeles]]
id = "ex/voix-tts"
nom = "Voix"
usage = "voix"
prix = {{ regle = "par_millier_caracteres", dollars = 0.2 }}
parametres = {{ voix = ["Ana"] }}
"#
        )
    }

    struct Cadre {
        _tmp: TempDir,
        travail: PathBuf,
        etat: EtatFournisseurs,
        serveur: FauxServeur,
    }

    fn cadre(id: &str) -> Cadre {
        champ_secrets::utiliser_faux_coffre();
        crate::generation::faux_sdk::configurer();
        let tmp = TempDir::new().unwrap();
        let travail = tmp.path().join("travail");
        std::fs::create_dir_all(travail.join(DOSSIER_FOURNISSEURS)).unwrap();
        let serveur = FauxServeur::demarrer();
        std::fs::write(
            travail.join(format!("{DOSSIER_FOURNISSEURS}/{id}.toml")),
            fichier(&serveur.adresse),
        )
        .unwrap();
        // Un fichier invalide : il est signalé, sans gêner les autres.
        std::fs::write(
            travail.join(format!("{DOSSIER_FOURNISSEURS}/casse.toml")),
            "nom = ",
        )
        .unwrap();
        let etat = EtatFournisseurs::nouveau(tmp.path().join("config"), tmp.path().join("ecoutes"));
        etat.recharger(Some(&travail));
        Cadre {
            _tmp: tmp,
            travail,
            etat,
            serveur,
        }
    }

    fn le_notre<'a>(v: &'a VueFournisseurs, usage: Usage, id: &str) -> &'a VueFournisseur {
        v.usages
            .iter()
            .find(|u| u.usage == usage)
            .unwrap()
            .fournisseurs
            .iter()
            .find(|f| f.id == id)
            .unwrap_or_else(|| panic!("{id} absent"))
    }

    #[test]
    fn la_liste_donne_la_voie_gratuite_les_prix_et_aucune_cle() {
        let c = cadre("cmd-liste");
        let v = lister(&c.etat);
        assert_eq!(v.usages.len(), 4);
        assert_eq!(
            v.usages[0].voie_gratuite.libelle,
            "Composer avec tes images et du texte animé"
        );
        assert_eq!(
            v.usages[3].voie_gratuite.libelle,
            "Whisper sur ton ordinateur"
        );
        assert_eq!(v.avertissements.len(), 1);
        assert!(v.avertissements[0].fichier.contains("casse"));
        let f = le_notre(&v, Usage::Video, "cmd-liste");
        assert!(!f.cle_presente && f.apercu_cle.is_none());
        assert_eq!(f.modeles[0].prix, "≈ 0,08 $/s, vidéo seule");
        assert_eq!(f.lien_cle, "https://exemple.test/cles");
        assert_eq!(f.aide_cle.as_deref(), Some("Elle commence par fx_."));
        assert_eq!(
            le_notre(&v, Usage::Voix, "cmd-liste").modeles[0].prix,
            "≈ 0,20 $/1 000 caractères"
        );

        // Avec une clé : présente, aperçu, jamais la clé elle-même dans ce qui part vers l'interface.
        let cle = "fx_secret-1234567890";
        champ_secrets::enregistrer("cmd-liste", cle).unwrap();
        let v = lister(&c.etat);
        let f = le_notre(&v, Usage::Image, "cmd-liste");
        assert!(f.cle_presente);
        assert_eq!(f.apercu_cle.as_deref(), Some("…7890"));
        let json = serde_json::to_string(&v).unwrap();
        assert!(!json.contains(cle) && !json.contains("secret"), "{json}");
        champ_secrets::retirer("cmd-liste").unwrap();
    }

    #[test]
    fn enregistrer_teste_puis_range_la_cle() {
        let c = cadre("cmd-cle");
        let cle = c.serveur.cle();
        let v = cle_enregistrer_sync(&c.etat, "cmd-cle", &format!("  {cle}  "), false).unwrap();
        assert!(v.cle_presente);
        assert_eq!(v.apercu.as_deref(), Some("…test"));
        assert!(champ_secrets::presente("cmd-cle").unwrap());
        // Le test est parti vers le faux serveur, avec la clé.
        assert!(!c.serveur.requetes().is_empty());
        assert!(c.serveur.requetes()[0]
            .en_tetes
            .values()
            .any(|v| v.contains(&cle)));
        cle_tester_sync(&c.etat, "cmd-cle").unwrap();

        // Retirer.
        champ_secrets::retirer("cmd-cle").unwrap();
        assert!(!champ_secrets::presente("cmd-cle").unwrap());
        let e = cle_tester_sync(&c.etat, "cmd-cle").unwrap_err();
        assert!(e.message.contains("Aucune clé"));
    }

    #[test]
    fn une_cle_refusee_n_est_pas_rangee() {
        let c = cadre("cmd-refus");
        let e = cle_enregistrer_sync(&c.etat, "cmd-refus", "mauvaise-cle-0000", false).unwrap_err();
        assert_eq!(e.genre, GenreErreurCle::Refusee);
        assert!(!e.peut_forcer);
        assert!(!champ_secrets::presente("cmd-refus").unwrap());
        // Même en sans_test on ne range pas une clé vide.
        let e = cle_enregistrer_sync(&c.etat, "cmd-refus", "   ", true).unwrap_err();
        assert!(e.message.contains("vide"));
        let e = cle_enregistrer_sync(&c.etat, "inconnu", "x", true).unwrap_err();
        assert!(e.message.contains("n'existe pas"));
    }

    #[test]
    fn un_fournisseur_injoignable_permet_d_enregistrer_quand_meme() {
        let c = cadre("cmd-reseau");
        // Le faux serveur s'arrête : plus personne n'écoute à cette adresse.
        let adresse = c.serveur.adresse.clone();
        drop(c.serveur);
        let texte = std::fs::read_to_string(
            c.travail
                .join(format!("{DOSSIER_FOURNISSEURS}/cmd-reseau.toml")),
        )
        .unwrap();
        assert!(texte.contains(&adresse));
        c.etat.recharger(Some(&c.travail));
        let e =
            cle_enregistrer_sync(&c.etat, "cmd-reseau", "fx_cle-0000000000", false).unwrap_err();
        assert_eq!(e.genre, GenreErreurCle::Injoignable);
        assert!(e.peut_forcer);
        assert!(!champ_secrets::presente("cmd-reseau").unwrap());
        let v = cle_enregistrer_sync(&c.etat, "cmd-reseau", "fx_cle-0000000000", true).unwrap();
        assert!(v.cle_presente);
        champ_secrets::retirer("cmd-reseau").unwrap();
    }

    #[test]
    fn le_budget_et_les_plafonds() {
        let c = cadre("cmd-budget");
        let (projet, _) = projet::creer_projet(&c.travail, "Film").unwrap();
        // Rien dépensé, pas de plafond.
        let v = budget_lire_sync(&c.etat, Some(("Film", &projet)));
        assert_eq!(v.depense_mois, Montant::ZERO);
        assert_eq!(v.plafond_mensuel, None);
        assert_eq!(v.plafond_suggere, budget::PLAFOND_MENSUEL_SUGGERE);
        let p = v.projet.unwrap();
        assert_eq!(
            (p.projet.as_str(), p.depense, p.plafond),
            ("Film", Montant::ZERO, None)
        );

        // Plafonds.
        let reglages = EtatReglages {
            dossier_config: c.etat.dossier_config().to_path_buf(),
            reglages: Mutex::new(Default::default()),
            avertissement_lecture: Mutex::new(None),
        };
        plafond_mensuel_ecrire_sync(&reglages, Some(Montant(30_000_000))).unwrap();
        projet_plafond_ecrire_sync(&projet, Some(Montant(5_000_000))).unwrap();
        // Une ligne de coût dans les deux journaux.
        let ligne = LigneCout {
            date: OffsetDateTime::now_utc(),
            fournisseur: "f".into(),
            modele: "m".into(),
            usage: "image".into(),
            devis: Montant(1_500_000),
            reel: None,
            fichier: None,
            statut: StatutCout::Reussie,
            son: None,
        };
        budget::ajouter_ligne(&projet, &ligne).unwrap();
        c.etat.journal().ajouter("Film", &ligne).unwrap();
        let v = budget_lire_sync(&c.etat, Some(("Film", &projet)));
        assert_eq!(v.depense_mois, Montant(1_500_000));
        assert_eq!(v.plafond_mensuel, Some(Montant(30_000_000)));
        let p = v.projet.unwrap();
        assert_eq!(p.depense, Montant(1_500_000));
        assert_eq!(p.plafond, Some(Montant(5_000_000)));
        assert_eq!(budget::lire_journal(&projet).len(), 1);

        // Retirer les plafonds ; projet.json garde le reste.
        plafond_mensuel_ecrire_sync(&reglages, None).unwrap();
        projet_plafond_ecrire_sync(&projet, None).unwrap();
        let v = budget_lire_sync(&c.etat, Some(("Film", &projet)));
        assert_eq!(v.plafond_mensuel, None);
        assert_eq!(v.projet.unwrap().plafond, None);
        assert_eq!(projet::lire(&projet).unwrap().nom, "Film");
    }

    #[test]
    fn ecouter_une_voix_demande_l_accord_puis_met_en_cache() {
        let c = cadre("cmd-voix");
        // Sans clé : rien ne part.
        let e = ecouter_sync(&c.etat, "cmd-voix", None, "Ana", None, false, None)
            .err()
            .unwrap();
        assert_eq!(e.genre, GenreErreurEcoute::CleManquante);
        assert_eq!(e.fournisseur.as_deref(), Some("cmd-voix"));
        assert!(e.message.contains("Aucune clé"), "{e}");
        champ_secrets::enregistrer("cmd-voix", &c.serveur.cle()).unwrap();

        // Payant, sans accord : le devis, aucun appel.
        let Ecoute::Accord(r) =
            ecouter_sync(&c.etat, "cmd-voix", None, "Ana", None, false, None).unwrap()
        else {
            panic!("accord attendu")
        };
        assert!(r.accord_requis);
        assert_eq!(r.devis, Montant(7_200), "36 caractères × 0,20 $/1 000");
        assert!(c.serveur.requetes().is_empty());

        // Avec accord : le fichier est dans le cache, le journal de l'app le note.
        let Ecoute::Fichier(chemin, r) =
            ecouter_sync(&c.etat, "cmd-voix", None, "Ana", None, true, None).unwrap()
        else {
            panic!("fichier attendu")
        };
        assert!(!r.depuis_cache && chemin.is_file());
        assert!(chemin.starts_with(c.etat.cache_ecoutes()));
        assert_eq!(c.etat.journal().lire().len(), 1);
        assert_eq!(c.etat.journal().lire()[0].projet, PROJET_ECOUTES);
        let appels = c.serveur.requetes().len();

        // La même écoute : depuis le cache, sans accord ni dépense.
        let Ecoute::Fichier(_, r) =
            ecouter_sync(&c.etat, "cmd-voix", None, "Ana", None, false, None).unwrap()
        else {
            panic!("fichier attendu")
        };
        assert!(r.depuis_cache);
        assert_eq!(c.serveur.requetes().len(), appels);
        assert_eq!(c.etat.journal().lire().len(), 1);
        champ_secrets::retirer("cmd-voix").unwrap();
    }
}
