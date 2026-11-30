import { useEffect, useState } from 'react'
import { invoke } from '@tauri-apps/api/core'
import { Icone } from '../../composants/Icone'
import type { Entree } from '../../types'
import type { EtatSource } from '../../types/EtatSource'
import { dureeLisible } from './sources/avancement'
import { dateRelative, tailleLisible } from './format'
import { joindre } from './evenements'
import { IconeImage, IconeRetour, IconeSon } from './icones'
import styles from './TiroirFichiers.module.css'

const VIDEO = /\.(mp4|mov|mkv|webm|avi|m4v)$/i
const IMAGE = /\.(png|jpe?g|gif|webp|svg|avif)$/i
const SON = /\.(mp3|wav|m4a|aac|flac|ogg)$/i

function iconeDe(e: Entree) {
  if (e.genre === 'dossier') return <Icone nom="dossier" taille={16} />
  if (e.genre === 'projet') return <Icone nom="projet" taille={16} />
  if (VIDEO.test(e.nom)) return <Icone nom="video" taille={16} />
  if (IMAGE.test(e.nom)) return <IconeImage />
  if (SON.test(e.nom)) return <IconeSon />
  return <Icone nom="texte" taille={16} />
}

type Props = {
  /** Chemin relatif du projet. */
  racine: string
  /** Sous-dossier affiché, relatif au projet (`""` = la racine du projet). */
  sous: string
  onSousChange: (sous: string) => void
  /** Change à chaque fois qu'il faut relire. */
  version: number
  nomProjet: string
  /** État des sources du projet : durée et marque d'état sur les fichiers de `sources/`. */
  sources?: EtatSource[]
  /** Ouvre la correction de la transcription de cette source (`sources/clip.mp4`). */
  onCorriger?: (source: string) => void
}

const MARQUES = {
  fait: { glyphe: '✓', libelle: 'Transcrite' },
  en_cours: { glyphe: '…', libelle: 'Transcription en cours' },
  attente: { glyphe: '…', libelle: 'Transcription en attente' },
  erreur: { glyphe: '!', libelle: 'Transcription impossible' },
} as const

export function TiroirFichiers({ racine, sous, onSousChange, version, nomProjet, sources = [], onCorriger }: Props) {
  const [entrees, setEntrees] = useState<Entree[] | null>(null)
  const [erreur, setErreur] = useState<string | null>(null)
  const dossier = joindre(racine, sous)

  useEffect(() => {
    let annule = false
    invoke<Entree[]>('dossier_lister', { chemin: dossier })
      .then((liste) => {
        if (annule) return
        setEntrees(liste)
        setErreur(null)
      })
      .catch((e: unknown) => {
        if (annule) return
        // Le sous-dossier a disparu : on revient à la racine du projet.
        if (sous !== '') onSousChange('')
        else {
          setEntrees(null)
          setErreur(String(e))
        }
      })
    return () => {
      annule = true
    }
    // onSousChange vient du parent et change à chaque rendu : seul le contenu compte.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [dossier, version])

  const parChemin = new Map(sources.map((s) => [s.chemin, s]))
  const sourceDe = (e: Entree) =>
    e.genre === 'fichier' ? parChemin.get(racine && e.chemin_relatif.startsWith(`${racine}/`) ? e.chemin_relatif.slice(racine.length + 1) : e.chemin_relatif) : undefined

  const segments = sous ? sous.split('/') : []

  function ouvrir(e: Entree) {
    invoke('ouvrir_dans_gestionnaire', { chemin: e.chemin_relatif }).catch((err: unknown) =>
      setErreur(String(err)),
    )
  }

  function activer(e: Entree) {
    if (e.genre === 'fichier') return
    onSousChange(e.chemin_relatif.slice(racine ? racine.length + 1 : 0))
  }

  return (
    <div className={styles.tiroir}>
      <div className={styles.entete}>
        <button
          type="button"
          className={styles.retour}
          disabled={sous === ''}
          aria-label="Dossier parent"
          onClick={() => onSousChange(segments.slice(0, -1).join('/'))}
        >
          <IconeRetour />
        </button>
        <nav aria-label="Dossier affiché" className={styles.ariane}>
          <button type="button" aria-current={sous === '' ? 'location' : undefined} onClick={() => onSousChange('')}>
            {nomProjet}
          </button>
          {segments.map((seg, i) => (
            <span key={i} className={styles.segment}>
              <span aria-hidden="true">/</span>
              <button
                type="button"
                aria-current={i === segments.length - 1 ? 'location' : undefined}
                onClick={() => onSousChange(segments.slice(0, i + 1).join('/'))}
              >
                {seg}
              </button>
            </span>
          ))}
        </nav>
      </div>
      {erreur && (
        <p role="alert" className={styles.erreur}>
          {erreur}
        </p>
      )}
      {entrees && entrees.length === 0 && <p className={styles.vide}>Ce dossier est vide.</p>}
      {entrees && entrees.length > 0 && (
        <ul className={styles.liste} aria-label="Contenu">
          {entrees.map((e) => {
            const src = sourceDe(e)
            const marque = src && src.transcription.etat in MARQUES ? MARQUES[src.transcription.etat as keyof typeof MARQUES] : null
            return (
              <li key={e.chemin_relatif} className={styles.rangee}>
                <button
                  type="button"
                  className={styles.ligne}
                  title={e.genre === 'fichier' ? 'Double-clic pour ouvrir' : undefined}
                  onClick={() => activer(e)}
                  onDoubleClick={() => e.genre === 'fichier' && ouvrir(e)}
                  onKeyDown={(ev) => {
                    if (ev.key === 'Enter' && e.genre === 'fichier') ouvrir(e)
                  }}
                >
                  <span className={styles.icone}>{iconeDe(e)}</span>
                  <span className={styles.nom}>{e.nom}</span>
                  <span className={styles.source}>
                    {src?.infos && <span>{dureeLisible(src.infos.duree)}</span>}
                    {marque && (
                      <span role="img" aria-label={marque.libelle} title={marque.libelle} className={styles.marque}>
                        {marque.glyphe}
                      </span>
                    )}
                  </span>
                  <span className={styles.meta}>{tailleLisible(e.taille)}</span>
                  <span className={styles.meta}>{dateRelative(e.modifie_ms)}</span>
                </button>
                {src && onCorriger && src.transcription.etat === 'fait' && (
                  <button
                    type="button"
                    className={styles.corriger}
                    aria-label={`Corriger le texte de ${e.nom}`}
                    onClick={() => onCorriger(src.chemin)}
                  >
                    Corriger le texte
                  </button>
                )}
              </li>
            )
          })}
        </ul>
      )}
    </div>
  )
}
