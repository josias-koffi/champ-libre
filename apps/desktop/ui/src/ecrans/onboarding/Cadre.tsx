import type { ReactNode } from 'react'
import { invoke } from '@tauri-apps/api/core'
import styles from './Onboarding.module.css'

type Props = {
  /** Numéro de l'étape, de 1 à 4. */
  etape: number
  /** Précision après « n sur 4 », par ex. « facultatif ». */
  precision?: string
  titre: string
  /** Phrase sous le titre. */
  phrase: string
  /** Largeur maximale du cadre, en pixels. */
  largeur: number
  /** Cadre en carte (étapes 2 et 3) ou à même le fond (étape 4). */
  carte?: boolean
  grandTitre?: boolean
  onRetour: () => void
  children: ReactNode
}

/** Le cadre commun des étapes 2 à 4 : « ← Retour », « n sur 4 », titre et phrase. */
export function Cadre({ etape, precision, titre, phrase, largeur, carte = true, grandTitre, onRetour, children }: Props) {
  const id = `titre-etape-${etape}`
  return (
    <main className={styles.page}>
      <div className={styles.ambiance} aria-hidden="true" />
      <section
        aria-labelledby={id}
        className={`${styles.cadre} ${carte ? styles.carte : ''}`}
        style={{ maxWidth: largeur }}
      >
        <div className={styles.entete}>
          <button type="button" className={styles.retour} onClick={onRetour}>
            ← Retour
          </button>
          <span>{precision ? `${etape} sur 4 · ${precision}` : `${etape} sur 4`}</span>
        </div>
        <div className={styles.titres}>
          <h1 id={id} className={grandTitre ? styles.grandTitre : styles.titre}>
            {titre}
          </h1>
          <p className={styles.phrase}>{phrase}</p>
        </div>
        {children}
      </section>
    </main>
  )
}

/** Ouvre une adresse dans le navigateur de la personne (plugin opener du cœur). */
export async function ouvrirAdresse(url: string): Promise<void> {
  await invoke('plugin:opener|open_url', { url })
}
