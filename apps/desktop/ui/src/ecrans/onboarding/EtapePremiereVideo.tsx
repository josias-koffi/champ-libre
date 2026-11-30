import { useEffect, useState, type FormEvent } from 'react'
import { invoke } from '@tauri-apps/api/core'
import { Icone } from '../../composants/Icone'
import type { Depart } from '../../types'
import { POINTS_DE_DEPART } from '../departs'
import { Cadre } from './Cadre'
import styles from './Onboarding.module.css'

/** Ce que l'onboarding ouvre à la fin : un projet, avec l'invite de sa discussion. */
export type ProjetOuvert = { chemin: string; invite?: string; texte?: string }

type Props = {
  onRetour: () => void
  /** Un projet est prêt : l'onboarding est fini, on l'ouvre. */
  onOuvrir: (projet: ProjetOuvert) => void
  /** Ouvre le projet d'exemple (`exemple_ouvrir`). */
  onExemple: () => Promise<void>
}

export const EXEMPLES = [
  'Résume cette vidéo en 3 minutes pour les nouveaux arrivants…',
  'Ajoute des sous-titres, avec le titre derrière moi…',
  'Découpe le webinaire en 5 clips verticaux…',
  'Fais une vidéo de 30 s à partir de cet article…',
  'Lance la campagne de printemps : vidéo, carrousel et visuel…',
]

const message = (e: unknown) => (e instanceof Error ? e.message : String(e))

/** Crée un projet à la racine ; si le nom existe déjà, ajoute un numéro. */
async function creerProjet(nom: string, depart: Depart): Promise<string> {
  let derniere: unknown
  for (let n = 1; n <= 20; n++) {
    try {
      return await invoke<string>('projet_creer', { parent: '', nom: n === 1 ? nom : `${nom} ${n}`, depart })
    } catch (e) {
      derniere = e
      if (!/existe déjà/.test(message(e))) break
    }
  }
  throw derniere
}

/** Étape 4 : la première vidéo, par une phrase, un point de départ ou le projet d'exemple. */
export function EtapePremiereVideo({ onRetour, onOuvrir, onExemple }: Props) {
  const [i, setI] = useState(0)
  const [texte, setTexte] = useState('')
  const [erreur, setErreur] = useState<string | null>(null)
  const [enCours, setEnCours] = useState(false)

  useEffect(() => {
    const t = setInterval(() => setI((n) => n + 1), 3200)
    return () => clearInterval(t)
  }, [])

  /** `texteTape` : ce que la personne a écrit, déposé dans le champ de la discussion (elle l'envoie elle-même). */
  async function creer(nom: string, depart: Depart, invite?: string, texteTape?: string) {
    if (enCours) return
    setEnCours(true)
    setErreur(null)
    try {
      onOuvrir({ chemin: await creerProjet(nom, depart), invite, texte: texteTape })
    } catch (e) {
      setErreur(message(e))
      setEnCours(false)
    }
  }

  function envoyer(e: FormEvent) {
    e.preventDefault()
    const t = texte.trim()
    if (t) void creer('Ma première vidéo', 'texte', undefined, t)
  }

  async function exemple() {
    if (enCours) return
    setEnCours(true)
    setErreur(null)
    try {
      await onExemple()
    } catch (e) {
      setErreur(message(e))
      setEnCours(false)
    }
  }

  return (
    <Cadre
      etape={4}
      titre="Ta première vidéo"
      phrase="Écris ce que tu veux, ou pars d’un de ces points."
      largeur={980}
      carte={false}
      grandTitre
      onRetour={onRetour}
    >
      <form className={styles.saisie} onSubmit={envoyer}>
        <input
          className={styles.saisieChamp}
          aria-label="Ce que tu veux faire"
          placeholder={EXEMPLES[i % EXEMPLES.length]}
          value={texte}
          onChange={(e) => setTexte(e.target.value)}
        />
        <button type="button" className={styles.petitBouton} onClick={() => setI((n) => n + 1)}>
          autre exemple
        </button>
        <button type="submit" className={styles.envoyer} aria-label="Envoyer" disabled={texte.trim() === '' || enCours}>
          <Icone nom="fleche" taille={20} epaisseur={2} />
        </button>
      </form>

      <div className={styles.departs}>
        {POINTS_DE_DEPART.map((p) => (
          <button
            key={p.depart}
            type="button"
            className={styles.depart}
            disabled={enCours}
            onClick={() => void creer(p.nom, p.depart, p.invite)}
          >
            <span className={styles.departIcone}>
              <Icone nom={p.icone} taille={24} />
            </span>
            <span className={styles.departTitre}>{p.titre}</span>
            <span className={styles.departSous}>{p.sousTitre}</span>
          </button>
        ))}
      </div>

      <button type="button" className={styles.exemple} disabled={enCours} onClick={() => void exemple()}>
        <span className={styles.vignette} aria-hidden="true" />
        <span className={styles.exempleTexte}>
          <span className={styles.departTitre}>Ouvrir le projet d’exemple</span>
          <span className={styles.departSous}>
            Une vidéo déjà montée, avec sa discussion : vois comment l’agent travaille avant de te lancer.
          </span>
        </span>
        <span className={styles.duree}>0:40</span>
      </button>

      {erreur && (
        <p role="alert" className={styles.erreur}>
          {erreur}
        </p>
      )}
    </Cadre>
  )
}
