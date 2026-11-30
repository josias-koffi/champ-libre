import { useState, type FormEvent } from 'react'
import { invoke } from '@tauri-apps/api/core'
import { Bouton } from '../composants/Bouton'
import { Modale } from '../composants/Modale'
import type { Depart } from '../types'
import styles from '../composants/Modale.module.css'

type Props = {
  /** Dossier où le projet sera créé (chemin relatif, `""` = racine). */
  parent: string
  /** Point de départ choisi, noté dans `projet.json` ; absent pour un projet vide. */
  depart?: Depart
  /** Nom proposé d'avance. */
  nomInitial?: string
  onFermer: () => void
  onCree: (chemin: string) => void
}

/** « Nouveau projet » : demande un nom, crée le projet dans le dossier, puis l'ouvre. */
export function ProjetsNouveau({ parent, depart, nomInitial = '', onFermer, onCree }: Props) {
  const [nom, setNom] = useState(nomInitial)
  const [erreur, setErreur] = useState<string | null>(null)
  const [enCours, setEnCours] = useState(false)

  async function valider(e: FormEvent) {
    e.preventDefault()
    if (enCours) return
    setEnCours(true)
    setErreur(null)
    try {
      const chemin = await invoke<string>('projet_creer', depart ? { parent, nom: nom.trim(), depart } : { parent, nom: nom.trim() })
      onCree(chemin)
    } catch (err) {
      setErreur(String(err))
      setEnCours(false)
    }
  }

  return (
    <Modale titre="Nouveau projet" onFermer={onFermer}>
      <form onSubmit={valider} className={styles.etiquette} style={{ gap: 16 }}>
        <label className={styles.etiquette}>
          Nom du projet
          <input
            data-autofocus
            className={styles.champ}
            value={nom}
            onChange={(e) => setNom(e.target.value)}
            placeholder="Ex. Campagne printemps"
          />
        </label>
        {erreur && (
          <p role="alert" className={styles.erreur}>
            {erreur}
          </p>
        )}
        <div className={styles.actions}>
          <Bouton variante="discret" onClick={onFermer}>
            Annuler
          </Bouton>
          <Bouton variante="principal" type="submit" disabled={nom.trim() === '' || enCours}>
            Créer le projet
          </Bouton>
        </div>
      </form>
    </Modale>
  )
}
