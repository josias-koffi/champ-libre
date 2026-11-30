import { useEffect, useState } from 'react'
import { invoke } from '@tauri-apps/api/core'

/** Ce que le projet peut ajouter à un export (commande `clips_lister`). */
export type PiecesExportables = { clips: string[]; image: boolean; carrousel: boolean }

const AUCUNE: PiecesExportables = { clips: [], image: false, carrousel: false }

/** Lit la réponse de `clips_lister` : l'objet actuel, ou la simple liste de clips d'avant. Tout le reste : rien. */
export function lirePieces(v: unknown): PiecesExportables {
  if (Array.isArray(v)) return { ...AUCUNE, clips: v.filter((c): c is string => typeof c === 'string') }
  if (v && typeof v === 'object' && Array.isArray((v as { clips?: unknown }).clips)) {
    const o = v as { clips: unknown[]; image?: unknown; carrousel?: unknown }
    return {
      clips: o.clips.filter((c): c is string => typeof c === 'string'),
      image: o.image === true,
      carrousel: o.carrousel === true,
    }
  }
  return AUCUNE
}

/** Les clips de `scenes/clips/`, l'image de `scenes/image/` et le carrousel de `scenes/carrousel/`, relus à chaque ouverture de la boîte d'export. */
export function usePiecesExportables(projet: string, actif: boolean): PiecesExportables {
  const [pieces, setPieces] = useState<PiecesExportables>(AUCUNE)
  useEffect(() => {
    if (!actif) return
    let annule = false
    Promise.resolve(invoke<unknown>('clips_lister', { projet }))
      .then((p) => !annule && setPieces(lirePieces(p)))
      .catch(() => !annule && setPieces(AUCUNE))
    return () => {
      annule = true
    }
  }, [projet, actif])
  return pieces
}

/** Les clips de `scenes/clips/`, relus à chaque ouverture de la boîte d'export. */
export function useClips(projet: string, actif: boolean): string[] {
  return usePiecesExportables(projet, actif).clips
}
