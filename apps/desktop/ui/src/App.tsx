import { useEffect, useState } from 'react'
import { invoke } from '@tauri-apps/api/core'
import { BarreFenetre } from './composants/BarreFenetre'
import Bienvenue from './ecrans/Bienvenue'
import Projets, { type MemoireProjets } from './ecrans/Projets'
import { Projet } from './ecrans/Projet'
import Marques from './ecrans/marques/Marques'
import Reglages from './ecrans/reglages/Reglages'
import Templates from './ecrans/templates/Templates'
import styles from './App.module.css'
import type { EtatDossier } from './types'

type Navigation =
  | { ecran: 'projets' }
  | { ecran: 'marques' }
  | { ecran: 'templates' }
  | { ecran: 'reglages' }
  // `invite` : l'invite de la discussion d'un projet qu'on vient de créer à partir d'un point de départ.
  | { ecran: 'projet'; chemin: string; invite?: string }

/** La bande de titre est rendue une seule fois, au-dessus de tous les écrans ; l'écran occupe le reste. */
export default function App() {
  return (
    <div className={styles.racine}>
      <BarreFenetre />
      <div className={styles.contenu}>
        <Ecrans />
      </div>
    </div>
  )
}

function Ecrans() {
  const [version, setVersion] = useState<string | null>(null)
  const [erreur, setErreur] = useState<string | null>(null)
  const [dossier, setDossier] = useState<EtatDossier | null>(null)
  const [erreurDossier, setErreurDossier] = useState<string | null>(null)
  const [choisi, setChoisi] = useState<string | null>(null)
  const [navigation, setNavigation] = useState<Navigation>({ ecran: 'projets' })
  const [memoire, setMemoire] = useState<MemoireProjets>({ selection: '', ouverts: {} })
  // Message laissé par l'écran Projet quand le projet ouvert a disparu du disque.
  const [avis, setAvis] = useState<string | null>(null)

  useEffect(() => {
    invoke<string>('version')
      .then(setVersion)
      .catch((e: unknown) => setErreur(String(e)))
    invoke<EtatDossier>('dossier_travail_lire')
      .then(setDossier)
      .catch((e: unknown) => setErreurDossier(String(e)))
  }, [])

  if (erreurDossier) {
    return <p role="alert" style={{ margin: 0, padding: 24 }}>{erreurDossier}</p>
  }
  // Chargement : le fond graphite du <body> reste seul, rien ne clignote.
  if (!dossier) return null

  const actuel = choisi ?? dossier.actuel
  if (!actuel) return <Bienvenue propose={dossier.propose} avertissement={dossier.avertissement} onTermine={setChoisi} />
  if (navigation.ecran === 'projet') {
    return (
      <Projet
        chemin={navigation.chemin}
        invite={navigation.invite}
        dossierTravail={actuel}
        onRetour={() => setNavigation({ ecran: 'projets' })}
        onOuvrirMarques={() => setNavigation({ ecran: 'marques' })}
        onOuvrirReglages={() => setNavigation({ ecran: 'reglages' })}
        onOuvrirTemplates={() => setNavigation({ ecran: 'templates' })}
        onCheminChange={(chemin) => setNavigation({ ecran: 'projet', chemin, invite: navigation.invite })}
        onDisparu={(message) => {
          setAvis(message)
          setNavigation({ ecran: 'projets' })
        }}
      />
    )
  }
  if (navigation.ecran === 'marques') {
    return (
      <Marques
        dossierTravail={actuel}
        onRetour={() => setNavigation({ ecran: 'projets' })}
        onOuvrirProjet={(chemin) => setNavigation({ ecran: 'projet', chemin })}
        onOuvrirReglages={() => setNavigation({ ecran: 'reglages' })}
        onOuvrirTemplates={() => setNavigation({ ecran: 'templates' })}
      />
    )
  }
  if (navigation.ecran === 'templates') {
    return (
      <Templates
        dossierTravail={actuel}
        onRetour={() => setNavigation({ ecran: 'projets' })}
        onOuvrirMarques={() => setNavigation({ ecran: 'marques' })}
        onOuvrirReglages={() => setNavigation({ ecran: 'reglages' })}
        onOuvrirProjet={(chemin, invite) => setNavigation({ ecran: 'projet', chemin, invite })}
      />
    )
  }
  if (navigation.ecran === 'reglages') {
    return (
      <Reglages
        onRetour={() => setNavigation({ ecran: 'projets' })}
        onOuvrirMarques={() => setNavigation({ ecran: 'marques' })}
        onOuvrirTemplates={() => setNavigation({ ecran: 'templates' })}
      />
    )
  }
  return (
    <>
      {avis && (
        <div role="status" className={styles.avis}>
          <span>{avis}</span>
          <button type="button" className={styles.fermer} onClick={() => setAvis(null)} aria-label="Fermer le message">
            ×
          </button>
        </div>
      )}
      <Projets
        version={version}
        erreurVersion={erreur}
        dossierTravail={actuel}
        memoire={memoire}
        onMemoire={setMemoire}
        onOuvrirMarques={() => setNavigation({ ecran: 'marques' })}
        onOuvrirTemplates={() => setNavigation({ ecran: 'templates' })}
        onOuvrirReglages={() => setNavigation({ ecran: 'reglages' })}
        onOuvrirProjet={(chemin, invite) => {
          setAvis(null)
          setNavigation({ ecran: 'projet', chemin, invite })
        }}
      />
    </>
  )
}
