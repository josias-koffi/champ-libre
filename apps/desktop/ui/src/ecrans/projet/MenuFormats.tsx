import { useEffect, useId, useRef, useState, type KeyboardEvent } from 'react'
import type { Format } from '../../types'
import styles from './MenuFormats.module.css'

/** Les quatre formats, dans l'ordre d'affichage, avec leurs usages. */
export const FORMATS_PROPOSES: { valeur: Format; usage: string }[] = [
  { valeur: '16:9', usage: 'Site, présentation' },
  { valeur: '9:16', usage: 'Reels, TikTok, Stories' },
  { valeur: '1:1', usage: 'LinkedIn, Instagram' },
  { valeur: '4:5', usage: 'Instagram, Facebook' },
]

type Props = {
  /** Formats du projet, le premier est le format principal. */
  declares: Format[]
  /** La nouvelle liste des formats du projet. */
  onChanger: (formats: Format[]) => void
}

/** Puce « + » : menu à cocher pour ajouter des formats au projet ou en retirer. */
export function MenuFormats({ declares, onChanger }: Props) {
  const [ouvert, setOuvert] = useState(false)
  const id = useId()
  const racine = useRef<HTMLDivElement>(null)
  const bouton = useRef<HTMLButtonElement>(null)
  const items = useRef<(HTMLButtonElement | null)[]>([])
  const principal = declares[0]

  useEffect(() => {
    if (ouvert) items.current[0]?.focus()
  }, [ouvert])

  useEffect(() => {
    if (!ouvert) return
    const surClic = (e: MouseEvent) => {
      if (!racine.current?.contains(e.target as Node)) setOuvert(false)
    }
    document.addEventListener('mousedown', surClic)
    return () => document.removeEventListener('mousedown', surClic)
  }, [ouvert])

  function fermer(rendreFocus: boolean) {
    setOuvert(false)
    if (rendreFocus) bouton.current?.focus()
  }

  function surTouche(e: KeyboardEvent<HTMLDivElement>) {
    const n = FORMATS_PROPOSES.length
    const actuel = items.current.findIndex((el) => el === document.activeElement)
    let cible: number | null = null
    if (e.key === 'Escape') {
      e.preventDefault()
      e.stopPropagation()
      fermer(true)
      return
    }
    if (e.key === 'Tab') {
      setOuvert(false)
      return
    }
    if (e.key === 'ArrowDown') cible = (actuel + 1) % n
    else if (e.key === 'ArrowUp') cible = (actuel - 1 + n) % n
    else if (e.key === 'Home') cible = 0
    else if (e.key === 'End') cible = n - 1
    if (cible !== null) {
      e.preventDefault()
      items.current[cible]?.focus()
    }
  }

  function basculer(f: Format) {
    if (f === principal) return
    onChanger(declares.includes(f) ? declares.filter((d) => d !== f) : [...declares, f])
  }

  return (
    <div ref={racine} className={styles.racine}>
      <button
        ref={bouton}
        type="button"
        className={styles.bouton}
        aria-haspopup="menu"
        aria-expanded={ouvert}
        aria-controls={ouvert ? `${id}-menu` : undefined}
        aria-label="Ajouter un format"
        onClick={() => setOuvert((o) => !o)}
        onKeyDown={(e) => {
          if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
            e.preventDefault()
            setOuvert(true)
          }
        }}
      >
        <span aria-hidden="true">+</span>
      </button>
      {ouvert && (
        <div id={`${id}-menu`} role="menu" aria-label="Formats du projet" className={styles.panneau} onKeyDown={surTouche}>
          {FORMATS_PROPOSES.map((f, i) => {
            const coche = declares.includes(f.valeur)
            const verrou = f.valeur === principal
            return (
              <button
                key={f.valeur}
                ref={(el) => {
                  items.current[i] = el
                }}
                type="button"
                role="menuitemcheckbox"
                aria-checked={coche}
                aria-disabled={verrou || undefined}
                aria-labelledby={`${id}-${i}-l`}
                aria-describedby={`${id}-${i}-d`}
                tabIndex={-1}
                className={styles.item}
                onClick={() => basculer(f.valeur)}
              >
                <span aria-hidden="true" className={styles.coche}>
                  {coche ? '✓' : ''}
                </span>
                <span className={styles.texte}>
                  <span id={`${id}-${i}-l`} className={styles.libelle}>
                    {f.valeur}
                  </span>
                  <span id={`${id}-${i}-d`} className={styles.explication}>
                    {verrou ? 'Format principal' : f.usage}
                  </span>
                </span>
              </button>
            )
          })}
        </div>
      )}
    </div>
  )
}
