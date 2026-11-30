//! Faux serveur local qui imite les requêtes HTTP **que le Vercel AI SDK fait réellement** à fal, Google et
//! OpenRouter (paquets figés dans `sdk/package.json`), pour les tests de cette crate et ceux de l'app. Aucun
//! appel réel, aucun jeton dépensé.
//!
//! Disponible dans les tests de la crate, et ailleurs avec la feature `faux` :
//!
//! ```toml
//! [dev-dependencies]
//! champ-providers = { path = "../champ-providers", features = ["faux"] }
//! ```
//!
//! ```ignore
//! let serveur = champ_providers::faux::FauxServeur::demarrer();
//! // Un fournisseur dont `adresse_base` = serveur.adresse ; la clé acceptée est serveur.cle().
//! let texte = format!("... adresse_base = \"{}\" ...", serveur.adresse);
//! // Après l'appel : serveur.requetes() liste ce qui est arrivé (chemin, en-têtes, corps JSON).
//! ```
//!
//! Écoute sur `127.0.0.1:0`, un thread par connexion, arrêt à la destruction. Le script du SDK, quand
//! `adresse_base` n'est pas une adresse officielle, vise cette adresse pour tout (y compris les adresses
//! `fal.run` et `queue.fal.run` que `@ai-sdk/fal` écrit en dur pour la voix et la vidéo).
//!
//! - **fal** (clé : `Authorization: Key <clé>`) : `POST /<modèle>` (le chemin chez fal, ex. `/fal-ai/flux-2`).
//!   Le genre se devine au chemin : contient `video`, `veo` ou `kling` → vidéo, file d'attente : rend
//!   `request_id` et `response_url` (sur `https://queue.fal.run`, redirigé ici par le script) ; `GET <response_url>` rend 400 « Request is still in progress »
//!   ([`Options::polls_en_file`] fois, ou toujours avec [`Options::file_sans_fin`]), puis `{video:{url}}` ;
//!   contient `tts`, `speech` ou `voix` → `{audio:{url}}` (WAV) ; sinon `{images:[{url}]}` (PNG). Les fichiers
//!   sont servis sous `/fichiers/…`, sans clé. `GET …/requests/<id bidon>/status` rend 404 (test de clé).
//! - **Google** (clé : `x-goog-api-key`) : `POST /v1beta/models/<id>:generateContent` rend un PCM 24 kHz
//!   (si `responseModalities` contient `AUDIO`) ou un PNG, en base64 ; `GET /v1beta/models` liste.
//!   Mauvaise clé : 400 « API key not valid », comme le vrai.
//! - **OpenRouter** (clé : `Authorization: Bearer <clé>`) : `POST /api/v1/images` rend une image en
//!   `b64_json` et `usage.cost` ; `GET /api/v1/key` rend des infos sur la clé.
//!
//! Mauvaise clé : 401 (400 pour Google). [`FauxServeur::regler`] change les [`Options`] en route (échec
//! imposé, file sans fin, latence…).

use std::collections::{BTreeMap, HashMap};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::JoinHandle;
use std::time::Duration;

use serde_json::{json, Value};

use base64::Engine;

fn base64_encode(octets: &[u8]) -> String {
    base64::engine::general_purpose::STANDARD.encode(octets)
}

/// Emballe du PCM 16 bits little-endian mono dans un fichier WAV.
pub fn pcm16_en_wav(pcm: &[u8], hz: u32) -> Vec<u8> {
    let taille = pcm.len() as u32;
    let mut w = Vec::with_capacity(44 + pcm.len());
    w.extend_from_slice(b"RIFF");
    w.extend_from_slice(&(36 + taille).to_le_bytes());
    w.extend_from_slice(b"WAVEfmt ");
    w.extend_from_slice(&16u32.to_le_bytes());
    w.extend_from_slice(&1u16.to_le_bytes()); // PCM
    w.extend_from_slice(&1u16.to_le_bytes()); // mono
    w.extend_from_slice(&hz.to_le_bytes());
    w.extend_from_slice(&(hz * 2).to_le_bytes()); // octets par seconde
    w.extend_from_slice(&2u16.to_le_bytes()); // alignement
    w.extend_from_slice(&16u16.to_le_bytes()); // bits
    w.extend_from_slice(b"data");
    w.extend_from_slice(&taille.to_le_bytes());
    w.extend_from_slice(pcm);
    w
}

/// Clé acceptée par défaut.
pub const CLE_FAUX: &str = "cle-de-test";
/// Coût (dollars) rendu par le faux OpenRouter (`usage.cost`).
pub const COUT_FAUX_OPENROUTER: f64 = 0.0391;

const PNG_1X1: &str = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg==";

/// Un « MP4 » minuscule : une boîte `ftyp` (marque `isom`) et une boîte `free`. Assez pour reconnaître le
/// type de fichier, pas pour le lire.
pub fn mp4_minuscule() -> Vec<u8> {
    let mut v = Vec::new();
    v.extend_from_slice(&24u32.to_be_bytes());
    v.extend_from_slice(b"ftypisom");
    v.extend_from_slice(&512u32.to_be_bytes());
    v.extend_from_slice(b"isommp41");
    v.extend_from_slice(&8u32.to_be_bytes());
    v.extend_from_slice(b"free");
    v
}

pub fn png_minuscule() -> Vec<u8> {
    base64::engine::general_purpose::STANDARD
        .decode(PNG_1X1)
        .expect("PNG intégré valide")
}

/// Un son de 0,1 s (440 Hz) en PCM 16 bits mono, 24 kHz.
pub fn pcm_minuscule() -> Vec<u8> {
    (0..2400)
        .flat_map(|i| {
            let t = i as f64 / 24_000.0;
            let v = ((t * 440.0 * std::f64::consts::TAU).sin() * 8000.0) as i16;
            v.to_le_bytes()
        })
        .collect()
}

#[derive(Debug, Clone)]
pub struct Options {
    /// Clé acceptée.
    pub cle: String,
    /// Nombre d'interrogations (vidéo fal) qui rendent « Request is still in progress » avant le résultat.
    pub polls_en_file: u32,
    /// fal : la tâche reste en cours pour toujours.
    pub file_sans_fin: bool,
    /// fal : la tâche finit en erreur (422, ce texte).
    pub echec_tache: Option<String>,
    /// Pause (ms) avant de répondre à une requête POST : pour essayer l'annulation et le délai.
    pub latence_ms: u64,
    /// Toute requête authentifiée reçoit ce statut et ce corps (ex. 429).
    pub erreur_imposee: Option<(u16, String)>,
    /// Gemini : réponse sans données (refus de contenu) avec `blockReason`.
    pub gemini_bloque: bool,
}

impl Default for Options {
    fn default() -> Self {
        Options {
            cle: CLE_FAUX.to_string(),
            polls_en_file: 1,
            file_sans_fin: false,
            echec_tache: None,
            latence_ms: 0,
            erreur_imposee: None,
            gemini_bloque: false,
        }
    }
}

/// Une requête reçue.
#[derive(Debug, Clone)]
pub struct RequeteRecue {
    pub methode: String,
    /// Chemin et requête (`/v1beta/models?pageSize=1`).
    pub chemin: String,
    /// Noms en minuscules.
    pub en_tetes: BTreeMap<String, String>,
    pub corps: Vec<u8>,
}

impl RequeteRecue {
    pub fn json(&self) -> Value {
        serde_json::from_slice(&self.corps).unwrap_or(Value::Null)
    }
}

struct Tache {
    polls: u32,
}

#[derive(Default)]
struct Etat {
    options: Options,
    requetes: Vec<RequeteRecue>,
    taches: HashMap<String, Tache>,
    prochain: u32,
}

pub struct FauxServeur {
    /// `http://127.0.0.1:<port>`, à mettre dans `adresse_base`.
    pub adresse: String,
    etat: Arc<Mutex<Etat>>,
    arret: Arc<AtomicBool>,
    addr: SocketAddr,
    fil: Option<JoinHandle<()>>,
}

impl FauxServeur {
    pub fn demarrer() -> FauxServeur {
        Self::avec(Options::default())
    }

    pub fn avec(options: Options) -> FauxServeur {
        let ecoute = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).expect("port local libre");
        let addr = ecoute.local_addr().expect("adresse locale");
        let adresse = format!("http://127.0.0.1:{}", addr.port());
        let etat = Arc::new(Mutex::new(Etat {
            options,
            ..Default::default()
        }));
        let arret = Arc::new(AtomicBool::new(false));
        let fil = {
            let (etat, arret, adresse) = (etat.clone(), arret.clone(), adresse.clone());
            std::thread::spawn(move || {
                for flux in ecoute.incoming() {
                    if arret.load(Ordering::SeqCst) {
                        break;
                    }
                    if let Ok(flux) = flux {
                        let (etat, adresse) = (etat.clone(), adresse.clone());
                        std::thread::spawn(move || {
                            let _ = traiter(flux, &etat, &adresse);
                        });
                    }
                }
            })
        };
        FauxServeur {
            adresse,
            etat,
            arret,
            addr,
            fil: Some(fil),
        }
    }

    /// La clé acceptée.
    pub fn cle(&self) -> String {
        self.verrou().options.cle.clone()
    }

    pub fn regler(&self, f: impl FnOnce(&mut Options)) {
        f(&mut self.verrou().options);
    }

    /// Toutes les requêtes reçues, dans l'ordre.
    pub fn requetes(&self) -> Vec<RequeteRecue> {
        self.verrou().requetes.clone()
    }

    /// Les requêtes dont la méthode est `methode` et dont le chemin contient `fragment`.
    pub fn requetes_vers(&self, methode: &str, fragment: &str) -> Vec<RequeteRecue> {
        self.requetes()
            .into_iter()
            .filter(|r| r.methode == methode && r.chemin.contains(fragment))
            .collect()
    }

    fn verrou(&self) -> MutexGuard<'_, Etat> {
        self.etat.lock().unwrap_or_else(|e| e.into_inner())
    }
}

impl Drop for FauxServeur {
    fn drop(&mut self) {
        self.arret.store(true, Ordering::SeqCst);
        let _ = TcpStream::connect(self.addr);
        if let Some(f) = self.fil.take() {
            let _ = f.join();
        }
    }
}

type Rep = (u16, &'static str, Vec<u8>);

fn json_rep(statut: u16, v: Value) -> Rep {
    (statut, "application/json", v.to_string().into_bytes())
}

fn traiter(flux: TcpStream, etat: &Mutex<Etat>, adresse: &str) -> std::io::Result<()> {
    flux.set_read_timeout(Some(Duration::from_secs(10)))?;
    let mut lecteur = BufReader::new(flux.try_clone()?);
    let mut ligne = String::new();
    if lecteur.read_line(&mut ligne)? == 0 {
        return Ok(());
    }
    let mut mots = ligne.split_whitespace();
    let methode = mots.next().unwrap_or("").to_string();
    let chemin = mots.next().unwrap_or("/").to_string();
    let mut en_tetes = BTreeMap::new();
    loop {
        let mut l = String::new();
        if lecteur.read_line(&mut l)? == 0 || l.trim().is_empty() {
            break;
        }
        if let Some((k, v)) = l.split_once(':') {
            en_tetes.insert(k.trim().to_ascii_lowercase(), v.trim().to_string());
        }
    }
    let longueur: usize = en_tetes
        .get("content-length")
        .and_then(|v| v.parse().ok())
        .unwrap_or(0);
    let mut corps = vec![0u8; longueur];
    lecteur.read_exact(&mut corps)?;
    let requete = RequeteRecue {
        methode,
        chemin,
        en_tetes,
        corps,
    };
    let (statut, mime, octets, latence) = {
        let mut e = etat.lock().unwrap_or_else(|p| p.into_inner());
        e.requetes.push(requete.clone());
        let latence = if requete.methode == "POST" {
            e.options.latence_ms
        } else {
            0
        };
        let (statut, mime, octets) = repondre(&mut e, &requete, adresse);
        (statut, mime, octets, latence)
    };
    if latence > 0 {
        std::thread::sleep(Duration::from_millis(latence));
    }
    let raison = match statut {
        200 => "OK",
        202 => "Accepted",
        _ => "Erreur",
    };
    let mut flux = flux;
    write!(
        flux,
        "HTTP/1.1 {statut} {raison}\r\nContent-Type: {mime}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        octets.len()
    )?;
    flux.write_all(&octets)?;
    flux.flush()
}

fn repondre(e: &mut Etat, r: &RequeteRecue, adresse: &str) -> Rep {
    let chemin = r.chemin.split('?').next().unwrap_or("/").to_string();
    if let Some(nom) = chemin.strip_prefix("/fichiers/") {
        return match nom.rsplit('.').next() {
            Some("mp4") => (200, "video/mp4", mp4_minuscule()),
            Some("wav") => (200, "audio/wav", pcm16_en_wav(&pcm_minuscule(), 24_000)),
            Some("png") => (200, "image/png", png_minuscule()),
            _ => json_rep(404, json!({"detail": "fichier inconnu"})),
        };
    }
    let gemini = chemin.starts_with("/v1beta/");
    let openrouter = chemin.starts_with("/api/v1/");
    let attendu = if gemini {
        e.options.cle.clone()
    } else if openrouter {
        format!("Bearer {}", e.options.cle)
    } else {
        format!("Key {}", e.options.cle)
    };
    let recu = if gemini {
        r.en_tetes.get("x-goog-api-key")
    } else {
        r.en_tetes.get("authorization")
    };
    if recu != Some(&attendu) {
        return if gemini {
            json_rep(
                400,
                json!({"error": {"code": 400, "message": "API key not valid. Please pass a valid API key.", "status": "INVALID_ARGUMENT"}}),
            )
        } else if openrouter {
            json_rep(
                401,
                json!({"error": {"code": 401, "message": "No auth credentials found"}}),
            )
        } else {
            json_rep(401, json!({"detail": "Unauthorized"}))
        };
    }
    if let Some((statut, corps)) = &e.options.erreur_imposee {
        return (*statut, "application/json", corps.clone().into_bytes());
    }
    if gemini {
        return gemini_rep(e, r, &chemin);
    }
    if openrouter {
        return openrouter_rep(r, &chemin);
    }
    fal_rep(e, r, &chemin, adresse)
}

fn gemini_rep(e: &Etat, r: &RequeteRecue, chemin: &str) -> Rep {
    if r.methode == "GET" && chemin == "/v1beta/models" {
        return json_rep(
            200,
            json!({"models": [{"name": "models/gemini-2.5-flash-preview-tts"}]}),
        );
    }
    if r.methode == "POST" && chemin.ends_with(":generateContent") {
        if e.options.gemini_bloque {
            return json_rep(
                200,
                json!({"promptFeedback": {"blockReason": "PROHIBITED_CONTENT"}}),
            );
        }
        let audio = r.json()["generationConfig"]["responseModalities"]
            .as_array()
            .is_some_and(|m| m.iter().any(|x| x == "AUDIO"));
        let inline = if audio {
            json!({"mimeType": "audio/L16;codec=pcm;rate=24000", "data": base64_encode(&pcm_minuscule())})
        } else {
            json!({"mimeType": "image/png", "data": base64_encode(&png_minuscule())})
        };
        return json_rep(
            200,
            json!({"candidates": [{"content": {"parts": [{"inlineData": inline}]}, "finishReason": "STOP"}]}),
        );
    }
    json_rep(404, json!({"error": {"message": "inconnu"}}))
}

fn openrouter_rep(r: &RequeteRecue, chemin: &str) -> Rep {
    if r.methode == "GET" && chemin == "/api/v1/key" {
        return json_rep(200, json!({"data": {"label": "cle de test", "usage": 0}}));
    }
    if r.methode == "POST" && chemin == "/api/v1/images" {
        return json_rep(
            200,
            json!({
                "created": 1,
                "data": [{"b64_json": base64_encode(&png_minuscule()), "media_type": "image/png"}],
                "usage": {"prompt_tokens": 12, "completion_tokens": 1290, "total_tokens": 1302,
                    "cost": COUT_FAUX_OPENROUTER}
            }),
        );
    }
    json_rep(404, json!({"error": {"message": "inconnu"}}))
}

fn genre_fal(chemin: &str) -> &'static str {
    let m = chemin.to_lowercase();
    if ["video", "veo", "kling"].iter().any(|k| m.contains(k)) {
        "video"
    } else if ["tts", "speech", "voix"].iter().any(|k| m.contains(k)) {
        "audio"
    } else {
        "image"
    }
}

fn fal_rep(e: &mut Etat, r: &RequeteRecue, chemin: &str, adresse: &str) -> Rep {
    let propre = chemin.trim_matches('/');
    // GET <response_url> : `<propriétaire>/<app>/requests/<id>` (et `/status`, que le test de clé interroge).
    if let Some((_, apres)) = propre.split_once("/requests/") {
        let (id, suite) = match apres.split_once('/') {
            Some((id, suite)) => (id, suite),
            None => (apres, ""),
        };
        if r.methode != "GET" || !suite.is_empty() || !e.taches.contains_key(id) {
            return json_rep(404, json!({"detail": "Request not found"}));
        }
        let (file, sans_fin, echec) = (
            e.options.polls_en_file,
            e.options.file_sans_fin,
            e.options.echec_tache.clone(),
        );
        let tache = e.taches.get_mut(id).expect("tâche");
        tache.polls += 1;
        if sans_fin || tache.polls <= file {
            return json_rep(400, json!({"detail": "Request is still in progress"}));
        }
        if let Some(msg) = echec {
            return json_rep(422, json!({"error": {"message": msg, "code": 422}}));
        }
        let url = format!("{adresse}/fichiers/{id}.mp4");
        return json_rep(
            200,
            json!({"video": {"url": url, "content_type": "video/mp4", "duration": 4.0}, "seed": 1}),
        );
    }
    if r.methode == "POST" && !propre.is_empty() {
        e.prochain += 1;
        let id = format!("req-{:04}", e.prochain);
        let url = |ext: &str| format!("{adresse}/fichiers/{id}.{ext}");
        return match genre_fal(propre) {
            "video" => {
                e.taches.insert(id.clone(), Tache { polls: 0 });
                let po_a: String = propre.split('/').take(2).collect::<Vec<_>>().join("/");
                // Comme le vrai fal : l'adresse de résultat est sur `queue.fal.run` (le SDK refuse une autre
                // origine) ; le script la redirige vers ce faux serveur.
                let racine = format!("https://queue.fal.run/{po_a}/requests/{id}");
                json_rep(
                    200,
                    json!({
                        "request_id": id,
                        "status_url": format!("{racine}/status"),
                        "response_url": racine,
                        "cancel_url": format!("{racine}/cancel"),
                    }),
                )
            }
            "audio" => json_rep(
                200,
                // Le SDK n'accepte que l'origine de sa requête (`https://fal.run`) pour la voix.
                json!({"audio": {"url": format!("https://fal.run/fichiers/{id}.wav"), "content_type": "audio/wav"}, "duration_ms": 100}),
            ),
            _ => json_rep(
                200,
                json!({"images": [{"url": url("png"), "content_type": "image/png"}], "seed": 1}),
            ),
        };
    }
    json_rep(404, json!({"detail": "Not found"}))
}
