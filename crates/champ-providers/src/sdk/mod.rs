//! Appels aux fournisseurs par le Vercel AI SDK : un petit script Node (`sdk/generer.mjs`), lancé par le cœur.
//!
//! # Installation (au premier usage)
//!
//! Le script et ses paquets npm (versions **figées** par `sdk/package.json` et `sdk/package-lock.json`, installés
//! par `npm ci --ignore-scripts`) vivent dans `<données>/ai-sdk-<empreinte>/`, l'empreinte étant celle de ces
//! deux fichiers : changer une version change de dossier. Même schéma que l'installation de HyperFrames
//! (`champ_render::hyperframes`) : dossier temporaire voisin renommé à la fin, anciennes versions supprimées
//! après une installation réussie, avec le Node et le npm du pack d'exécution.
//!
//! L'app appelle, une fois le pack d'exécution prêt :
//! 1. [`etat_sdk`] (`false` : proposer la préparation des outils) ;
//! 2. [`installer_sdk`] (bloquant, réseau : dans un thread) ;
//! 3. [`configurer_sdk`] avec [`EnvironnementSdk::pour`] (au démarrage si déjà installé, puis après l'installation).
//!
//! Sans cela, [`crate::generer`] rend [`ErreurGeneration::OutilsAbsents`].
//!
//! # Protocole du script
//!
//! Voir l'en-tête de `sdk/generer.mjs`. En bref : une requête JSON sur une ligne, sur l'entrée standard,
//! **gardée ouverte** (la fermer annule) ; des lignes JSON `avancement`, puis `fin` ou `erreur` sur la sortie.

use std::ffi::OsString;
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, Instant};

use champ_core::budget::Montant;
use serde_json::{json, Map, Value};

use crate::description::{Fournisseur, Modele};
use crate::generation::{
    Annulation, Avancement, DemandeGeneration, ErreurGeneration, Etape, Reglages, Resultat,
};

/// Le script, embarqué dans le binaire.
pub const SCRIPT: &str = include_str!("../../sdk/generer.mjs");
/// Les paquets et leurs versions exactes.
pub const PACKAGE_JSON: &str = include_str!("../../sdk/package.json");
/// Le verrou : versions exactes de tout l'arbre de dépendances, avec empreintes.
pub const PACKAGE_LOCK: &str = include_str!("../../sdk/package-lock.json");

/// Délai accordé au script pour s'arrêter après la fermeture de son entrée, avant de le tuer.
const DELAI_ARRET: Duration = Duration::from_secs(3);
/// Marge au-delà du délai maximal : le script s'arrête de lui-même à `delai_max`.
const MARGE_DELAI: Duration = Duration::from_secs(15);

/// Où lancer le script : le Node (du pack) et le dossier d'installation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EnvironnementSdk {
    pub node: PathBuf,
    /// `<données>/ai-sdk-<empreinte>/` (voir [`dossier_sdk`]).
    pub dossier_installation: PathBuf,
}

impl EnvironnementSdk {
    /// L'environnement du dossier de données `donnees` avec ce Node.
    pub fn pour(donnees: &Path, node: PathBuf) -> EnvironnementSdk {
        EnvironnementSdk {
            node,
            dossier_installation: dossier_sdk(donnees),
        }
    }
}

static ENVIRONNEMENT: RwLock<Option<EnvironnementSdk>> = RwLock::new(None);

/// Dit à [`crate::generer`] où sont Node et l'installation du SDK (configuration globale du processus).
pub fn configurer_sdk(environnement: EnvironnementSdk) {
    *ENVIRONNEMENT.write().unwrap_or_else(|e| e.into_inner()) = Some(environnement);
}

pub(crate) fn environnement_configure() -> Option<EnvironnementSdk> {
    ENVIRONNEMENT
        .read()
        .unwrap_or_else(|e| e.into_inner())
        .clone()
}

/// Empreinte (16 caractères hexadécimaux, FNV-1a 64 bits) des versions figées.
pub fn empreinte() -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for octet in PACKAGE_JSON
        .bytes()
        .chain(std::iter::once(0))
        .chain(PACKAGE_LOCK.bytes())
    {
        h ^= u64::from(octet);
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    format!("{h:016x}")
}

fn nom_dossier() -> String {
    format!("ai-sdk-{}", empreinte())
}

/// Le dossier d'installation du SDK dans `donnees`.
pub fn dossier_sdk(donnees: &Path) -> PathBuf {
    donnees.join(nom_dossier())
}

fn installation_complete(dossier: &Path) -> bool {
    dossier
        .join("node_modules")
        .join("ai")
        .join("package.json")
        .is_file()
        && dossier.join("generer.mjs").is_file()
}

/// Le SDK est-il installé dans la version figée ?
pub fn etat_sdk(donnees: &Path) -> bool {
    installation_complete(&dossier_sdk(donnees))
}

/// Ce qui peut empêcher d'installer le SDK.
#[derive(Debug, thiserror::Error)]
pub enum ErreurInstallationSdk {
    #[error("L'installation des outils de génération a échoué : {0}")]
    Echec(String),
    #[error("Erreur disque ({contexte}) : {source}")]
    Io {
        contexte: String,
        #[source]
        source: std::io::Error,
    },
}

fn io(contexte: impl Into<String>) -> impl FnOnce(std::io::Error) -> ErreurInstallationSdk {
    let contexte = contexte.into();
    move |source| ErreurInstallationSdk::Io { contexte, source }
}

/// Installe le SDK dans `<donnees>/ai-sdk-<empreinte>/` avec le Node et le npm donnés (ceux du pack).
///
/// Bloquant, avec accès au réseau (registre npm) : à appeler dans un thread. Un échec laisse l'état précédent ;
/// les anciens dossiers `ai-sdk-*` sont supprimés après une installation réussie.
///
/// # Erreurs
///
/// Échec de npm (réseau, disque) ou erreur disque.
pub fn installer_sdk(donnees: &Path, node: &Path, npm: &Path) -> Result<(), ErreurInstallationSdk> {
    fs::create_dir_all(donnees).map_err(io(format!("création de {}", donnees.display())))?;
    let temporaire = donnees.join(format!(".{}.installation", nom_dossier()));
    if temporaire.exists() {
        fs::remove_dir_all(&temporaire).map_err(io("nettoyage d'une installation interrompue"))?;
    }
    fs::create_dir_all(&temporaire).map_err(io("création du dossier temporaire"))?;
    let preparer = || -> Result<(), ErreurInstallationSdk> {
        fs::write(temporaire.join("package.json"), PACKAGE_JSON)
            .map_err(io("écriture de package.json"))?;
        fs::write(temporaire.join("package-lock.json"), PACKAGE_LOCK)
            .map_err(io("écriture de package-lock.json"))?;
        fs::write(temporaire.join("generer.mjs"), SCRIPT).map_err(io("écriture du script"))?;

        // npm est un script qui cherche `node` dans le PATH : on y met les dossiers de Node et de npm.
        let mut dossiers: Vec<PathBuf> = [node, npm]
            .iter()
            .filter_map(|p| p.parent().map(Path::to_path_buf))
            .filter(|d| !d.as_os_str().is_empty())
            .collect();
        if let Some(path) = std::env::var_os("PATH") {
            dossiers.extend(std::env::split_paths(&path));
        }
        let path: OsString = std::env::join_paths(dossiers)
            .map_err(|e| ErreurInstallationSdk::Echec(e.to_string()))?;

        let mut commande = Command::new(npm);
        commande
            .args(arguments_installation())
            .current_dir(&temporaire)
            .env("PATH", path)
            .stdin(Stdio::null());
        sans_fenetre(&mut commande);
        // Quelques essais : un exécutable tout juste écrit peut répondre « fichier occupé » (ETXTBSY).
        let mut essais = 0;
        let sortie = loop {
            match commande.output() {
                Err(e) if e.kind() == std::io::ErrorKind::ExecutableFileBusy && essais < 3 => {
                    essais += 1;
                    std::thread::sleep(std::time::Duration::from_millis(50));
                }
                r => break r.map_err(io("lancement de npm"))?,
            }
        };
        if !sortie.status.success() {
            let erreur = String::from_utf8_lossy(&sortie.stderr);
            let fin: Vec<&str> = erreur.lines().rev().take(5).collect();
            return Err(ErreurInstallationSdk::Echec(
                fin.into_iter().rev().collect::<Vec<_>>().join(" / "),
            ));
        }
        Ok(())
    };
    if let Err(e) = preparer() {
        let _ = fs::remove_dir_all(&temporaire);
        return Err(e);
    }

    let cible = dossier_sdk(donnees);
    if cible.exists() {
        fs::remove_dir_all(&cible).map_err(io("remplacement d'une installation incomplète"))?;
    }
    if let Err(e) = fs::rename(&temporaire, &cible) {
        let _ = fs::remove_dir_all(&temporaire);
        return Err(io(format!("mise en place de {}", cible.display()))(e));
    }
    if !installation_complete(&cible) {
        let _ = fs::remove_dir_all(&cible);
        return Err(ErreurInstallationSdk::Echec(
            "les paquets sont introuvables après l'installation".into(),
        ));
    }
    supprimer_anciennes_versions(donnees);
    Ok(())
}

fn arguments_installation() -> Vec<String> {
    ["ci", "--ignore-scripts", "--no-audit", "--no-fund"]
        .iter()
        .map(|s| s.to_string())
        .collect()
}

/// Supprime les `ai-sdk-<autre empreinte>` (au mieux : une erreur n'est pas fatale).
fn supprimer_anciennes_versions(donnees: &Path) {
    let Ok(entrees) = fs::read_dir(donnees) else {
        return;
    };
    let courant = nom_dossier();
    for entree in entrees.flatten() {
        let nom = entree.file_name().to_string_lossy().into_owned();
        if nom.starts_with("ai-sdk-") && nom != courant && entree.path().is_dir() {
            let _ = fs::remove_dir_all(entree.path());
        }
    }
}

fn sans_fenetre(commande: &mut Command) {
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        commande.process_group(0);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        commande.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    #[cfg(not(any(unix, windows)))]
    let _ = commande;
}

// ---- Une génération ----

pub(crate) struct Appel<'a> {
    pub fournisseur: &'a Fournisseur,
    pub modele: &'a Modele,
    pub cle: &'a str,
    pub demande: &'a DemandeGeneration,
    pub destination: &'a Path,
    pub reglages: &'a Reglages,
}

pub(crate) fn generer(
    environnement: Option<&EnvironnementSdk>,
    appel: &Appel<'_>,
    suivi: &mut dyn FnMut(Avancement),
    annulation: &Annulation,
) -> Result<Resultat, ErreurGeneration> {
    let env = environnement.ok_or(ErreurGeneration::OutilsAbsents)?;
    if !installation_complete(&env.dossier_installation) {
        return Err(ErreurGeneration::OutilsAbsents);
    }
    // Le script embarqué est celui de cette version de l'app, même si les versions npm n'ont pas changé.
    let script = env.dossier_installation.join("generer.mjs");
    if fs::read_to_string(&script).ok().as_deref() != Some(SCRIPT) {
        fs::write(&script, SCRIPT).map_err(|e| ErreurGeneration::Fichier(e.to_string()))?;
    }
    let requete = construire_requete(appel)?;
    lancer(
        &env.node,
        &script,
        &env.dossier_installation,
        &requete,
        &Contexte {
            fournisseur: &appel.fournisseur.nom,
            cle: appel.cle,
            delai_max: appel.reglages.delai_max,
        },
        suivi,
        annulation,
    )
}

fn absolu(chemin: &Path) -> Result<PathBuf, ErreurGeneration> {
    std::path::absolute(chemin).map_err(|e| ErreurGeneration::Fichier(e.to_string()))
}

/// La requête envoyée au script (voir l'en-tête de `generer.mjs`).
pub(crate) fn construire_requete(appel: &Appel<'_>) -> Result<Value, ErreurGeneration> {
    let (f, m, d) = (appel.fournisseur, appel.modele, appel.demande);
    let voix = d
        .voix
        .clone()
        .or_else(|| m.parametres.voix.as_ref().and_then(|v| v.first().cloned()));
    let valeurs = Valeurs {
        duree_s: d.duree_s,
        format: d.format.as_deref(),
        texte: &d.texte,
        voix: voix.as_deref(),
        nb_images: d.nb_images,
        son: d.son.unwrap_or(false),
    };
    let options: Map<String, Value> = m
        .options_fournisseur
        .iter()
        .filter_map(|(k, v)| substituer(v, &valeurs).map(|v| (k.clone(), v)))
        .collect();
    let images = d
        .images
        .iter()
        .map(|p| absolu(p).map(|p| p.to_string_lossy().into_owned()))
        .collect::<Result<Vec<_>, _>>()?;

    let mut requete = json!({
        "paquet": f.paquet.nom(),
        "modele": m.id,
        "cle": appel.cle,
        "adresse_base": f.adresse_base,
        "usage": m.usage.nom(),
        "texte": d.texte,
        "images": images,
        "options_fournisseur": options,
        "destination": absolu(appel.destination)?.to_string_lossy(),
        "delai_s": appel.reglages.delai_max.as_secs_f64(),
        "intervalle_s": appel.reglages.intervalle.as_secs_f64(),
    });
    let objet = requete.as_object_mut().expect("objet");
    if let Some(v) = d.duree_s {
        objet.insert("duree_s".into(), json!(v));
    }
    if let Some(v) = &d.format {
        objet.insert("format".into(), json!(v));
    }
    if let Some(v) = &voix {
        objet.insert("voix".into(), json!(v));
    }
    if let Some(v) = d.nb_images {
        objet.insert("nb_images".into(), json!(v));
    }
    Ok(requete)
}

struct Valeurs<'a> {
    duree_s: Option<f64>,
    format: Option<&'a str>,
    texte: &'a str,
    voix: Option<&'a str>,
    nb_images: Option<u32>,
    son: bool,
}

fn nombre_json(v: f64) -> Value {
    if v.fract() == 0.0 && v.abs() < 1e9 {
        Value::from(v as i64)
    } else {
        Value::from(v)
    }
}

/// Remplace les mots `"{duree}"`… par les valeurs de la demande ; `None` : la clé est omise.
fn substituer(valeur: &Value, v: &Valeurs<'_>) -> Option<Value> {
    match valeur {
        Value::String(s) => match s.as_str() {
            "{duree}" => v.duree_s.map(|d| Value::String(nombre_json(d).to_string())),
            "{duree_nombre}" => v.duree_s.map(nombre_json),
            "{format}" => v.format.map(Value::from),
            "{texte}" => Some(Value::from(v.texte)),
            "{voix}" => v.voix.map(Value::from),
            "{nb_images}" => v.nb_images.map(Value::from),
            "{son}" => Some(Value::Bool(v.son)),
            _ => Some(valeur.clone()),
        },
        Value::Object(o) => Some(Value::Object(
            o.iter()
                .filter_map(|(k, x)| substituer(x, v).map(|x| (k.clone(), x)))
                .collect(),
        )),
        Value::Array(a) => Some(Value::Array(
            a.iter().filter_map(|x| substituer(x, v)).collect(),
        )),
        autre => Some(autre.clone()),
    }
}

// ---- Le processus ----

pub(crate) struct Contexte<'a> {
    pub fournisseur: &'a str,
    pub cle: &'a str,
    pub delai_max: Duration,
}

/// Tue le processus s'il tourne encore quand on le lâche.
struct Garde(Child);

impl Garde {
    fn tuer(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }

    /// Attend la fin du script ; au-delà de `delai`, le tue.
    fn attendre(&mut self, delai: Duration) {
        let fin = Instant::now() + delai;
        while Instant::now() < fin {
            if matches!(self.0.try_wait(), Ok(Some(_))) {
                return;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        self.tuer();
    }
}

impl Drop for Garde {
    fn drop(&mut self) {
        if matches!(self.0.try_wait(), Ok(None)) {
            self.tuer();
        }
    }
}

enum Fin {
    Fichier(Resultat),
    Erreur(ErreurGeneration),
}

fn nettoyer(texte: &str, cle: &str) -> String {
    let t = if cle.is_empty() {
        texte.to_string()
    } else {
        texte.replace(cle, "***")
    };
    let mut court: String = t.chars().take(300).collect();
    if t.chars().count() > 300 {
        court.push('…');
    }
    court
}

/// Lance `node <script>`, lui envoie la requête et suit ses lignes jusqu'à `fin` ou `erreur`.
pub(crate) fn lancer(
    node: &Path,
    script: &Path,
    dossier: &Path,
    requete: &Value,
    ctx: &Contexte<'_>,
    suivi: &mut dyn FnMut(Avancement),
    annulation: &Annulation,
) -> Result<Resultat, ErreurGeneration> {
    let mut commande = Command::new(node);
    commande
        .arg(script)
        .current_dir(dossier)
        .env("NO_COLOR", "1")
        .env("NODE_NO_WARNINGS", "1")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    sans_fenetre(&mut commande);
    let enfant = commande.spawn().map_err(|e| ErreurGeneration::Reseau {
        fournisseur: ctx.fournisseur.to_string(),
        detail: format!("lancement de Node impossible : {e}"),
    })?;
    let mut garde = Garde(enfant);
    let mut entree = garde.0.stdin.take();
    let sortie = garde.0.stdout.take().expect("sortie");
    let erreurs = garde.0.stderr.take().expect("erreurs");

    // La clé part par l'entrée standard, jamais en argument ni en variable d'environnement.
    let mut ligne = requete.to_string();
    ligne.push('\n');
    {
        let e = entree.as_mut().expect("entrée");
        if let Err(err) = e.write_all(ligne.as_bytes()).and_then(|()| e.flush()) {
            return Err(ErreurGeneration::ReponseInattendue {
                fournisseur: ctx.fournisseur.to_string(),
                detail: format!("le script n'a pas pris la requête : {err}"),
            });
        }
    }
    drop(ligne);

    let (tx, rx) = mpsc::channel::<String>();
    std::thread::spawn(move || {
        for l in BufReader::new(sortie).lines().map_while(Result::ok) {
            if tx.send(l).is_err() {
                break;
            }
        }
    });
    let queue_erreurs = Arc::new(Mutex::new(String::new()));
    {
        let q = queue_erreurs.clone();
        std::thread::spawn(move || {
            for l in BufReader::new(erreurs).lines().map_while(Result::ok) {
                let mut q = q.lock().unwrap_or_else(|e| e.into_inner());
                q.push_str(&l);
                q.push('\n');
                let trop = q.len().saturating_sub(2000);
                if trop > 0 {
                    let coupe = (trop..q.len())
                        .find(|i| q.is_char_boundary(*i))
                        .unwrap_or(0);
                    q.drain(..coupe);
                }
            }
        });
    }

    let debut = Instant::now();
    let limite = ctx.delai_max + MARGE_DELAI;
    let mut annule_depuis: Option<Instant> = None;
    let mut fin: Option<Fin> = None;
    loop {
        match rx.recv_timeout(Duration::from_millis(25)) {
            Ok(l) => {
                if let Some(f) = traiter_ligne(&l, ctx, suivi) {
                    fin = Some(f);
                    break;
                }
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break,
        }
        if annulation.est_annulee() && annule_depuis.is_none() {
            // Fermer l'entrée dit au script d'annuler la requête en cours.
            entree = None;
            annule_depuis = Some(Instant::now());
        }
        if annule_depuis.is_some_and(|t| t.elapsed() > DELAI_ARRET) {
            garde.tuer();
            return Err(ErreurGeneration::Annulee);
        }
        if debut.elapsed() > limite {
            garde.tuer();
            return Err(ErreurGeneration::DelaiDepasse {
                secondes: ctx.delai_max.as_secs(),
            });
        }
    }
    drop(entree);
    garde.attendre(Duration::from_secs(2));

    match fin {
        Some(Fin::Fichier(r)) => Ok(r),
        Some(Fin::Erreur(ErreurGeneration::Annulee)) => Err(ErreurGeneration::Annulee),
        Some(Fin::Erreur(e)) => Err(e),
        None if annulation.est_annulee() => Err(ErreurGeneration::Annulee),
        None => {
            let q = queue_erreurs
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .clone();
            let detail = if q.trim().is_empty() {
                "le script s'est arrêté sans donner de résultat".to_string()
            } else {
                format!(
                    "le script s'est arrêté sans donner de résultat ({})",
                    nettoyer(q.trim(), ctx.cle)
                )
            };
            Err(ErreurGeneration::ReponseInattendue {
                fournisseur: ctx.fournisseur.to_string(),
                detail,
            })
        }
    }
}

/// Une ligne du script : un avancement est transmis, `fin` et `erreur` terminent.
fn traiter_ligne(
    ligne: &str,
    ctx: &Contexte<'_>,
    suivi: &mut dyn FnMut(Avancement),
) -> Option<Fin> {
    let v: Value = serde_json::from_str(ligne).ok()?;
    let texte = |c: &str| v.get(c).and_then(Value::as_str).map(str::to_string);
    match v.get("type").and_then(Value::as_str)? {
        "avancement" => {
            let etape = match v.get("etape").and_then(Value::as_str)? {
                "telechargement" => Etape::Telechargement,
                "en_file" => Etape::EnFile { position: None },
                _ => Etape::EnCours { pourcent: None },
            };
            suivi(Avancement {
                etape,
                message: texte("message").map(|m| nettoyer(&m, ctx.cle)),
            });
            None
        }
        "fin" => {
            let (Some(fichier), Some(extension), Some(type_mime)) =
                (texte("fichier"), texte("extension"), texte("type_mime"))
            else {
                return Some(Fin::Erreur(ErreurGeneration::ReponseInattendue {
                    fournisseur: ctx.fournisseur.to_string(),
                    detail: "résultat du script incomplet".into(),
                }));
            };
            let cout_reel = v
                .get("cout_reel")
                .and_then(Value::as_f64)
                .filter(|c| c.is_finite() && *c >= 0.0)
                .map(Montant::depuis_dollars);
            Some(Fin::Fichier(Resultat {
                fichier: PathBuf::from(fichier),
                extension,
                type_mime,
                cout_reel,
                identifiant_tache: None,
            }))
        }
        "erreur" => {
            let message = nettoyer(&texte("message").unwrap_or_default(), ctx.cle);
            let fournisseur = ctx.fournisseur.to_string();
            let genre = v.get("genre").and_then(Value::as_str).unwrap_or("autre");
            Some(Fin::Erreur(match genre {
                "cle_refusee" => ErreurGeneration::CleRefusee { fournisseur },
                "limite" => ErreurGeneration::Limite {
                    fournisseur,
                    detail: message,
                },
                "contenu_refuse" => ErreurGeneration::ContenuRefuse {
                    fournisseur,
                    detail: message,
                },
                "reseau" => ErreurGeneration::Reseau {
                    fournisseur,
                    detail: message,
                },
                "delai" => ErreurGeneration::DelaiDepasse {
                    secondes: ctx.delai_max.as_secs(),
                },
                "annulee" => ErreurGeneration::Annulee,
                "demande" => ErreurGeneration::Demande(message),
                _ => ErreurGeneration::ReponseInattendue {
                    fournisseur,
                    detail: message,
                },
            }))
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests;
