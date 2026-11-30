import { useState } from 'react'
import { invoke } from '@tauri-apps/api/core'
import { open } from '@tauri-apps/plugin-dialog'
import { Bouton } from '../composants/Bouton'
import { Icone } from '../composants/Icone'
import { Logo } from '../composants/Logo'
import styles from './Bienvenue.module.css'

type Props = {
  /** Dossier de travail proposé (Documents/Champ Libre). */
  propose: string
  /** Message du cœur (réglages illisibles, ancien dossier disparu). */
  avertissement?: string | null
  /** Appelé avec le chemin retenu une fois le dossier prêt. */
  onTermine: (chemin: string) => void
  /** Premier lancement : cet écran est la première étape de l'onboarding (« 1 sur 4 »). */
  onboarding?: boolean
}

export default function Bienvenue({ propose, avertissement, onTermine, onboarding }: Props) {
  const [chemin, setChemin] = useState(propose)
  const [erreur, setErreur] = useState<string | null>(null)
  const [enCours, setEnCours] = useState(false)

  async function changer() {
    try {
      const choisi = await open({ directory: true, multiple: false, defaultPath: chemin })
      if (typeof choisi === 'string' && choisi) {
        setChemin(choisi)
        setErreur(null)
      }
    } catch (e) {
      setErreur(String(e))
    }
  }

  async function commencer() {
    setEnCours(true)
    setErreur(null)
    try {
      const retenu = await invoke<string>('dossier_travail_choisir', { chemin })
      onTermine(retenu)
    } catch (e) {
      setErreur(String(e))
      setEnCours(false)
    }
  }

  return (
    <main className={styles.page}>
      <div className={styles.ambiance} aria-hidden="true" />
      <div className={styles.coins} aria-hidden="true">
        <span className={`${styles.coin} ${styles.hg}`} />
        <span className={`${styles.coin} ${styles.hd}`} />
        <span className={`${styles.coin} ${styles.bd}`} />
        <span className={`${styles.coin} ${styles.bg}`} />
      </div>

      <div className={styles.contenu}>
        <Logo />
        <h1 className={styles.titre}>Champ libre.</h1>
        <p className={styles.phrase}>
          Dis ce que tu veux voir. L’agent monte, propose, et c’est toi qui décides.
        </p>
        <div className={styles.action}>
          <Bouton
            variante="principal"
            className={styles.commencer}
            onClick={commencer}
            disabled={enCours}
          >
            Commencer
            <Icone nom="fleche" taille={18} epaisseur={2} />
          </Bouton>
          <p className={styles.dossier}>
            Tes projets seront rangés dans
            <br />
            <span className={styles.chemin}>{chemin}</span> ·{' '}
            <button type="button" className={styles.changer} onClick={changer} disabled={enCours}>
              changer
            </button>
          </p>
        </div>
        {avertissement && (
          <p role="status" className={styles.avertissement}>
            {avertissement}
          </p>
        )}
        {erreur && (
          <p role="alert" className={styles.erreur}>
            {erreur}
          </p>
        )}
      </div>

      <p className={styles.pied}>{onboarding ? '1 sur 4 · pas de compte à créer' : 'Pas de compte à créer'}</p>
    </main>
  )
}
