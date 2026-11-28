import { useEffect, useId, useRef, useState, type KeyboardEvent } from 'react'
import type { Autonomie } from '../../types'
import styles from './MenuAutonomie.module.css'

/** Les trois niveaux, dans l'ordre d'affichage, avec l'explication de `docs/parcours.html`. */
export const NIVEAUX_AUTONOMIE: { valeur: Autonomie; libelle: string; explication: string }[] = [
  { valeur: 'demande_tout', libelle: 'Demande-moi tout', explication: 'Chaque choix passe par toi : plan, style, chaque génération.' },
  {
    valeur: 'propose_et_attends',
    libelle: 'Propose et attends',
    explication: 'Il agit seul sur les demandes simples et claires, demande pour les vrais choix et pour tout ce qui coûte.',
  },
  {
    valeur: 'fais_et_montre',
    libelle: 'Fais et montre-moi',
    explication: 'Il enchaîne jusqu’à l’essai, sous un plafond de dépense que tu fixes.',
  },
]

type Props = {
  valeur: Autonomie
  onChoisir: (autonomie: Autonomie) => void
}

/** Menu du niveau d'autonomie de l'agent : bouton, puis trois choix exclusifs. */
export function MenuAutonomie({ valeur, onChoisir }: Props) {
  const [ouvert, setOuvert] = useState(false)
  const id = useId()
  const racine = useRef<HTMLDivElement>(null)
  const bouton = useRef<HTMLButtonElement>(null)
  const items = useRef<(HTMLButtonElement | null)[]>([])
  const courant = NIVEAUX_AUTONOMIE.find((n) => n.valeur === valeur) ?? NIVEAUX_AUTONOMIE[1]

  // À l'ouverture, le focus va sur le choix en vigueur.
  useEffect(() => {
    if (!ouvert) return
    const i = NIVEAUX_AUTONOMIE.findIndex((n) => n.valeur === valeur)
    items.current[Math.max(i, 0)]?.focus()
    // Seulement à l'ouverture : un changement de valeur ne doit pas voler le focus.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [ouvert])

  // Un clic ailleurs ferme le menu.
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
    const n = NIVEAUX_AUTONOMIE.length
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

  function surToucheBouton(e: KeyboardEvent<HTMLButtonElement>) {
    if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
      e.preventDefault()
      setOuvert(true)
    }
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
        aria-label={`Autonomie de l’agent : ${courant.libelle}`}
        onClick={() => setOuvert((o) => !o)}
        onKeyDown={surToucheBouton}
      >
        {courant.libelle}
        <span aria-hidden="true" className={styles.chevron}>
          {'▾'}
        </span>
      </button>
      {ouvert && (
        <div id={`${id}-menu`} role="menu" aria-label="Autonomie de l’agent" className={styles.panneau} onKeyDown={surTouche}>
          {NIVEAUX_AUTONOMIE.map((n, i) => (
            <button
              key={n.valeur}
              ref={(el) => {
                items.current[i] = el
              }}
              type="button"
              role="menuitemradio"
              aria-checked={n.valeur === valeur}
              aria-labelledby={`${id}-${n.valeur}-l`}
              aria-describedby={`${id}-${n.valeur}-d`}
              tabIndex={-1}
              className={styles.item}
              onClick={() => {
                fermer(true)
                if (n.valeur !== valeur) onChoisir(n.valeur)
              }}
            >
              <span aria-hidden="true" className={styles.coche}>
                {n.valeur === valeur ? '●' : ''}
              </span>
              <span className={styles.texte}>
                <span id={`${id}-${n.valeur}-l`} className={styles.libelle}>
                  {n.libelle}
                </span>
                <span id={`${id}-${n.valeur}-d`} className={styles.explication}>
                  {n.explication}
                </span>
              </span>
            </button>
          ))}
        </div>
      )}
    </div>
  )
}
