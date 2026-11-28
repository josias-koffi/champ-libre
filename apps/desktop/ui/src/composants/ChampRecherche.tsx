import { useId, type InputHTMLAttributes } from 'react'
import styles from './ChampRecherche.module.css'

type Props = Omit<InputHTMLAttributes<HTMLInputElement>, 'type' | 'id'> & {
  /** Libellé lu par les lecteurs d'écran (masqué à l'écran). */
  libelle: string
}

export function ChampRecherche({ libelle, className, ...reste }: Props) {
  const id = useId()
  return (
    <div className={[styles.conteneur, className].filter(Boolean).join(' ')}>
      <label htmlFor={id} className={styles.libelle}>
        {libelle}
      </label>
      <input id={id} type="search" className={styles.champ} {...reste} />
    </div>
  )
}
