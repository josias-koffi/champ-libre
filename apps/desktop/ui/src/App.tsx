import { useEffect, useState } from 'react'
import { invoke } from '@tauri-apps/api/core'
import { BarreFenetre } from './composants/BarreFenetre'
import { MiseAJour } from './composants/MiseAJour'
import Bienvenue from './ecrans/Bienvenue'
import Projets, { type MemoireProjets } from './ecrans/Projets'
import { Projet } from './ecrans/Projet'
import { EtapeAgent } from './ecrans/onboarding/EtapeAgent'
import { EtapeMarque } from './ecrans/onboarding/EtapeMarque'
import { EtapePremiereVideo, type ProjetOuvert } from './ecrans/onboarding/EtapePremiereVideo'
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
  | { ecran: 'projet'; chemin: string; invite?: string; texte?: string }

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

/** Les écrans, plus le bandeau de mise à jour : jamais pendant l'onboarding du premier lancement. */
function Ecrans() {
  const [enOnboarding, setEnOnboarding] = useState(true)
  return (
    <>
      <Corps onOnboarding={setEnOnboarding} />
      {!enOnboarding && <MiseAJour />}
    </>
  )
}

function Corps({ onOnboarding }: { onOnboarding: (enCours: boolean) => void }) {
  const [version, setVersion] = useState<string | null>(null)
  const [erreur, setErreur] = useState<string | null>(null)
  const [dossier, setDossier] = useState<EtatDossier | null>(null)
  const [erreurDossier, setErreurDossier] = useState<string | null>(null)
  const [choisi, setChoisi] = useState<string | null>(null)
  const [navigation, setNavigation] = useState<Navigation>({ ecran: 'projets' })
  const [memoire, setMemoire] = useState<MemoireProjets>({ selection: '', ouverts: {} })
  // Message laissé par l'écran Projet quand le projet ouvert a disparu du disque.
  const [avis, setAvis] = useState<string | null>(null)
  // Onboarding du premier lancement : `null` tant qu'on ne sait pas, étape de 1 à 4.
  const [onboardingFait, setOnboardingFait] = useState<boolean | null>(null)
  const [etape, setEtape] = useState(1)

  // Tant qu'on ne sait pas si l'onboarding est fait, on le croit en cours : aucun bandeau ne clignote.
  useEffect(() => {
    onOnboarding(onboardingFait !== true)
  }, [onboardingFait, onOnboarding])

  useEffect(() => {
    invoke<string>('version')
      .then(setVersion)
      .catch((e: unknown) => setErreur(String(e)))
    invoke<EtatDossier>('dossier_travail_lire')
      .then(setDossier)
      .catch((e: unknown) => setErreurDossier(String(e)))
    // Si l'état est illisible, on n'impose rien : l'onboarding est considéré comme fait.
    invoke<boolean>('onboarding_etat')
      .then(setOnboardingFait)
      .catch(() => setOnboardingFait(true))
  }, [])

  /** Fin (ou abandon) de l'onboarding : on le note, puis on ouvre le projet créé, Marques, ou Projets. */
  function terminerOnboarding(cible?: ProjetOuvert | 'marques') {
    setOnboardingFait(true)
    invoke('onboarding_terminer').catch(() => {})
    if (cible === 'marques') setNavigation({ ecran: 'marques' })
    else if (cible) setNavigation({ ecran: 'projet', chemin: cible.chemin, invite: cible.invite, texte: cible.texte })
    else setNavigation({ ecran: 'projets' })
  }

  async function ouvrirExemple() {
    const chemin = await invoke<string>('exemple_ouvrir')
    terminerOnboarding({ chemin })
  }

  if (erreurDossier) {
    return <p role="alert" style={{ margin: 0, padding: 24 }}>{erreurDossier}</p>
  }
  // Chargement : le fond graphite du <body> reste seul, rien ne clignote.
  if (!dossier || onboardingFait === null) return null

  const actuel = choisi ?? dossier.actuel
  const enOnboarding = !onboardingFait
  if (!actuel || (enOnboarding && etape === 1)) {
    return (
      <Bienvenue
        propose={actuel ?? dossier.propose}
        avertissement={dossier.avertissement}
        onboarding={enOnboarding}
        onTermine={(chemin) => {
          setChoisi(chemin)
          setEtape(2)
        }}
      />
    )
  }
  if (enOnboarding) {
    if (etape === 2) {
      return <EtapeAgent onRetour={() => setEtape(1)} onSuivant={() => setEtape(3)} onPasser={() => setEtape(3)} onExemple={ouvrirExemple} />
    }
    if (etape === 3) {
      return (
        <EtapeMarque
          onRetour={() => setEtape(2)}
          onSuivant={() => setEtape(4)}
          onSuivreImport={() => terminerOnboarding('marques')}
        />
      )
    }
    return <EtapePremiereVideo onRetour={() => setEtape(3)} onOuvrir={terminerOnboarding} onExemple={ouvrirExemple} />
  }
  if (navigation.ecran === 'projet') {
    return (
      <Projet
        chemin={navigation.chemin}
        invite={navigation.invite}
        texte={navigation.texte}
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
