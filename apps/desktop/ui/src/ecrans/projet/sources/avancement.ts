import type { Etape } from '../../../types/Etape'
import type { EtatSource } from '../../../types/EtatSource'

export type Avancement = {
  chemin: string
  nom: string
  /** « Copie… 42 % », ou la phrase du moteur. */
  libelle: string
  /** Entre 0 et 1, `null` si on ne sait pas. */
  fraction: number | null
}

export type Resume = {
  /** La source en cours (la première), avec le nombre des autres derrière. */
  courante: Avancement | null
  autres: number
  /** Sources en échec ou annulées. */
  erreurs: { chemin: string; nom: string; message: string }[]
}

export function nomDe(chemin: string): string {
  return chemin.split('/').filter(Boolean).pop() ?? chemin
}

const pourcent = (f: number) => `${Math.round(Math.min(1, Math.max(0, f)) * 100)} %`

const enCours = (e: Etape): e is Extract<Etape, { etat: 'en_cours' }> => e.etat === 'en_cours'
const enAttente = (e: Etape) => e.etat === 'attente'

/** Sans erreur et avec encore quelque chose à faire. */
export function estActive(s: EtatSource): boolean {
  if (erreurDe(s)) return false
  return [s.import, s.proxy, s.transcription].some((e) => enCours(e) || enAttente(e))
}

export function erreurDe(s: EtatSource): string | null {
  for (const e of [s.import, s.proxy, s.transcription]) {
    if (e.etat === 'erreur') return e.message
  }
  return null
}

function avancementDe(s: EtatSource): Avancement {
  const base = { chemin: s.chemin, nom: nomDe(s.chemin) }
  if (enCours(s.import)) return { ...base, libelle: `Copie… ${pourcent(s.import.fraction)}`, fraction: s.import.fraction }
  if (enCours(s.transcription)) {
    const f = s.transcription.fraction
    return { ...base, libelle: s.detail ?? `Transcription… ${pourcent(f)}`, fraction: s.detail ? null : f }
  }
  if (enCours(s.proxy)) {
    return { ...base, libelle: `Copie légère pour l’aperçu… ${pourcent(s.proxy.fraction)}`, fraction: s.proxy.fraction }
  }
  if (s.detail) return { ...base, libelle: s.detail, fraction: null }
  return { ...base, libelle: 'En attente…', fraction: null }
}

export function resumer(sources: EtatSource[]): Resume {
  const actives = sources.filter(estActive)
  const erreurs = sources.flatMap((s) => {
    const message = erreurDe(s)
    return message ? [{ chemin: s.chemin, nom: nomDe(s.chemin), message }] : []
  })
  return {
    courante: actives[0] ? avancementDe(actives[0]) : null,
    autres: Math.max(0, actives.length - 1),
    erreurs,
  }
}

/** « 1:12:04 » ou « 3:05 ». */
export function dureeLisible(secondes: number): string {
  const total = Math.max(0, Math.round(secondes))
  const h = Math.floor(total / 3600)
  const m = Math.floor((total % 3600) / 60)
  const s = total % 60
  const deux = (n: number) => String(n).padStart(2, '0')
  return h > 0 ? `${h}:${deux(m)}:${deux(s)}` : `${m}:${deux(s)}`
}
