// Appel d'un fournisseur de génération par le Vercel AI SDK (image, voix, vidéo).
//
// Lancé par le cœur : `node generer.mjs`, dossier courant = le dossier d'installation (là où sont
// `node_modules`). Le script est embarqué dans le binaire (`crates/champ-providers/src/sdk.rs`).
//
// Entrée : UNE requête JSON sur l'entrée standard, terminée par un saut de ligne. Le cœur laisse ensuite
// l'entrée ouverte : sa fermeture (ou SIGTERM) annule la génération, et protège d'un script orphelin si
// l'app se ferme.
//
//   { paquet: "fal" | "google" | "openrouter", modele, cle, adresse_base?, usage: "image"|"voix"|"video",
//     texte, duree_s?, format?, voix?, images: [chemins], nb_images?, options_fournisseur: {…},
//     destination (sans extension), delai_s?, intervalle_s? }
//
// Sortie : des lignes JSON sur la sortie standard.
//
//   {"type":"avancement","etape":"en_cours"|"telechargement","message"?}
//   {"type":"fin","fichier","extension","type_mime","cout_reel"?: dollars}
//   {"type":"erreur","genre":"cle_refusee"|"limite"|"contenu_refuse"|"reseau"|"delai"|"annulee"|"demande"|"autre","message"}
//
// La clé n'est jamais écrite : ni sur la sortie, ni dans un fichier, et les messages d'erreur en sont
// nettoyés. Le fichier est écrit en `<destination>.partiel` puis renommé.

import fs from "node:fs";
import path from "node:path";

// Aucun journal du SDK : la sortie standard ne porte que le protocole.
globalThis.AI_SDK_LOG_WARNINGS = false;
for (const n of ["log", "info", "warn", "debug"]) console[n] = () => {};

// Adresses officielles : tant qu'`adresse_base` en fait partie, on garde les adresses du SDK.
const OFFICIELLES = {
  fal: ["https://fal.run", "https://queue.fal.run"],
  google: ["https://generativelanguage.googleapis.com"],
  openrouter: ["https://openrouter.ai"],
};

const EXTENSIONS = {
  "image/png": "png",
  "image/jpeg": "jpg",
  "image/jpg": "jpg",
  "image/webp": "webp",
  "image/gif": "gif",
  "video/mp4": "mp4",
  "video/webm": "webm",
  "video/quicktime": "mov",
  "audio/wav": "wav",
  "audio/x-wav": "wav",
  "audio/wave": "wav",
  "audio/vnd.wave": "wav",
  "audio/mpeg": "mp3",
  "audio/mp3": "mp3",
  "audio/ogg": "ogg",
  "audio/flac": "flac",
  "audio/aac": "aac",
  "audio/mp4": "m4a",
  "audio/m4a": "m4a",
};
const PAR_DEFAUT = { image: "image/png", video: "video/mp4", voix: "audio/wav" };
const MIME_IMAGES = { png: "image/png", jpg: "image/jpeg", jpeg: "image/jpeg", webp: "image/webp", gif: "image/gif" };

let cle = "";
let termine = false;

function nettoyer(texte) {
  let t = String(texte ?? "");
  if (cle) t = t.split(cle).join("***");
  t = t.replace(/([?&](?:key|api_key|apikey)=)[^&\s"']+/gi, "$1***");
  t = t.replace(/(Bearer|Key)\s+[A-Za-z0-9._~+/=-]{12,}/g, "$1 ***");
  return t.length > 300 ? `${t.slice(0, 300)}…` : t;
}

function ecrire(objet, apres) {
  process.stdout.write(`${JSON.stringify(objet)}\n`, apres);
}

function avancer(etape, message) {
  if (termine) return;
  ecrire(message ? { type: "avancement", etape, message } : { type: "avancement", etape });
}

function finir(objet) {
  if (termine) return;
  termine = true;
  ecrire(objet, () => process.exit(0));
  // Si la sortie est bloquée, on ne reste pas pour autant.
  setTimeout(() => process.exit(0), 2000).unref();
}

function echec(genre, message) {
  finir({ type: "erreur", genre, message: nettoyer(message) });
}

// ---- Classement des erreurs ----

function causes(e) {
  const liste = [];
  for (let c = e; c && liste.length < 5; c = c.cause) liste.push(c);
  return liste;
}

function classer(e, motif) {
  if (motif === "delai") return ["delai", "délai dépassé"];
  if (motif === "annulee") return ["annulee", "génération annulée"];
  const chaine = causes(e);
  const api = chaine.find((c) => typeof c?.statusCode === "number");
  const message = chaine.map((c) => c?.message ?? "").join(" | ");
  const corps = typeof api?.responseBody === "string" ? api.responseBody : "";
  const tout = `${message} ${corps}`.toLowerCase();
  const statut = api?.statusCode;
  const contenu = /content[_ -]?policy|moderation|flagged|safety|blocked|prohibited/.test(tout);
  if ((statut === undefined || [400, 403, 422].includes(statut)) && contenu) return ["contenu_refuse", message];
  if (statut === 401 || statut === 403) return ["cle_refusee", message];
  if (statut === 400 && /api[ _]key/.test(tout)) return ["cle_refusee", message];
  if (statut === 402 || statut === 429) return ["limite", message];
  if (statut !== undefined) return ["autre", `${statut} : ${message}`];
  if (chaine.some((c) => c?.name === "AbortError" || c?.name === "TimeoutError")) {
    return ["annulee", "génération annulée"];
  }
  if (/timed out|timeout/.test(tout)) return ["delai", message];
  if (
    chaine.some((c) =>
      /NoImageGenerated|NoVideoGenerated|NoSpeechGenerated|NoContentGenerated|No (image|video|speech|audio|content)s? generated/i.test(
        `${c?.name ?? ""} ${c?.message ?? ""}`,
      ),
    )
  ) {
    return ["contenu_refuse", `le fournisseur n'a rien rendu (contenu refusé ?) : ${message}`];
  }
  const code = chaine.map((c) => c?.code).find(Boolean);
  if (
    /fetch failed|ECONN|ENOTFOUND|ETIMEDOUT|EAI_AGAIN|socket|network|UND_ERR|Cannot connect/i.test(`${tout} ${code ?? ""}`)
  ) {
    return ["reseau", message];
  }
  return ["autre", message];
}

// ---- Construction des modèles ----

function adresseSurchargee(req) {
  if (!req.adresse_base) return null;
  const base = req.adresse_base.replace(/\/+$/, "");
  return OFFICIELLES[req.paquet].includes(base) ? null : base;
}

/** `fetch` qui note le coût rendu par OpenRouter et, pour fal, redirige les adresses figées du SDK. */
function creerFetch(req, etat) {
  const surcharge = adresseSurchargee(req);
  return async (entree, options) => {
    let cible = entree;
    if (surcharge && req.paquet === "fal") {
      const url = typeof entree === "string" ? entree : entree instanceof URL ? entree.href : entree.url;
      for (const origine of OFFICIELLES.fal) {
        if (url.startsWith(`${origine}/`)) {
          cible = `${surcharge}${url.slice(origine.length)}`;
          break;
        }
      }
    }
    const reponse = await fetch(cible, options);
    if (req.paquet === "openrouter" && reponse.ok) {
      try {
        const j = await reponse.clone().json();
        if (typeof j?.usage?.cost === "number") etat.cout = (etat.cout ?? 0) + j.usage.cost;
      } catch {
        // Pas du JSON : rien à noter.
      }
    }
    return reponse;
  };
}

async function fournisseur(req, etat) {
  const fetchPerso = creerFetch(req, etat);
  const surcharge = adresseSurchargee(req);
  if (req.paquet === "fal") {
    const { createFal } = await import("@ai-sdk/fal");
    return createFal({ apiKey: req.cle, ...(surcharge ? { baseURL: surcharge } : {}), fetch: fetchPerso });
  }
  if (req.paquet === "google") {
    const { createGoogleGenerativeAI } = await import("@ai-sdk/google");
    return createGoogleGenerativeAI({
      apiKey: req.cle,
      ...(surcharge ? { baseURL: `${surcharge}/v1beta` } : {}),
      fetch: fetchPerso,
    });
  }
  if (req.paquet === "openrouter") {
    const { createOpenRouter } = await import("@openrouter/ai-sdk-provider");
    return createOpenRouter({
      apiKey: req.cle,
      baseURL: `${surcharge ?? OFFICIELLES.openrouter[0]}/api/v1`,
      fetch: fetchPerso,
    });
  }
  throw new DemandeInvalide(`paquet « ${req.paquet} » inconnu`);
}

class DemandeInvalide extends Error {}

function modeleDe(p, req) {
  const f = {
    image: () => (req.paquet === "fal" ? p.image : p.imageModel),
    voix: () => p.speech,
    video: () => (req.paquet === "fal" ? p.video : p.videoModel),
  }[req.usage];
  const construire = f?.();
  if (typeof construire !== "function") {
    throw new DemandeInvalide(`le paquet « ${req.paquet} » ne sait pas faire de ${req.usage}`);
  }
  return construire.call(p, req.modele);
}

function imagesDeReference(req) {
  return (req.images ?? []).map((chemin) => {
    const ext = path.extname(chemin).slice(1).toLowerCase();
    if (!MIME_IMAGES[ext]) throw new DemandeInvalide(`image de référence « ${chemin} » : format non pris en charge`);
    return new Uint8Array(fs.readFileSync(chemin));
  });
}

// ---- Génération ----

async function generer(req, signal, etat) {
  const p = await fournisseur(req, etat);
  const modele = modeleDe(p, req);
  const options = { [req.paquet]: req.options_fournisseur ?? {} };
  const images = imagesDeReference(req);
  const delaiMs = Math.max(1, Math.round((req.delai_s ?? 600) * 1000));
  const intervalleMs = Math.max(1, Math.round((req.intervalle_s ?? 5) * 1000));
  const commun = { model: modele, abortSignal: signal, maxRetries: 0, providerOptions: options };
  const debut = Date.now();
  avancer("en_cours");

  if (req.usage === "image") {
    const { generateImage } = await import("ai");
    const resultat = await generateImage({
      ...commun,
      prompt: images.length ? { text: req.texte, images } : req.texte,
      n: req.nb_images ?? 1,
      // Si les options nomment déjà le champ du format (ex. `aspect_ratio` chez fal), le SDK n'ajoute pas le sien.
      ...(req.format && !("aspect_ratio" in (req.options_fournisseur ?? {})) ? { aspectRatio: req.format } : {}),
    });
    const f = resultat.images[0];
    if (!f) throw new Error("NoImageGenerated : aucune image rendue");
    return { octets: f.uint8Array, mime: f.mediaType };
  }

  if (req.usage === "voix") {
    const { generateSpeech } = await import("ai");
    const resultat = await generateSpeech({
      ...commun,
      text: req.texte,
      ...(req.voix ? { voice: req.voix } : {}),
    });
    const a = resultat.audio;
    return { octets: a.uint8Array, mime: a.mediaType };
  }

  const ai = await import("ai");
  const generateVideo = ai.experimental_generateVideo;
  const resultat = await generateVideo({
    ...commun,
    prompt: images.length ? { text: req.texte, image: images[0] } : req.texte,
    ...(req.format ? { aspectRatio: req.format } : {}),
    ...(req.duree_s ? { duration: req.duree_s } : {}),
    poll: {
      intervalMs: intervalleMs,
      timeoutMs: delaiMs,
      delay: async (ms, { abortSignal } = {}) => {
        avancer("en_cours", `en attente du fournisseur (${Math.round((Date.now() - debut) / 1000)} s)`);
        await new Promise((resolve, reject) => {
          const t = setTimeout(resolve, ms);
          abortSignal?.addEventListener(
            "abort",
            () => {
              clearTimeout(t);
              reject(abortSignal.reason ?? new Error("annulée"));
            },
            { once: true },
          );
        });
      },
    },
    download: async (opts) => {
      avancer("telechargement");
      // Adresse de test (faux serveur local) : le téléchargement par défaut refuse les adresses locales.
      if (adresseSurchargee(req)) {
        const r = await fetch(opts.url, { signal: opts.abortSignal });
        if (!r.ok) throw new Error(`le téléchargement du fichier a répondu ${r.status}`);
        return { data: new Uint8Array(await r.arrayBuffer()), mediaType: r.headers.get("content-type") ?? undefined };
      }
      return ai.createDownload()(opts);
    },
  });
  const v = resultat.videos[0];
  if (!v) throw new Error("NoVideoGenerated : aucune vidéo rendue");
  return { octets: v.uint8Array, mime: v.mediaType };
}

function ecrireFichier(req, octets, mime) {
  avancer("telechargement");
  const type = String(mime ?? "").split(";")[0].trim().toLowerCase();
  const connu = EXTENSIONS[type];
  const mimeFinal = connu ? type : PAR_DEFAUT[req.usage];
  const extension = connu ?? EXTENSIONS[PAR_DEFAUT[req.usage]];
  const final = `${req.destination}.${extension}`;
  const partiel = `${req.destination}.partiel`;
  fs.mkdirSync(path.dirname(final), { recursive: true });
  try {
    fs.writeFileSync(partiel, octets);
    fs.renameSync(partiel, final);
  } catch (e) {
    fs.rmSync(partiel, { force: true });
    throw e;
  }
  return { fichier: final, extension, type_mime: mimeFinal };
}

// ---- Entrée : une requête, puis l'entrée ouverte sert de fil d'annulation ----

const controle = new AbortController();
let motif = null;

function interrompre(m) {
  if (termine || motif) return;
  motif = m;
  controle.abort(new Error(m));
  // Si le SDK ne réagit pas à l'annulation, on ne s'éternise pas.
  setTimeout(() => echec(m === "delai" ? "delai" : "annulee", m === "delai" ? "délai dépassé" : "génération annulée"), 1500).unref();
}

process.on("SIGTERM", () => interrompre("annulee"));
process.on("SIGINT", () => interrompre("annulee"));

let tampon = "";
let requeteRecue = false;

async function traiter(ligne) {
  let req;
  try {
    req = JSON.parse(ligne);
  } catch {
    return echec("demande", "requête illisible (JSON attendu)");
  }
  cle = String(req.cle ?? "");
  const etat = { cout: undefined };
  if (req.delai_s) {
    setTimeout(() => interrompre("delai"), Math.round(req.delai_s * 1000)).unref();
  }
  try {
    if (!req.paquet || !req.modele || !req.usage || !req.destination) {
      throw new DemandeInvalide("requête incomplète (paquet, modele, usage et destination sont obligatoires)");
    }
    const { octets, mime } = await generer(req, controle.signal, etat);
    const f = ecrireFichier(req, octets, mime);
    finir({ type: "fin", ...f, ...(etat.cout !== undefined ? { cout_reel: etat.cout } : {}) });
  } catch (e) {
    if (e instanceof DemandeInvalide) return echec("demande", e.message);
    const [genre, message] = classer(e, motif);
    echec(genre, message);
  }
}

process.stdin.setEncoding("utf8");
process.stdin.on("data", (morceau) => {
  if (requeteRecue) return;
  tampon += morceau;
  const i = tampon.indexOf("\n");
  if (i >= 0) {
    requeteRecue = true;
    traiter(tampon.slice(0, i));
  }
});
process.stdin.on("end", () => {
  if (!requeteRecue) {
    // L'entrée s'est fermée sans saut de ligne : la requête est ce qu'on a lu.
    if (tampon.trim()) {
      requeteRecue = true;
      traiter(tampon);
    } else {
      echec("demande", "aucune requête reçue");
    }
  } else {
    // Entrée fermée après la requête : le cœur annule (ou s'est arrêté).
    interrompre("annulee");
  }
});
process.stdin.on("error", () => interrompre("annulee"));
