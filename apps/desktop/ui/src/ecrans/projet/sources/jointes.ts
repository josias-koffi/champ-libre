import type { EtatSource } from '../../../types/EtatSource'
import { nomDe } from './avancement'

/** Un fichier choisi par la personne, en attente d'être envoyé avec son message. */
export type Jointe = {
  id: string
  /** Nom du fichier tel que choisi. */
  nom: string
  /** `sources/.nom.partiel` : la source pendant la copie. */
  provisoire: string
  /** Les sources qui existaient avant l'import (pour reconnaître la nouvelle). */
  avant: string[]
  /** Le provisoire a déjà été vu dans l'état des sources. */
  vu: boolean
  /** `sources/<nom>` une fois copié ; `null` pendant la copie. */
  chemin: string | null
}

export type JointeVue = {
  id: string
  nom: string
  /** Ce qu'il faut annuler pendant la copie, ou le fichier une fois prêt. */
  chemin: string
  etat: 'copie' | 'prete' | 'erreur'
  /** Durée en secondes, quand la source a été sondée. */
  duree: number | null
  message: string | null
}

export function nomDuFichier(chemin: string): string {
  return chemin.split(/[\\/]/).filter(Boolean).pop() ?? chemin
}

export function nouvelleJointe(id: string, cheminChoisi: string, sources: EtatSource[]): Jointe {
  const nom = nomDuFichier(cheminChoisi)
  return {
    id,
    nom,
    provisoire: `sources/.${nom}.partiel`,
    avant: sources.map((s) => s.chemin),
    vu: false,
    chemin: null,
  }
}

function echapper(t: string): string {
  return t.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')
}

/** `sources/clip.mp4` ou, si le nom était pris, `sources/clip (2).mp4`. */
function ressemble(chemin: string, nom: string): boolean {
  if (chemin === `sources/${nom}`) return true
  const point = nom.lastIndexOf('.')
  const radical = point > 0 ? nom.slice(0, point) : nom
  const extension = point > 0 ? nom.slice(point) : ''
  return new RegExp(`^sources/${echapper(radical)} \\(\\d+\\)${echapper(extension)}$`).test(chemin)
}

/**
 * Suit les copies : quand le fichier provisoire disparaît, trouve le fichier final dans les sources.
 * Une copie annulée ailleurs (la barre d'avancement) fait disparaître la puce.
 */
export function resoudre(jointes: Jointe[], sources: EtatSource[]): Jointe[] {
  const chemins = sources.map((s) => s.chemin)
  const presents = new Set(chemins)
  const pris = new Set(jointes.flatMap((j) => (j.chemin ? [j.chemin] : [])))
  const sortie: Jointe[] = []
  for (const j of jointes) {
    if (j.chemin) {
      sortie.push(j)
      continue
    }
    if (presents.has(j.provisoire)) {
      sortie.push(j.vu ? j : { ...j, vu: true })
      continue
    }
    const neuf = chemins.find((c) => !j.avant.includes(c) && !pris.has(c) && ressemble(c, j.nom))
    // Un fichier identique déjà présent n'est pas recopié : on le reconnaît par son nom.
    const identique = j.vu && presents.has(`sources/${j.nom}`) ? `sources/${j.nom}` : null
    const choisi = neuf ?? identique
    if (choisi) {
      pris.add(choisi)
      sortie.push({ ...j, vu: true, chemin: choisi })
    } else if (!j.vu) {
      sortie.push(j) // pas encore arrivée dans l'état des sources
    }
    // Vu puis disparu sans fichier : copie annulée, la puce s'en va.
  }
  const inchange = sortie.length === jointes.length && sortie.every((j, i) => j === jointes[i])
  return inchange ? jointes : sortie
}

export function vueDe(j: Jointe, sources: EtatSource[]): JointeVue {
  const base = { id: j.id, nom: j.nom }
  if (!j.chemin) {
    const s = sources.find((x) => x.chemin === j.provisoire)
    if (s?.import.etat === 'erreur') {
      return { ...base, chemin: j.provisoire, etat: 'erreur', duree: null, message: s.import.message }
    }
    return { ...base, chemin: j.provisoire, etat: 'copie', duree: null, message: null }
  }
  const s = sources.find((x) => x.chemin === j.chemin)
  return { ...base, chemin: j.chemin, etat: 'prete', duree: s?.infos?.duree ?? null, message: null }
}

export { nomDe }
