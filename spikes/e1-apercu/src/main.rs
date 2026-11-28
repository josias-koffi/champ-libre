//! Essai E1 : lire une composition HyperFrames et des vidéos dans la vue web Tauri 2,
//! servies par un protocole `champ://` qui gère les requêtes Range.

use std::borrow::Cow;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use tauri::http::{header, Request, Response, StatusCode};
use tauri::{AppHandle, Manager, WebviewUrl, WebviewWindowBuilder};

/// Journal des requêtes vues par le protocole (pour le JSON de résultats).
static JOURNAL: Mutex<Vec<Value>> = Mutex::new(Vec::new());

fn racine() -> PathBuf {
    std::env::var("E1_WWW")
        .map(PathBuf::from)
        .unwrap_or_else(|_| Path::new(env!("CARGO_MANIFEST_DIR")).join("www"))
}

fn mime(p: &Path) -> &'static str {
    match p.extension().and_then(|e| e.to_str()).unwrap_or("") {
        "html" => "text/html; charset=utf-8",
        "js" | "mjs" => "text/javascript; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "json" => "application/json",
        "mp4" => "video/mp4",
        "webm" => "video/webm",
        "png" => "image/png",
        _ => "application/octet-stream",
    }
}

/// Analyse `bytes=a-b`, `bytes=a-` ou `bytes=-n`. None si invalide.
fn plage(entete: &str, taille: u64) -> Option<(u64, u64)> {
    let spec = entete.strip_prefix("bytes=")?.split(',').next()?.trim();
    let (d, f) = spec.split_once('-')?;
    if d.is_empty() {
        let n: u64 = f.parse().ok()?;
        return Some((taille.saturating_sub(n), taille.checked_sub(1)?));
    }
    let debut: u64 = d.parse().ok()?;
    let fin: u64 = if f.is_empty() { taille.checked_sub(1)? } else { f.parse().ok()? };
    (debut <= fin && debut < taille).then_some((debut, fin.min(taille - 1)))
}

fn repondre(req: &Request<Vec<u8>>) -> Response<Cow<'static, [u8]>> {
    let t0 = Instant::now();
    let chemin_url = req.uri().path().trim_start_matches('/');
    let decode = chemin_url.replace("%20", " ");
    let rel = Path::new(&decode);
    // Pas de remontée de dossier : seuls des composants normaux sont acceptés.
    let sain = rel.components().all(|c| matches!(c, std::path::Component::Normal(_)));
    let fichier = racine().join(if decode.is_empty() { "index.html" } else { &decode });
    let builder = |s: StatusCode| {
        Response::builder()
            .status(s)
            .header(header::ACCESS_CONTROL_ALLOW_ORIGIN, "*")
            .header(header::ACCEPT_RANGES, "bytes")
    };
    let erreur = |s: StatusCode| builder(s).body(Cow::Borrowed(&[][..])).unwrap();

    if !sain || !fichier.is_file() {
        journaliser(req, &decode, 404, None, 0, t0);
        return erreur(StatusCode::NOT_FOUND);
    }
    let Ok(mut f) = File::open(&fichier) else { return erreur(StatusCode::NOT_FOUND) };
    let taille = f.metadata().map(|m| m.len()).unwrap_or(0);
    // Essais de contournement : ?m=plein répond toujours 200 avec le fichier entier, sans Range.
    let plein = req.uri().query().map_or(false, |q| q.contains("m=plein"));
    let range = req.headers().get(header::RANGE).and_then(|v| v.to_str().ok()).map(str::to_owned)
        .filter(|_| !plein);

    let (statut, debut, fin) = match range.as_deref() {
        None => (StatusCode::OK, 0, taille.saturating_sub(1)),
        Some(r) => match plage(r, taille) {
            Some((d, e)) => (StatusCode::PARTIAL_CONTENT, d, e),
            None => {
                journaliser(req, &decode, 416, range, 0, t0);
                return builder(StatusCode::RANGE_NOT_SATISFIABLE)
                    .header(header::CONTENT_RANGE, format!("bytes */{taille}"))
                    .body(Cow::Borrowed(&[][..]))
                    .unwrap();
            }
        },
    };
    let longueur = if taille == 0 { 0 } else { fin - debut + 1 };
    let mut corps = vec![0u8; longueur as usize];
    if f.seek(SeekFrom::Start(debut)).and_then(|_| f.read_exact(&mut corps)).is_err() {
        return erreur(StatusCode::INTERNAL_SERVER_ERROR);
    }
    journaliser(req, &decode, statut.as_u16(), range, longueur, t0);
    let mut b = builder(statut)
        .header(header::CONTENT_TYPE, mime(&fichier))
        .header(header::CONTENT_LENGTH, longueur);
    if statut == StatusCode::PARTIAL_CONTENT {
        b = b.header(header::CONTENT_RANGE, format!("bytes {debut}-{fin}/{taille}"));
    }
    b.body(Cow::Owned(corps)).unwrap()
}

fn journaliser(_: &Request<Vec<u8>>, chemin: &str, statut: u16, range: Option<String>, octets: u64, t0: Instant) {
    if let Ok(mut j) = JOURNAL.lock() {
        j.push(json!({ "chemin": chemin, "statut": statut, "range": range, "octets": octets,
                        "ms": t0.elapsed().as_secs_f64() * 1000.0 }));
    }
}

/// Commande appelée par la page : écrit le JSON de résultats puis ferme l'application.
#[tauri::command]
fn enregistrer_resultats(app: AppHandle, mut resultats: Value) -> Result<(), String> {
    let journal = JOURNAL.lock().map(|j| j.clone()).unwrap_or_default();
    let n206 = journal.iter().filter(|e| e["statut"] == 206).count();
    let n200 = journal.iter().filter(|e| e["statut"] == 200).count();
    let n404 = journal.iter().filter(|e| e["statut"] == 404).count();
    resultats["protocole"] = json!({
        "requetes": journal.len(), "reponses_206": n206, "reponses_200": n200, "reponses_404": n404,
        "requetes_range_video": journal.iter().filter(|e| e["range"].is_string()
            && e["chemin"].as_str().map_or(false, |c| c.ends_with(".mp4") || c.ends_with(".webm"))).take(60).collect::<Vec<_>>(),
        "introuvables": journal.iter().filter(|e| e["statut"] == 404).collect::<Vec<_>>(),
    });
    let sortie = std::env::var("E1_OUT").unwrap_or_else(|_| "resultats-linux.json".into());
    std::fs::write(&sortie, serde_json::to_string_pretty(&resultats).unwrap()).map_err(|e| e.to_string())?;
    println!("résultats écrits dans {sortie}");
    app.exit(0);
    Ok(())
}

fn main() {
    tauri::Builder::default()
        .register_asynchronous_uri_scheme_protocol("champ", |_ctx, req, responder| {
            // Hors du fil de l'interface : la lecture disque ne bloque pas la vue.
            std::thread::spawn(move || responder.respond(repondre(&req)));
        })
        .invoke_handler(tauri::generate_handler![enregistrer_resultats])
        .setup(|app| {
            // Linux/macOS : champ://localhost/ ; Windows/Android : http://champ.localhost/
            let url = if cfg!(any(windows, target_os = "android")) {
                "http://champ.localhost/index.html"
            } else {
                "champ://localhost/index.html"
            };
            // Témoin : E1_URL=http://127.0.0.1:8099/index.html sert la même page en HTTP classique.
            let url = std::env::var("E1_URL").unwrap_or_else(|_| url.to_string());
            WebviewWindowBuilder::new(app, "main", WebviewUrl::External(url.parse().unwrap()))
                .title("E1 aperçu")
                .inner_size(1100.0, 800.0)
                .build()?;
            // Garde-fou : l'application se ferme seule.
            let h = app.handle().clone();
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_secs(120));
                let sortie = std::env::var("E1_OUT").unwrap_or_else(|_| "resultats-linux.json".into());
                let _ = std::fs::write(&sortie, r#"{"erreur":"délai dépassé : la page n'a rien renvoyé"}"#);
                h.exit(2);
            });
            let _ = app.get_webview_window("main");
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("erreur au lancement");
}
