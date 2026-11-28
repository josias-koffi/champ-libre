import { useEffect, useRef } from 'react'
import styles from './ChampNom.module.css'

type Props = {
  valeurInitiale: string
  libelle: string
  onValider: (nom: string) => void
  onAnnuler: () => void
}

/** Saisie d'un nom en place : Entrée valide, Échap (ou quitter le champ) annule. */
export function ChampNom({ valeurInitiale, libelle, onValider, onAnnuler }: Props) {
  const champ = useRef<HTMLInputElement>(null)
  const termine = useRef(false)

  useEffect(() => {
    champ.current?.focus()
    champ.current?.select()
  }, [])

  function finir(valider: boolean) {
    if (termine.current) return
    termine.current = true
    if (valider) onValider(champ.current!.value.trim())
    else onAnnuler()
  }

  return (
    <input
      ref={champ}
      type="text"
      className={styles.champ}
      aria-label={libelle}
      defaultValue={valeurInitiale}
      onClick={(e) => e.stopPropagation()}
      onDoubleClick={(e) => e.stopPropagation()}
      onBlur={() => finir(false)}
      onKeyDown={(e) => {
        e.stopPropagation()
        if (e.key === 'Enter') {
          e.preventDefault()
          finir(true)
          // Une erreur laisse la saisie ouverte : on redonne la main au champ.
          termine.current = false
        } else if (e.key === 'Escape') {
          e.preventDefault()
          finir(false)
        }
      }}
    />
  )
}
