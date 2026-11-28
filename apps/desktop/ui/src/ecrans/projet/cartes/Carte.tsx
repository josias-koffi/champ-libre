import type { ReactNode } from 'react'
import styles from './Carte.module.css'

export type EtatCarte = 'en_attente' | 'repondue' | 'expiree'

/** Mise en page commune : en-tête discret, fond de carte, grisé quand la demande a expiré. */
export function Carte({
  enTete,
  etat,
  etiquette,
  children,
}: {
  enTete: string
  etat: EtatCarte
  etiquette: string
  children: ReactNode
}) {
  const classes = [styles.carte, etat === 'repondue' && styles.repliee, etat === 'expiree' && styles.expiree]
    .filter(Boolean)
    .join(' ')
  return (
    <section className={classes} aria-label={etiquette}>
      <h4 className={styles.enTete}>{enTete}</h4>
      {children}
    </section>
  )
}

/** Durée en secondes au format m:ss. */
export function formaterDuree(secondes: number): string {
  const s = Math.max(0, Math.round(secondes))
  return `${Math.floor(s / 60)}:${String(s % 60).padStart(2, '0')}`
}
