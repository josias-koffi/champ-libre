//! Essai E4 : transcription locale avec whisper-rs.
//! Usage : e4-transcription <audio.wav 16 kHz mono> <modele.bin> [--threads N] [--mots] [--sortie fichier.json]

use serde::Serialize;
use std::time::Instant;
use whisper_rs::{FullParams, SamplingStrategy, WhisperContext, WhisperContextParameters};

#[derive(Serialize)]
struct Mot {
    texte: String,
    debut_s: f64,
    fin_s: f64,
    proba: f32,
}

#[derive(Serialize)]
struct Segment {
    debut_s: f64,
    fin_s: f64,
    texte: String,
    mots: Vec<Mot>,
}

#[derive(Serialize)]
struct Sortie {
    modele: String,
    threads: i32,
    audio_s: f64,
    chargement_s: f64,
    transcription_s: f64,
    rtf: f64,
    segments: Vec<Segment>,
}

/// Lit un WAV PCM 16 bits mono 16 kHz (sortie de ffmpeg) sans dépendance.
fn lire_wav(chemin: &str) -> Vec<f32> {
    let o = std::fs::read(chemin).expect("lecture du WAV");
    let mut i = 12;
    while i + 8 <= o.len() {
        let id = &o[i..i + 4];
        let n = u32::from_le_bytes(o[i + 4..i + 8].try_into().unwrap()) as usize;
        if id == b"data" {
            let fin = (i + 8 + n).min(o.len());
            return o[i + 8..fin]
                .chunks_exact(2)
                .map(|b| i16::from_le_bytes([b[0], b[1]]) as f32 / 32768.0)
                .collect();
        }
        i += 8 + n + (n & 1);
    }
    panic!("pas de bloc data");
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 3 {
        eprintln!("usage: {} <audio.wav> <modele.bin> [--threads N] [--mots] [--sortie f.json]", args[0]);
        std::process::exit(2);
    }
    let mut threads = 4;
    let mut mots = false;
    let mut sortie: Option<String> = None;
    let mut i = 3;
    while i < args.len() {
        match args[i].as_str() {
            "--threads" => { threads = args[i + 1].parse().unwrap(); i += 1 }
            "--mots" => mots = true,
            "--sortie" => { sortie = Some(args[i + 1].clone()); i += 1 }
            a => panic!("option inconnue {a}"),
        }
        i += 1;
    }
    let pcm = lire_wav(&args[1]);
    let audio_s = pcm.len() as f64 / 16000.0;

    let t0 = Instant::now();
    let mut cp = WhisperContextParameters::default();
    cp.use_gpu(false);
    let ctx = WhisperContext::new_with_params(&args[2], cp).expect("chargement du modèle");
    let mut state = ctx.create_state().expect("état");
    let chargement_s = t0.elapsed().as_secs_f64();

    let mut p = FullParams::new(SamplingStrategy::Greedy { best_of: 1 });
    p.set_n_threads(threads);
    p.set_language(Some("fr"));
    p.set_translate(false);
    p.set_print_progress(false);
    p.set_print_realtime(false);
    p.set_print_special(false);
    p.set_print_timestamps(false);
    if mots {
        p.set_token_timestamps(true);
    }
    let dernier = std::sync::atomic::AtomicI32::new(-1);
    p.set_progress_callback_safe(move |pct: i32| {
        if pct / 10 != dernier.swap(pct / 10, std::sync::atomic::Ordering::Relaxed) {
            eprintln!("progression {pct} %");
        }
    });

    let t1 = Instant::now();
    state.full(p, &pcm).expect("transcription");
    let transcription_s = t1.elapsed().as_secs_f64();

    let mut segments = Vec::new();
    for seg in state.as_iter() {
        let mut ms: Vec<Mot> = Vec::new();
        if mots {
            for k in 0..seg.n_tokens() {
                let Some(tok) = seg.get_token(k) else { continue };
                let d = tok.token_data();
                let txt = tok.to_str_lossy().map(|s| s.to_string()).unwrap_or_default();
                if txt.starts_with("[_") || txt.starts_with("<|") || txt.is_empty() {
                    continue; // jetons spéciaux
                }
                let nouveau = txt.starts_with(' ') || ms.is_empty();
                let (a, b) = (d.t0 as f64 / 100.0, d.t1 as f64 / 100.0);
                if nouveau {
                    ms.push(Mot { texte: txt.trim_start().to_string(), debut_s: a, fin_s: b, proba: tok.token_probability() });
                } else if let Some(m) = ms.last_mut() {
                    m.texte.push_str(&txt);
                    m.fin_s = b;
                    m.proba = m.proba.min(tok.token_probability());
                }
            }
        }
        segments.push(Segment {
            debut_s: seg.start_timestamp() as f64 / 100.0,
            fin_s: seg.end_timestamp() as f64 / 100.0,
            texte: seg.to_str_lossy().map(|s| s.trim().to_string()).unwrap_or_default(),
            mots: ms,
        });
    }
    let out = Sortie {
        modele: args[2].clone(),
        threads,
        audio_s,
        chargement_s,
        transcription_s,
        rtf: transcription_s / audio_s,
        segments,
    };
    let json = serde_json::to_string_pretty(&out).unwrap();
    match sortie {
        Some(f) => std::fs::write(f, json).unwrap(),
        None => println!("{json}"),
    }
    eprintln!("audio {audio_s:.0}s · chargement {chargement_s:.1}s · transcription {transcription_s:.1}s · RTF {:.3}", transcription_s / audio_s);
}
