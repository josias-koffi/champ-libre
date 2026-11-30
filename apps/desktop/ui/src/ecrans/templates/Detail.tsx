import { useEffect, useState } from 'react'
import { invoke } from '@tauri-apps/api/core'
import { Bouton } from '../../composants/Bouton'
import type { Template } from '../../types'
import styles from './Templates.module.css'

type Props = {
  dossier: string
  /** Dossier de travail (chemin absolu), pour montrer où vit le template. */
  dossierTravail?: string | null
  /** Le nom, la description ou les notes viennent d'être enregistrés. */
  onModifie: () => void
  onNouveauProjet: () => void
  onSupprimer: () => void
}

const GENRES = { texte: 'texte', media: 'média', duree: 'durée' } as const

function joindre(base: string, ...suite: string[]): string {
  const sep = base.includes('\\') && !base.includes('/') ? '\\' : '/'
  return [base.replace(/[\\/]+$/, ''), ...suite].join(sep)
}

/** La fiche d'un template : description, formats, emplacements, notes, dossier ; nom, description et notes se modifient. */
export function Detail({ dossier, dossierTravail, onModifie, onNouveauProjet, onSupprimer }: Props) {
  const [template, setTemplate] = useState<Template | null>(null)
  const [nom, setNom] = useState('')
  const [description, setDescription] = useState('')
  const [notes, setNotes] = useState('')
  const [erreur, setErreur] = useState<string | null>(null)
  const [enregistre, setEnregistre] = useState(false)
  const [enCours, setEnCours] = useState(false)

  useEffect(() => {
    let actif = true
    setTemplate(null)
    setErreur(null)
    setEnregistre(false)
    invoke<Template>('template_lire', { dossier })
      .then((t) => {
        if (!actif) return
        setTemplate(t)
        setNom(t.nom)
        setDescription(t.description)
        setNotes(t.notes ?? '')
      })
      .catch((e: unknown) => actif && setErreur(String(e)))
    return () => {
      actif = false
    }
  }, [dossier])

  const modifie =
    template !== null &&
    (nom.trim() !== template.nom || description !== template.description || notes !== (template.notes ?? ''))

  async function enregistrer() {
    if (!template || !modifie || nom.trim() === '') return
    setEnCours(true)
    setErreur(null)
    const suite: Template = { ...template, nom: nom.trim(), description, notes: notes.trim() === '' ? undefined : notes }
    try {
      await invoke('template_ecrire', { dossier, template: suite })
      setTemplate(suite)
      setEnregistre(true)
      onModifie()
    } catch (e) {
      setErreur(String(e))
    } finally {
      setEnCours(false)
    }
  }

  function ouvrirDossier() {
    invoke('template_ouvrir_dossier', { dossier }).catch((e: unknown) => setErreur(String(e)))
  }

  if (!template) {
    return (
      <aside className={styles.detail} aria-label="Détail du template">
        {erreur ? (
          <p role="alert" className={styles.erreur}>
            {erreur}
          </p>
        ) : (
          <p role="status" className={styles.info}>
            Lecture du template…
          </p>
        )}
      </aside>
    )
  }

  return (
    <aside className={styles.detail} aria-label="Détail du template">
      <label className={styles.etiquette}>
        Nom
        <input
          className={styles.champ}
          value={nom}
          onChange={(e) => {
            setNom(e.target.value)
            setEnregistre(false)
          }}
        />
      </label>
      <label className={styles.etiquette}>
        Description
        <textarea
          className={styles.champ}
          rows={3}
          value={description}
          onChange={(e) => {
            setDescription(e.target.value)
            setEnregistre(false)
          }}
        />
      </label>
      <p className={styles.info}>Formats : {template.formats.length > 0 ? template.formats.join(' · ') : 'non précisés'}</p>
      <section aria-label="Emplacements">
        <p className={styles.etiquette}>Emplacements</p>
        {template.emplacements.length === 0 ? (
          <p className={styles.info}>Aucun emplacement décrit : l’agent peut les décrire pour toi, demande-lui.</p>
        ) : (
          <ul className={styles.emplacements}>
            {template.emplacements.map((e) => (
              <li key={e.id}>
                <span className={styles.emplacementId}>
                  {e.id} · {GENRES[e.genre]}
                </span>
                <span>{e.description}</span>
              </li>
            ))}
          </ul>
        )}
      </section>
      <label className={styles.etiquette}>
        Notes
        <textarea
          className={styles.champ}
          rows={4}
          value={notes}
          onChange={(e) => {
            setNotes(e.target.value)
            setEnregistre(false)
          }}
        />
      </label>
      {dossierTravail && <p className={styles.info}>{joindre(dossierTravail, 'templates', dossier)}</p>}
      {erreur && (
        <p role="alert" className={styles.erreur}>
          {erreur}
        </p>
      )}
      {enregistre && (
        <p role="status" className={styles.info}>
          Modifications enregistrées.
        </p>
      )}
      <div className={styles.boutons}>
        <Bouton variante="principal" onClick={() => void enregistrer()} disabled={!modifie || nom.trim() === '' || enCours}>
          Enregistrer les modifications
        </Bouton>
      </div>
      <div className={styles.boutons}>
        <Bouton variante="principal" onClick={onNouveauProjet}>
          Nouveau projet depuis ce template
        </Bouton>
        <Bouton onClick={ouvrirDossier}>Ouvrir le dossier</Bouton>
        <Bouton variante="discret" onClick={onSupprimer}>
          Supprimer
        </Bouton>
      </div>
    </aside>
  )
}
