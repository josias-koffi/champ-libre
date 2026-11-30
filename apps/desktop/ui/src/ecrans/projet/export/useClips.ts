import { useEffect, useState } from 'react'
import { invoke } from '@tauri-apps/api/core'

/** Les clips de `scenes/clips/`, relus à chaque ouverture de la boîte d'export. */
export function useClips(projet: string, actif: boolean): string[] {
  const [clips, setClips] = useState<string[]>([])
  useEffect(() => {
    if (!actif) return
    let annule = false
    Promise.resolve(invoke<string[]>('clips_lister', { projet }))
      .then((c) => !annule && setClips(Array.isArray(c) ? c : []))
      .catch(() => !annule && setClips([]))
    return () => {
      annule = true
    }
  }, [projet, actif])
  return clips
}
