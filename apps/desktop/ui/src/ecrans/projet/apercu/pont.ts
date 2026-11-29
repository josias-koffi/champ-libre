/**
 * Pont entre la fenêtre de l'app et la page hôte de l'aperçu (`src-tauri/apercu/hote.html`).
 *
 * La page hôte est servie par le serveur local de l'aperçu, à la même origine que le lecteur et la
 * composition ; la fenêtre l'affiche dans une `<iframe>` et lui parle par `postMessage`. Chaque message
 * est un objet `{ champ: 'hote', type, … }`. Des deux côtés, on vérifie la fenêtre émettrice **et** son
 * origine : la page hôte n'obéit qu'à la fenêtre parente d'origine `parent` (paramètre d'URL) ; la
 * fenêtre n'écoute que l'iframe, depuis l'origine de la page hôte.
 *
 * Commandes (fenêtre → hôte) : `lire`, `pause`, `aller { t }`, `recharger { t? }`.
 * Retours (hôte → fenêtre) : `hote` (page chargée), `pret { duree }`, `temps { t }`, `duree { duree }`,
 * `lecture { enCours }`, `fin`, `erreur { message }`.
 */

export type CommandeHote =
  | { type: 'lire' }
  | { type: 'pause' }
  | { type: 'aller'; t: number }
  | { type: 'recharger'; t?: number }

export type MessageHote =
  | { type: 'hote' }
  | { type: 'pret'; duree: number }
  | { type: 'temps'; t: number }
  | { type: 'duree'; duree: number }
  | { type: 'lecture'; enCours: boolean }
  | { type: 'fin' }
  | { type: 'erreur'; message: string }

/** URL de la page hôte pour une composition ; `reprise` : seconde où reprendre. */
export function urlHote(hote: string, composition: string, origineFenetre: string, reprise = 0): string {
  const u = new URL(hote)
  u.searchParams.set('composition', composition)
  u.searchParams.set('parent', origineFenetre)
  if (reprise > 0) u.searchParams.set('t', reprise.toFixed(3))
  return u.toString()
}

export function origineDe(url: string): string {
  return new URL(url).origin
}

const nombre = (v: unknown): v is number => typeof v === 'number' && Number.isFinite(v)

/**
 * Le message de l'hôte, ou `null` s'il ne vient pas de la bonne fenêtre, de la bonne origine, ou s'il est mal formé.
 */
export function lireMessage(
  e: { origin: string; source: unknown; data: unknown },
  fenetreHote: Window | null,
  origineAttendue: string,
): MessageHote | null {
  if (!fenetreHote || e.source !== fenetreHote || e.origin !== origineAttendue) return null
  const m = e.data as Record<string, unknown> | null
  if (!m || typeof m !== 'object' || m.champ !== 'hote') return null
  switch (m.type) {
    case 'hote':
    case 'fin':
      return { type: m.type }
    case 'pret':
    case 'duree':
      return nombre(m.duree) ? { type: m.type, duree: m.duree } : null
    case 'temps':
      return nombre(m.t) ? { type: 'temps', t: m.t } : null
    case 'lecture':
      return typeof m.enCours === 'boolean' ? { type: 'lecture', enCours: m.enCours } : null
    case 'erreur':
      return typeof m.message === 'string' ? { type: 'erreur', message: m.message } : null
    default:
      return null
  }
}

/** Envoie une commande à la page hôte, à l'origine précise de celle-ci. Sans effet si la fenêtre manque. */
export function envoyerCommande(fenetreHote: Window | null, origineHote: string, commande: CommandeHote): void {
  fenetreHote?.postMessage({ champ: 'hote', ...commande }, origineHote)
}
