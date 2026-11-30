import { useState, type FormEvent } from 'react'
import { invoke } from '@tauri-apps/api/core'
import { Bouton } from '../../composants/Bouton'
import { Modale } from '../../composants/Modale'
import styles from '../../composants/Modale.module.css'
import local from './Templates.module.css'

type Props = {
  /** Chemin relatif du projet à enregistrer. */
  projet: string
  nomProjet: string
  onFermer: () => void
  /** Ouvre l'écran Templates ; sans lui, le lien n'est pas proposé. */
  onOuvrirTemplates?: () => void
}

/** « Enregistrer comme template » : garde ce qui a marché. Nom, description, notes ; les emplacements restent vides. */
export function EnregistrerTemplate({ projet, nomProjet, onFermer, onOuvrirTemplates }: Props) {
  const [nom, setNom] = useState(nomProjet)
  const [description, setDescription] = useState('')
  const [notes, setNotes] = useState('')
  const [erreur, setErreur] = useState<string | null>(null)
  const [enCours, setEnCours] = useState(false)
  const [fait, setFait] = useState<string | null>(null)

  async function valider(e: FormEvent) {
    e.preventDefault()
    if (enCours) return
    setEnCours(true)
    setErreur(null)
    try {
      await invoke<string>('template_enregistrer', {
        projet,
        nom: nom.trim(),
        description: description.trim(),
        emplacements: [],
        notes: notes.trim() === '' ? null : notes.trim(),
        apercu: null,
      })
      setFait(nom.trim())
    } catch (err) {
      setErreur(String(err))
    } finally {
      setEnCours(false)
    }
  }

  if (fait !== null) {
    return (
      <Modale titre="Template enregistré" onFermer={onFermer}>
        <p role="status" className={styles.texte}>
          « {fait} » est enregistré dans tes templates.
        </p>
        <div className={styles.actions}>
          {onOuvrirTemplates && (
            <Bouton variante="principal" onClick={onOuvrirTemplates}>
              Voir mes templates
            </Bouton>
          )}
          <Bouton variante={onOuvrirTemplates ? 'discret' : 'principal'} data-autofocus onClick={onFermer}>
            Fermer
          </Bouton>
        </div>
      </Modale>
    )
  }

  return (
    <Modale titre="Enregistrer comme template" onFermer={onFermer}>
      <form onSubmit={valider} className={styles.etiquette} style={{ gap: 16 }}>
        <p className={styles.texte}>
          Garde ce qui a marché : même structure, contenu qui change. Le projet reste tel quel.
        </p>
        <label className={styles.etiquette}>
          Nom du template
          <input data-autofocus className={styles.champ} value={nom} onChange={(e) => setNom(e.target.value)} />
        </label>
        <label className={styles.etiquette}>
          Description
          <textarea
            className={`${styles.champ} ${local.champLibre}`}
            rows={2}
            value={description}
            onChange={(e) => setDescription(e.target.value)}
            placeholder="À quoi sert ce template ?"
          />
        </label>
        <label className={styles.etiquette}>
          Notes (facultatif)
          <textarea
            className={`${styles.champ} ${local.champLibre}`}
            rows={3}
            value={notes}
            onChange={(e) => setNotes(e.target.value)}
            placeholder="Conseils, pièges, ce qui a marché…"
          />
        </label>
        <p className={styles.texte}>Les emplacements (ce qui change d’une fois à l’autre) restent vides : l’agent peut les décrire pour toi, demande-lui.</p>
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
            Enregistrer le template
          </Bouton>
        </div>
      </form>
    </Modale>
  )
}
