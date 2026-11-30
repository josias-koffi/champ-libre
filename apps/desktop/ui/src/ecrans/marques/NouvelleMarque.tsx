import { useState, type FormEvent } from 'react'
import { invoke } from '@tauri-apps/api/core'
import { open } from '@tauri-apps/plugin-dialog'
import { Bouton } from '../../composants/Bouton'
import { Modale } from '../../composants/Modale'
import styles from '../../composants/Modale.module.css'
import local from './Marques.module.css'
import { FILTRES_CHARTE } from './fichiers'
import { messageErreur } from './outils'

type Props = {
  onFermer: () => void
  /** `lancer` : l'agent doit lire la charte ou le site. */
  onCree: (dossier: string, lancer: { adresse?: string } | null) => void
}

const nomDe = (chemin: string) => chemin.split(/[\\/]/).pop() ?? chemin

/** « Nouvelle marque » : un nom, puis si tu veux des fichiers et/ou l'adresse du site pour que l'agent monte la fiche. */
export function NouvelleMarque({ onFermer, onCree }: Props) {
  const [nom, setNom] = useState('')
  const [fichiers, setFichiers] = useState<string[]>([])
  const [adresse, setAdresse] = useState('')
  const [erreur, setErreur] = useState<string | null>(null)
  const [enCours, setEnCours] = useState(false)

  async function choisir() {
    try {
      const choix = await open({ multiple: true, directory: false, filters: FILTRES_CHARTE })
      if (!choix) return
      const liste = Array.isArray(choix) ? choix : [choix]
      setFichiers((f) => [...f, ...liste.filter((c) => !f.includes(c))])
    } catch (e) {
      setErreur(messageErreur(e))
    }
  }

  async function valider(e: FormEvent) {
    e.preventDefault()
    if (enCours) return
    setEnCours(true)
    setErreur(null)
    let dossier: string | null = null
    try {
      dossier = await invoke<string>('marque_creer', { nom: nom.trim() })
      if (fichiers.length > 0) await invoke('marque_importer', { dossier, fichiers })
      const site = adresse.trim()
      onCree(dossier, fichiers.length > 0 || site ? { adresse: site || undefined } : null)
    } catch (err) {
      setErreur(
        dossier
          ? `La marque « ${nom.trim()} » est créée, mais l’ajout des fichiers a échoué : ${messageErreur(err)}`
          : messageErreur(err),
      )
      setEnCours(false)
      // La marque existe : on l'ouvre quand même plutôt que d'en créer une deuxième au second essai.
      if (dossier) onCree(dossier, null)
    }
  }

  return (
    <Modale titre="Nouvelle marque" onFermer={onFermer}>
      <form onSubmit={valider} className={styles.etiquette} style={{ gap: 16 }}>
        <label className={styles.etiquette}>
          Nom de la marque
          <input
            data-autofocus
            className={styles.champ}
            value={nom}
            onChange={(e) => setNom(e.target.value)}
            placeholder="Ex. Atelier Lumen"
          />
        </label>
        <div className={styles.etiquette}>
          Charte, logo, polices (facultatif)
          <div>
            <Bouton onClick={() => void choisir()}>Choisir des fichiers</Bouton>
          </div>
          {fichiers.length > 0 && (
            <ul className={local.fichiersChoisis} aria-label="Fichiers choisis">
              {fichiers.map((f) => (
                <li key={f}>
                  {nomDe(f)}{' '}
                  <button type="button" className={local.lien} aria-label={`Retirer ${nomDe(f)}`} onClick={() => setFichiers((l) => l.filter((x) => x !== f))}>
                    retirer
                  </button>
                </li>
              ))}
            </ul>
          )}
        </div>
        <label className={styles.etiquette}>
          Adresse du site (facultatif)
          <input
            className={styles.champ}
            value={adresse}
            onChange={(e) => setAdresse(e.target.value)}
            placeholder="https://exemple.fr"
          />
        </label>
        <p className={local.note}>
          Avec des fichiers ou une adresse, l’agent les lit et te propose la fiche. Tu décides de ce qu’elle retient.
        </p>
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
            Créer la marque
          </Bouton>
        </div>
      </form>
    </Modale>
  )
}
