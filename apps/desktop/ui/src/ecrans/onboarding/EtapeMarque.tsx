import { useState } from 'react'
import { invoke } from '@tauri-apps/api/core'
import { open } from '@tauri-apps/plugin-dialog'
import { Bouton } from '../../composants/Bouton'
import { FILTRES_CHARTE } from '../marques/fichiers'
import { Cadre } from './Cadre'
import styles from './Onboarding.module.css'

type Props = {
  onRetour: () => void
  /** « Plus tard », ou « Continuer » une fois l'import lancé. */
  onSuivant: () => void
  /** Quitte l'onboarding pour l'écran Marques, afin de suivre l'import. */
  onSuivreImport: () => void
}

const message = (e: unknown) => (e instanceof Error ? e.message : String(e))
const nomDe = (chemin: string) => chemin.split(/[\\/]/).pop() ?? chemin

/** Un nom de marque proposé d'après le site ou le premier fichier. */
export function nomSuggere(adresse: string, fichiers: string[]): string {
  const site = adresse.trim()
  if (site) {
    try {
      const h = new URL(/^[a-z]+:\/\//i.test(site) ? site : `https://${site}`).hostname.replace(/^www\./, '')
      const base = h.split('.')[0]
      if (base) return base.charAt(0).toUpperCase() + base.slice(1)
    } catch {
      /* adresse pas encore valide : on regarde les fichiers */
    }
  }
  const premier = fichiers[0]
  if (premier) {
    const sans = nomDe(premier).replace(/\.[^.]+$/, '').replace(/^charte[-_ ]*/i, '')
    const mots = sans.replace(/[-_]+/g, ' ').trim()
    if (mots) return mots.charAt(0).toUpperCase() + mots.slice(1)
  }
  return ''
}

/** Étape 3 (facultative) : la charte ou le site de la marque, importés par l'agent comme dans l'écran Marques. */
export function EtapeMarque({ onRetour, onSuivant, onSuivreImport }: Props) {
  const [fichiers, setFichiers] = useState<string[]>([])
  const [adresse, setAdresse] = useState('')
  const [nom, setNom] = useState<string | null>(null)
  const [erreur, setErreur] = useState<string | null>(null)
  const [enCours, setEnCours] = useState(false)
  const [lancee, setLancee] = useState<{ dossier: string; importOk: boolean } | null>(null)

  const nomAffiche = nom ?? nomSuggere(adresse, fichiers)
  const rempli = fichiers.length > 0 || adresse.trim() !== ''

  async function choisir() {
    try {
      const choix = await open({ multiple: true, directory: false, filters: FILTRES_CHARTE })
      if (!choix) return
      const liste = Array.isArray(choix) ? choix : [choix]
      setFichiers((f) => [...f, ...liste.filter((c) => !f.includes(c))])
      setErreur(null)
    } catch (e) {
      setErreur(message(e))
    }
  }

  async function valider() {
    if (enCours || !rempli) return
    if (nomAffiche.trim() === '') {
      setErreur('Donne un nom à la marque.')
      return
    }
    setEnCours(true)
    setErreur(null)
    let dossier: string | null = null
    try {
      dossier = await invoke<string>('marque_creer', { nom: nomAffiche.trim() })
      if (fichiers.length > 0) await invoke('marque_importer', { dossier, fichiers })
      const site = adresse.trim()
      await invoke<string>('marque_lancer_import', site ? { dossier, adresse: site } : { dossier })
      setLancee({ dossier, importOk: true })
    } catch (e) {
      if (dossier) {
        // La marque existe : on le dit, et on laisse l'écran Marques reprendre la main.
        setLancee({ dossier, importOk: false })
        setErreur(`La marque est créée, mais l’import n’a pas démarré : ${message(e)}`)
      } else {
        setErreur(message(e))
      }
      setEnCours(false)
    }
  }

  return (
    <Cadre
      etape={3}
      precision="facultatif"
      titre="Ta marque"
      phrase="Donne ta charte une fois : chaque vidéo la respectera. Tu pourras en ajouter d’autres, une par client."
      largeur={760}
      onRetour={onRetour}
    >
      {lancee ? (
        <>
          {lancee.importOk && (
            <p role="status" className={styles.note}>
              L’agent lit ta charte et prépare la fiche de la marque. Tu pourras la vérifier et la corriger dans Marques.
            </p>
          )}
          {erreur && (
            <p role="alert" className={styles.erreur}>
              {erreur}
            </p>
          )}
          <div className={styles.deux}>
            <Bouton className={styles.grosBouton} onClick={onSuivreImport}>
              Suivre l’import dans Marques
            </Bouton>
            <Bouton variante="principal" className={styles.grosBouton} onClick={onSuivant}>
              Continuer
            </Bouton>
          </div>
        </>
      ) : (
        <>
          <button type="button" className={styles.depot} onClick={() => void choisir()}>
            <svg width="30" height="30" viewBox="0 0 24 24" fill="none" stroke="var(--accent)" strokeWidth="1.8" aria-hidden="true">
              <path d="M12 16V4M7 9l5-5 5 5M4 20h16" />
            </svg>
            <span className={styles.depotTitre}>Dépose ta charte en PDF, ton logo ou tes polices</span>
            <span className={styles.depotSous}>Clique ici pour choisir tes fichiers</span>
          </button>
          {fichiers.length > 0 && (
            <ul className={styles.fichiers} aria-label="Fichiers choisis">
              {fichiers.map((f) => (
                <li key={f}>
                  {nomDe(f)}{' '}
                  <button
                    type="button"
                    className={styles.lien}
                    aria-label={`Retirer ${nomDe(f)}`}
                    onClick={() => setFichiers((l) => l.filter((x) => x !== f))}
                  >
                    retirer
                  </button>
                </li>
              ))}
            </ul>
          )}
          <div className={styles.site}>
            <label htmlFor="onboarding-site" className={styles.etiquette}>
              ou ton site
            </label>
            <input
              id="onboarding-site"
              type="url"
              className={styles.champ}
              placeholder="https://www.exemple.fr"
              value={adresse}
              onChange={(e) => setAdresse(e.target.value)}
            />
          </div>
          {rempli && (
            <label className={styles.etiquette}>
              Nom de la marque
              <input
                className={styles.champ}
                value={nomAffiche}
                onChange={(e) => setNom(e.target.value)}
                placeholder="Ex. Atelier Lumen"
              />
            </label>
          )}
          {erreur && (
            <p role="alert" className={styles.erreur}>
              {erreur}
            </p>
          )}
          <div className={styles.deux}>
            <Bouton className={styles.grosBouton} onClick={onSuivant} disabled={enCours}>
              Plus tard
            </Bouton>
            <Bouton
              variante={rempli ? 'principal' : 'fantome'}
              className={styles.grosBouton}
              onClick={() => void valider()}
              disabled={!rempli || enCours}
            >
              Valider la marque
            </Bouton>
          </div>
        </>
      )}
    </Cadre>
  )
}
