import { useEffect, useId, useRef, type ReactNode } from 'react'
import { createPortal } from 'react-dom'
import styles from './Modale.module.css'

type Props = {
  titre: string
  onFermer: () => void
  children: ReactNode
}

const FOCALISABLES =
  'button:not([disabled]), [href], input:not([disabled]), select:not([disabled]), textarea:not([disabled]), [tabindex]:not([tabindex="-1"])'

/**
 * Boîte de dialogue modale accessible : focus piégé, Échap ferme, le focus revient où il était.
 * Le premier élément marqué `data-autofocus` reçoit le focus à l'ouverture.
 */
export function Modale({ titre, onFermer, children }: Props) {
  const idTitre = useId()
  const boite = useRef<HTMLDivElement>(null)
  const fermer = useRef(onFermer)
  fermer.current = onFermer

  useEffect(() => {
    const precedent = document.activeElement as HTMLElement | null
    const boiteEl = boite.current!
    const premier = boiteEl.querySelector<HTMLElement>('[data-autofocus]') ?? boiteEl.querySelector<HTMLElement>(FOCALISABLES)
    ;(premier ?? boiteEl).focus()
    return () => precedent?.focus?.()
  }, [])

  function surTouche(e: React.KeyboardEvent) {
    if (e.key === 'Escape') {
      e.stopPropagation()
      e.preventDefault()
      fermer.current()
      return
    }
    if (e.key !== 'Tab') return
    const liste = Array.from(boite.current!.querySelectorAll<HTMLElement>(FOCALISABLES))
    if (liste.length === 0) {
      e.preventDefault()
      return
    }
    const premier = liste[0]
    const dernier = liste[liste.length - 1]
    const actif = document.activeElement
    if (e.shiftKey && (actif === premier || actif === boite.current)) {
      e.preventDefault()
      dernier.focus()
    } else if (!e.shiftKey && actif === dernier) {
      e.preventDefault()
      premier.focus()
    }
  }

  return createPortal(
    <div
      className={styles.voile}
      onMouseDown={(e) => {
        if (e.target === e.currentTarget) fermer.current()
      }}
    >
      <div
        ref={boite}
        role="dialog"
        aria-modal="true"
        aria-labelledby={idTitre}
        tabIndex={-1}
        className={styles.boite}
        onKeyDown={surTouche}
      >
        <h2 id={idTitre} className={styles.titre}>
          {titre}
        </h2>
        {children}
      </div>
    </div>,
    document.body,
  )
}
