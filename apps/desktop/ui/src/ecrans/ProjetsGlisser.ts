import { useRef, useState, type DragEvent } from 'react'
import { estDans, parentDe } from './ProjetsUtils'

export type EtatDepot = 'ok' | 'refus' | null

/**
 * Glisser-déposer HTML5 d'un dossier ou d'un projet sur un dossier.
 * Refus visuel sur soi-même et sur ses propres sous-dossiers ; déposer dans son dossier actuel ne fait rien.
 */
export function useGlisser(deplacer: (source: string, cible: string) => void) {
  const source = useRef<string | null>(null)
  const [enCours, setEnCours] = useState<string | null>(null)
  const [survol, setSurvol] = useState<{ cible: string; ok: boolean } | null>(null)

  function verdict(cible: string): 'ok' | 'refus' | 'rien' {
    const s = source.current
    if (s === null) return 'rien'
    if (estDans(cible, s)) return 'refus'
    if (parentDe(s) === cible) return 'rien'
    return 'ok'
  }

  function fin() {
    source.current = null
    setEnCours(null)
    setSurvol(null)
  }

  return {
    /** Le chemin en cours de glissement. */
    enCours,
    etat(cible: string): EtatDepot {
      return survol && survol.cible === cible ? (survol.ok ? 'ok' : 'refus') : null
    },
    propsSource(chemin: string) {
      return {
        draggable: true,
        onDragStart: (e: DragEvent) => {
          e.stopPropagation()
          source.current = chemin
          setEnCours(chemin)
          if (e.dataTransfer) {
            e.dataTransfer.setData('text/plain', chemin)
            e.dataTransfer.effectAllowed = 'move'
          }
        },
        onDragEnd: fin,
      }
    },
    propsCible(cible: string) {
      return {
        onDragOver: (e: DragEvent) => {
          const v = verdict(cible)
          if (v === 'rien') return
          if (v === 'ok') {
            e.preventDefault()
            if (e.dataTransfer) e.dataTransfer.dropEffect = 'move'
          }
          setSurvol((p) => (p && p.cible === cible && p.ok === (v === 'ok') ? p : { cible, ok: v === 'ok' }))
        },
        onDragLeave: (e: DragEvent) => {
          if (!(e.relatedTarget instanceof Node && e.currentTarget.contains(e.relatedTarget))) {
            setSurvol((p) => (p && p.cible === cible ? null : p))
          }
        },
        onDrop: (e: DragEvent) => {
          const v = verdict(cible)
          const s = source.current
          if (v === 'ok' && s !== null) {
            e.preventDefault()
            e.stopPropagation()
            fin()
            deplacer(s, cible)
          } else {
            fin()
          }
        },
      }
    },
  }
}
