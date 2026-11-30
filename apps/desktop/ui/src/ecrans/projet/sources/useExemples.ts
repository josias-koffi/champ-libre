import { useEffect, useState } from 'react'

export const EXEMPLES = [
  'Résume cette formation en 3 minutes',
  'Sous-titre la vidéo',
  'Découpe-la en clips 9:16',
  'Recadre sur la personne',
]

export const PAUSE_EXEMPLES_MS = 4000

function mouvementReduit(): boolean {
  try {
    return typeof window.matchMedia === 'function' && window.matchMedia('(prefers-reduced-motion: reduce)').matches
  } catch {
    return false
  }
}

/**
 * Texte du champ de saisie : les exemples défilent toutes les 4 s tant que `actif`.
 * Immobile (premier exemple remplacé par `parDefaut`) si le mouvement est réduit ou si `actif` est faux.
 */
export function useExemples(actif: boolean, parDefaut: string): string {
  const [i, setI] = useState(0)
  const anime = actif && !mouvementReduit()

  useEffect(() => {
    if (!anime) return
    const t = setInterval(() => setI((n) => (n + 1) % EXEMPLES.length), PAUSE_EXEMPLES_MS)
    return () => clearInterval(t)
  }, [anime])

  return anime ? EXEMPLES[i] : parDefaut
}
