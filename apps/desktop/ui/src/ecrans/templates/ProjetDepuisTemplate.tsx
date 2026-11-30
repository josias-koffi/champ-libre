import { useEffect, useState, type FormEvent } from 'react'
import { invoke } from '@tauri-apps/api/core'
import { Bouton } from '../../composants/Bouton'
import { Modale } from '../../composants/Modale'
import styles from '../../composants/Modale.module.css'
import type { ResumeTemplate } from '../../types'
import { ApercuTemplate } from './ApercuTemplate'
import local from './Templates.module.css'

type Props = {
  /** Dossier où le projet sera créé (chemin relatif, `""` = racine). */
  parent: string
  /** Template déjà choisi ; sans lui, la boîte commence par proposer la liste. */
  dossier?: string
  onFermer: () => void
  onCree: (chemin: string) => void
}

/** « Partir d'un template » : choisir le template (si besoin), nommer le projet, le créer. */
export function ProjetDepuisTemplate({ parent, dossier, onFermer, onCree }: Props) {
  const [liste, setListe] = useState<ResumeTemplate[] | null>(null)
  const [choisi, setChoisi] = useState<ResumeTemplate | null>(null)
  const [nom, setNom] = useState('')
  const [erreur, setErreur] = useState<string | null>(null)
  const [enCours, setEnCours] = useState(false)

  useEffect(() => {
    let actif = true
    invoke<ResumeTemplate[]>('templates_lister')
      .then((l) => {
        if (!actif) return
        const utilisables = l.filter((t) => !t.erreur)
        setListe(utilisables)
        const donne = dossier ? utilisables.find((t) => t.dossier === dossier) : undefined
        if (donne) {
          setChoisi(donne)
          setNom(`${donne.nom} (nouveau)`)
        }
      })
      .catch((e: unknown) => actif && (setListe([]), setErreur(String(e))))
    return () => {
      actif = false
    }
  }, [dossier])

  function choisir(t: ResumeTemplate) {
    setChoisi(t)
    setNom(`${t.nom} (nouveau)`)
    setErreur(null)
  }

  async function valider(e: FormEvent) {
    e.preventDefault()
    if (enCours || !choisi) return
    setEnCours(true)
    setErreur(null)
    try {
      const chemin = await invoke<string>('projet_depuis_template', {
        dossier: choisi.dossier,
        parent,
        nom: nom.trim(),
      })
      onCree(chemin)
    } catch (err) {
      setErreur(String(err))
      setEnCours(false)
    }
  }

  if (!choisi) {
    return (
      <Modale titre="Choisis un template" onFermer={onFermer}>
        {liste === null ? (
          <p role="status" className={styles.texte}>
            Lecture des templates…
          </p>
        ) : liste.length === 0 ? (
          <p className={styles.texte}>
            Tu n’as pas encore de template : enregistre un projet réussi comme template depuis son en-tête.
          </p>
        ) : (
          <ul className={local.choix} aria-label="Templates">
            {liste.map((t) => (
              <li key={t.dossier}>
                <button type="button" className={local.choixLigne} onClick={() => choisir(t)}>
                  <span className={local.choixApercu}>
                    <ApercuTemplate dossier={t.dossier} aUnApercu={t.a_un_apercu} nom={t.nom} />
                  </span>
                  <span className={local.choixTexte}>
                    <strong>{t.nom}</strong>
                    {t.description && <span>{t.description}</span>}
                  </span>
                </button>
              </li>
            ))}
          </ul>
        )}
        {erreur && (
          <p role="alert" className={styles.erreur}>
            {erreur}
          </p>
        )}
        <div className={styles.actions}>
          <Bouton variante="discret" onClick={onFermer}>
            Annuler
          </Bouton>
        </div>
      </Modale>
    )
  }

  return (
    <Modale titre={`Nouveau projet depuis « ${choisi.nom} »`} onFermer={onFermer}>
      <form onSubmit={valider} className={styles.etiquette} style={{ gap: 16 }}>
        <label className={styles.etiquette}>
          Nom du projet
          <input
            data-autofocus
            className={styles.champ}
            value={nom}
            onChange={(e) => setNom(e.target.value)}
            placeholder="Ex. Épisode 2"
          />
        </label>
        {erreur && (
          <p role="alert" className={styles.erreur}>
            {erreur}
          </p>
        )}
        <div className={styles.actions}>
          {!dossier && (
            <Bouton variante="discret" onClick={() => setChoisi(null)}>
              Changer de template
            </Bouton>
          )}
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
