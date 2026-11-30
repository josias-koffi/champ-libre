//! Serveur local de l'aperçu : fichiers du projet et lecteur HyperFrames sur 127.0.0.1, à jeton, avec Range.
//!
//! Les URL ont la forme `http://127.0.0.1:<port>/<jeton>/<nom>/<chemin relatif>`. Chaque `nom` est un
//! montage (un dossier) qu'on ajoute ou retire pendant que le serveur tourne. Les fichiers sont lus en
//! flux : une vidéo de plusieurs Go ne passe jamais tout entière en mémoire.
//!
//! Un montage peut avoir un *substitut* ([`Serveur::substituer`]) : la requête sur un fichier est servie
//! depuis un autre fichier du même dossier (les proxys légers des vidéos de `sources/`, lot L4). Le type
//! MIME est alors celui du fichier servi.

use std::collections::HashMap;
use std::convert::Infallible;
use std::io;
use std::net::Ipv4Addr;
use std::path::{Path, PathBuf};
use std::sync::{Arc, RwLock};

use bytes::Bytes;
use futures_util::TryStreamExt;
use http_body_util::{combinators::BoxBody, BodyExt, Empty, StreamBody};
use hyper::body::{Frame, Incoming};
use hyper::header::{
    HeaderValue, ACCEPT_RANGES, CACHE_CONTROL, CONTENT_LENGTH, CONTENT_RANGE, CONTENT_TYPE, RANGE,
};
use hyper::{Method, Request, Response, StatusCode};
use hyper_util::rt::TokioIo;
use subtle::ConstantTimeEq;
use tokio::io::{AsyncReadExt, AsyncSeekExt};
use tokio::sync::watch;
use tokio::task::JoinHandle;
use tokio_util::io::ReaderStream;

/// Erreurs du serveur d'aperçu.
#[derive(Debug, thiserror::Error)]
pub enum ErreurApercu {
    #[error("nom de montage invalide « {0} » : lettres minuscules, chiffres et tirets seulement")]
    NomInvalide(String),
    #[error("dossier à monter introuvable ou illisible : {chemin}")]
    DossierIntrouvable {
        chemin: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("« {0} » n'est pas un dossier")]
    PasUnDossier(PathBuf),
}

/// Substitut d'un montage : reçoit le dossier monté (canonique) et le chemin relatif du fichier demandé,
/// et rend éventuellement le chemin d'un autre fichier à servir à sa place. Le résultat doit rester dans
/// le dossier monté, sans composant caché, sinon il est ignoré.
pub type Substitut = Arc<dyn Fn(&Path, &Path) -> Option<PathBuf> + Send + Sync>;

/// Un dossier monté, avec d'éventuelles réécritures de texte pour ses pages `.html`.
#[derive(Clone)]
struct Montage {
    dossier: PathBuf,
    /// Paires (texte cherché, remplacement) appliquées aux réponses `.html`.
    reecritures: Vec<(String, String)>,
    /// Fragment inséré juste après la balise `<head>` des pages `.html`, sauf si la page contient déjà
    /// le second texte (voir [`Serveur::injecter_en_tete`]).
    en_tete: Option<(String, String)>,
    substitut: Option<Substitut>,
}

/// Ce qu'on change dans une page `.html` servie.
#[derive(Clone, Default)]
struct Reecriture {
    regles: Vec<(String, String)>,
    en_tete: Option<(String, String)>,
}

impl Reecriture {
    fn est_vide(&self) -> bool {
        self.regles.is_empty() && self.en_tete.is_none()
    }
}

type Montages = Arc<RwLock<HashMap<String, Montage>>>;

/// Taille maximale d'une page `.html` réécrite en mémoire ; au-delà, elle est servie telle quelle.
const HTML_REECRIT_MAX: u64 = 8 * 1024 * 1024;
type Corps = BoxBody<Bytes, io::Error>;

/// Serveur HTTP local, lié à 127.0.0.1, protégé par un jeton aléatoire.
pub struct Serveur {
    port: u16,
    jeton: Arc<str>,
    montages: Montages,
    arret: watch::Sender<bool>,
    tache: Option<JoinHandle<()>>,
}

impl Serveur {
    /// Démarre sur un port libre de 127.0.0.1 avec un jeton de 32 octets (64 caractères hexadécimaux).
    pub async fn demarrer() -> io::Result<Serveur> {
        let mut alea = [0u8; 32];
        getrandom::fill(&mut alea).map_err(|e| io::Error::other(e.to_string()))?;
        let jeton: Arc<str> = alea
            .iter()
            .map(|o| format!("{o:02x}"))
            .collect::<String>()
            .into();

        let ecouteur = tokio::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await?;
        let port = ecouteur.local_addr()?.port();
        let montages: Montages = Arc::default();
        let (arret, rx) = watch::channel(false);
        let tache = tokio::spawn(boucle(ecouteur, jeton.clone(), montages.clone(), rx));
        Ok(Serveur {
            port,
            jeton,
            montages,
            arret,
            tache: Some(tache),
        })
    }

    pub fn port(&self) -> u16 {
        self.port
    }

    pub fn jeton(&self) -> &str {
        &self.jeton
    }

    /// `http://127.0.0.1:<port>/<jeton>`
    pub fn base(&self) -> String {
        format!("http://127.0.0.1:{}/{}", self.port, self.jeton)
    }

    /// Monte `dossier` sous `nom` et rend l'URL de base du montage (avec `/` final). Remplace un montage
    /// du même nom.
    pub fn monter(&self, nom: &str, dossier: &Path) -> Result<String, ErreurApercu> {
        if !nom_valide(nom) {
            return Err(ErreurApercu::NomInvalide(nom.to_owned()));
        }
        let canon =
            dunce::canonicalize(dossier).map_err(|source| ErreurApercu::DossierIntrouvable {
                chemin: dossier.to_owned(),
                source,
            })?;
        if !canon.is_dir() {
            return Err(ErreurApercu::PasUnDossier(dossier.to_owned()));
        }
        self.montages
            .write()
            .unwrap_or_else(|e| e.into_inner())
            .insert(
                nom.to_owned(),
                Montage {
                    dossier: canon,
                    reecritures: Vec::new(),
                    en_tete: None,
                    substitut: None,
                },
            );
        Ok(format!("{}/{}/", self.base(), nom))
    }

    /// Règle les réécritures des réponses `.html` du montage `nom` : chaque occurrence du texte cherché
    /// est remplacée dans le corps de la page (les autres fichiers ne changent pas). Sert à servir
    /// localement ce qu'une composition charge sur Internet (GSAP). Remplace les règles précédentes ;
    /// sans effet si le montage n'existe pas. Une page réécrite est servie entière (pas de `Range`).
    pub fn reecrire_html(&self, nom: &str, regles: Vec<(String, String)>) {
        if let Some(m) = self
            .montages
            .write()
            .unwrap_or_else(|e| e.into_inner())
            .get_mut(nom)
        {
            m.reecritures = regles;
        }
    }

    /// Règle le fragment inséré juste après `<head>` dans les pages `.html` du montage `nom` :
    /// `Some((fragment, sauf_si))`, où la page n'est pas touchée si elle contient déjà `sauf_si`.
    /// Sert à charger le runtime HyperFrames local dans l'aperçu. `None` le retire ; sans effet si le
    /// montage n'existe pas.
    pub fn injecter_en_tete(&self, nom: &str, en_tete: Option<(String, String)>) {
        if let Some(m) = self
            .montages
            .write()
            .unwrap_or_else(|e| e.into_inner())
            .get_mut(nom)
        {
            m.en_tete = en_tete;
        }
    }

    /// Règle le substitut du montage `nom` (voir [`Substitut`]) ; `None` le retire. Sans effet si le
    /// montage n'existe pas. Un `monter` du même nom remet le montage à zéro, substitut compris.
    pub fn substituer(&self, nom: &str, substitut: Option<Substitut>) {
        if let Some(m) = self
            .montages
            .write()
            .unwrap_or_else(|e| e.into_inner())
            .get_mut(nom)
        {
            m.substitut = substitut;
        }
    }

    /// Retire un montage (sans effet s'il n'existe pas).
    pub fn demonter(&self, nom: &str) {
        self.montages
            .write()
            .unwrap_or_else(|e| e.into_inner())
            .remove(nom);
    }

    /// Arrête le serveur et attend la fin de la boucle d'écoute.
    pub async fn arreter(mut self) {
        let _ = self.arret.send(true);
        if let Some(t) = self.tache.take() {
            let _ = t.await;
        }
    }
}

impl Drop for Serveur {
    fn drop(&mut self) {
        let _ = self.arret.send(true);
    }
}

fn nom_valide(nom: &str) -> bool {
    !nom.is_empty()
        && nom
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

async fn boucle(
    ecouteur: tokio::net::TcpListener,
    jeton: Arc<str>,
    montages: Montages,
    mut arret: watch::Receiver<bool>,
) {
    loop {
        let flux = tokio::select! {
            _ = arret.changed() => return,
            r = ecouteur.accept() => match r {
                Ok((flux, _)) => flux,
                Err(_) => continue,
            },
        };
        let (jeton, montages, mut arret) = (jeton.clone(), montages.clone(), arret.clone());
        tokio::spawn(async move {
            let service = hyper::service::service_fn(move |req| {
                let (jeton, montages) = (jeton.clone(), montages.clone());
                async move { Ok::<_, Infallible>(repondre(req, &jeton, &montages).await) }
            });
            let conn = hyper::server::conn::http1::Builder::new()
                .keep_alive(true)
                .serve_connection(TokioIo::new(flux), service);
            tokio::select! {
                _ = arret.changed() => {}
                _ = conn => {}
            }
        });
    }
}

fn vide(statut: StatusCode) -> Response<Corps> {
    let mut r = Response::new(Empty::<Bytes>::new().map_err(|e| match e {}).boxed());
    *r.status_mut() = statut;
    let h = r.headers_mut();
    h.insert(CACHE_CONTROL, HeaderValue::from_static("no-store"));
    h.insert(CONTENT_LENGTH, HeaderValue::from_static("0"));
    r
}

async fn repondre(req: Request<Incoming>, jeton: &str, montages: &Montages) -> Response<Corps> {
    let tete = req.method() == Method::HEAD;
    if req.method() != Method::GET && !tete {
        let mut r = vide(StatusCode::METHOD_NOT_ALLOWED);
        r.headers_mut()
            .insert(hyper::header::ALLOW, HeaderValue::from_static("GET, HEAD"));
        return r;
    }
    let Some((fichier, reecriture)) = resoudre(req.uri().path(), jeton, montages) else {
        return vide(StatusCode::NOT_FOUND);
    };
    let est_html = fichier
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("html") || e.eq_ignore_ascii_case("htm"));
    if est_html && !reecriture.est_vide() {
        if let Some(rep) = servir_reecrit(&fichier, &reecriture, tete).await {
            return rep;
        }
    }
    let range = req
        .headers()
        .get(RANGE)
        .and_then(|v| v.to_str().ok())
        .map(str::to_owned);
    servir(fichier, range, tete).await
}

/// Transforme le chemin de la requête en fichier ordinaire situé dans le dossier monté, ou `None` (404).
fn resoudre(chemin: &str, jeton: &str, montages: &Montages) -> Option<(PathBuf, Reecriture)> {
    let mut parties = chemin.strip_prefix('/')?.split('/');
    let recu = parties.next()?;
    if !bool::from(recu.as_bytes().ct_eq(jeton.as_bytes())) {
        return None;
    }
    let nom = parties.next()?;
    let Montage {
        dossier: racine,
        reecritures,
        en_tete,
        substitut,
    } = montages
        .read()
        .unwrap_or_else(|e| e.into_inner())
        .get(nom)?
        .clone();

    let reste: Vec<&str> = parties.collect();
    let mut cible = racine.clone();
    for (i, brut) in reste.iter().enumerate() {
        let segment = percent_encoding::percent_decode_str(brut)
            .decode_utf8()
            .ok()?;
        if segment.is_empty() {
            // Seul un `/` final (dossier) est toléré ; `a//b` est refusé.
            if i + 1 == reste.len() {
                break;
            }
            return None;
        }
        if segment.starts_with('.') || segment.contains(['/', '\\', '\0', ':']) {
            return None;
        }
        cible.push(&*segment);
    }
    let mut canon = dunce::canonicalize(&cible).ok()?;
    if canon.is_dir() {
        canon.push("index.html");
        canon = dunce::canonicalize(&canon).ok()?;
    }
    // Reste dans le dossier monté (même à travers un lien symbolique), sans passer par un nom caché.
    let relatif = canon.strip_prefix(&racine).ok()?;
    if relatif
        .components()
        .any(|c| c.as_os_str().to_string_lossy().starts_with('.'))
    {
        return None;
    }
    if !canon.is_file() {
        return None;
    }
    // Le substitut ne sert qu'un chemin qui reste lui aussi dans le dossier monté.
    if let Some(autre) = substitut.and_then(|f| f(&racine, relatif)) {
        if let Ok(autre) = dunce::canonicalize(&autre) {
            let sur = autre.is_file()
                && autre.strip_prefix(&racine).is_ok_and(|r| {
                    !r.components()
                        .any(|c| c.as_os_str().to_string_lossy().starts_with('.'))
                });
            if sur {
                return Some((
                    autre,
                    Reecriture {
                        regles: reecritures,
                        en_tete,
                    },
                ));
            }
        }
    }
    Some((
        canon,
        Reecriture {
            regles: reecritures,
            en_tete,
        },
    ))
}

/// Insère `fragment` juste après la balise ouvrante `<head …>` (casse ignorée), sinon au début de la page.
fn inserer_en_tete(texte: &str, fragment: &str) -> String {
    let bas = texte.to_ascii_lowercase();
    let mut depart = 0;
    while let Some(i) = bas[depart..].find("<head") {
        let debut = depart + i;
        let suite = bas.as_bytes().get(debut + 5).copied();
        // `<header>` n'est pas `<head>`.
        if matches!(
            suite,
            Some(b'>') | Some(b' ') | Some(b'\t') | Some(b'\n') | Some(b'\r')
        ) {
            if let Some(fin) = bas[debut..].find('>') {
                let apres = debut + fin + 1;
                return format!("{}{}{}", &texte[..apres], fragment, &texte[apres..]);
            }
        }
        depart = debut + 5;
    }
    format!("{fragment}{texte}")
}

/// Sert une page `.html` après réécriture. `None` : fichier trop gros ou illisible comme texte, on la
/// sert alors normalement.
async fn servir_reecrit(
    chemin: &Path,
    reecriture: &Reecriture,
    tete: bool,
) -> Option<Response<Corps>> {
    if tokio::fs::metadata(chemin).await.ok()?.len() > HTML_REECRIT_MAX {
        return None;
    }
    let mut texte = String::from_utf8(tokio::fs::read(chemin).await.ok()?).ok()?;
    for (de, vers) in &reecriture.regles {
        if !de.is_empty() {
            texte = texte.replace(de.as_str(), vers);
        }
    }
    if let Some((fragment, sauf_si)) = &reecriture.en_tete {
        if sauf_si.is_empty() || !texte.contains(sauf_si.as_str()) {
            texte = inserer_en_tete(&texte, fragment);
        }
    }
    let longueur = texte.len() as u64;
    let corps: Corps = if tete {
        Empty::<Bytes>::new().map_err(|e| match e {}).boxed()
    } else {
        http_body_util::Full::new(Bytes::from(texte))
            .map_err(|e| match e {})
            .boxed()
    };
    let mut rep = Response::new(corps);
    let h = rep.headers_mut();
    h.insert(CONTENT_TYPE, HeaderValue::from_static(mime(chemin)));
    h.insert(CONTENT_LENGTH, HeaderValue::from(longueur));
    h.insert(CACHE_CONTROL, HeaderValue::from_static("no-store"));
    Some(rep)
}

/// Analyse `bytes=a-b`, `bytes=a-` ou `bytes=-n` (première plage seulement). `None` si invalide.
fn plage(entete: &str, taille: u64) -> Option<(u64, u64)> {
    let spec = entete.strip_prefix("bytes=")?.split(',').next()?.trim();
    let (d, f) = spec.split_once('-')?;
    if d.is_empty() {
        let n: u64 = f.parse().ok().filter(|&n| n > 0)?;
        return Some((taille.saturating_sub(n), taille.checked_sub(1)?));
    }
    let debut: u64 = d.parse().ok()?;
    let fin: u64 = if f.is_empty() {
        taille.checked_sub(1)?
    } else {
        f.parse().ok()?
    };
    (debut <= fin && debut < taille).then_some((debut, fin.min(taille - 1)))
}

fn mime(p: &Path) -> &'static str {
    let ext = p
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    match ext.as_str() {
        "html" | "htm" => "text/html; charset=utf-8",
        "js" | "mjs" => "text/javascript; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "json" => "application/json; charset=utf-8",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "webp" => "image/webp",
        "gif" => "image/gif",
        "woff2" => "font/woff2",
        "ttf" => "font/ttf",
        "otf" => "font/otf",
        "mp4" => "video/mp4",
        "webm" => "video/webm",
        "mov" => "video/quicktime",
        "m4a" => "audio/mp4",
        "mp3" => "audio/mpeg",
        "wav" => "audio/wav",
        "ogg" => "audio/ogg",
        "vtt" => "text/vtt; charset=utf-8",
        "srt" => "text/plain; charset=utf-8",
        _ => "application/octet-stream",
    }
}

async fn servir(chemin: PathBuf, range: Option<String>, tete: bool) -> Response<Corps> {
    let Ok(mut f) = tokio::fs::File::open(&chemin).await else {
        return vide(StatusCode::NOT_FOUND);
    };
    let Ok(taille) = f.metadata().await.map(|m| m.len()) else {
        return vide(StatusCode::NOT_FOUND);
    };
    let (statut, debut, fin) = match range.as_deref() {
        None => (StatusCode::OK, 0, taille.saturating_sub(1)),
        Some(r) => match plage(r, taille) {
            Some((d, e)) => (StatusCode::PARTIAL_CONTENT, d, e),
            None => {
                let mut rep = vide(StatusCode::RANGE_NOT_SATISFIABLE);
                if let Ok(v) = HeaderValue::from_str(&format!("bytes */{taille}")) {
                    rep.headers_mut().insert(CONTENT_RANGE, v);
                }
                return rep;
            }
        },
    };
    let longueur = if taille == 0 { 0 } else { fin - debut + 1 };

    let corps: Corps = if tete || longueur == 0 {
        Empty::<Bytes>::new().map_err(|e| match e {}).boxed()
    } else {
        if debut > 0 && f.seek(io::SeekFrom::Start(debut)).await.is_err() {
            return vide(StatusCode::INTERNAL_SERVER_ERROR);
        }
        let flux = ReaderStream::with_capacity(f.take(longueur), 64 * 1024).map_ok(Frame::data);
        StreamBody::new(flux).boxed()
    };

    let mut rep = Response::new(corps);
    *rep.status_mut() = statut;
    let h = rep.headers_mut();
    h.insert(CONTENT_TYPE, HeaderValue::from_static(mime(&chemin)));
    h.insert(CONTENT_LENGTH, HeaderValue::from(longueur));
    h.insert(ACCEPT_RANGES, HeaderValue::from_static("bytes"));
    h.insert(CACHE_CONTROL, HeaderValue::from_static("no-store"));
    if statut == StatusCode::PARTIAL_CONTENT {
        if let Ok(v) = HeaderValue::from_str(&format!("bytes {debut}-{fin}/{taille}")) {
            h.insert(CONTENT_RANGE, v);
        }
    }
    rep
}

#[cfg(test)]
mod tests;
