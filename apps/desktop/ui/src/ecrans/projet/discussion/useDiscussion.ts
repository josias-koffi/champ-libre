import { useCallback, useEffect, useMemo, useRef, useState } from 'react'
import { invoke } from '@tauri-apps/api/core'
import { listen } from '@tauri-apps/api/event'
import type {
  EntreeDiscussion,
  EtatAgent,
  GenreAgent,
  PayloadAccordeSeul,
  PayloadCarte,
  PayloadCarteRetiree,
  PayloadErreur,
  PayloadEvenement,
  PayloadFin,
  PayloadGeneration,
  PayloadGenerationFin,
  PayloadPreparationGeneration,
  PayloadInstallation,
  ReponseCarte,
  StatutSession,
} from '../../../types'
import { cleDeSession, type CibleDiscussion } from './cible'
import { EVENEMENT_MESSAGE_PERSONNE, type DetailMessagePersonne } from '../export/demandeResume'
import {
  ajouterAccordeSeul,
  ajouterCarte,
  ajouterErreur,
  ajouterMessagePersonne,
  annulerReponse,
  appliquerEvenement,
  avancerGeneration,
  avecCartesEnAttente,
  depuisHistorique,
  finirGeneration,
  preparerGeneration,
  reponduCarte,
  retirerCarte,
  terminerTour,
  type Fil,
} from './fil'

type Etat = { fil: Fil; tour: boolean }
type Action = (e: Etat) => Etat

const VIDE: Etat = { fil: [], tour: false }

function message(e: unknown): string {
  return e instanceof Error ? e.message : String(e)
}

type Commandes = {
  lire: string
  statut: string
  envoyer: string
  annuler: string
  repondre: string
}

const COMMANDES_PROJET: Commandes = {
  lire: 'discussion_lire',
  statut: 'agent_statut',
  envoyer: 'agent_envoyer',
  annuler: 'agent_annuler',
  repondre: 'agent_repondre',
}

const COMMANDES_MARQUE: Commandes = {
  lire: 'marque_discussion_lire',
  statut: 'marque_agent_statut',
  envoyer: 'marque_agent_envoyer',
  annuler: 'marque_agent_annuler',
  repondre: 'marque_agent_repondre',
}

/**
 * Le fil d'une session, l'état du tour et les actions de la personne.
 * `projet` : chemin du projet (cas courant) ; `cible`, si elle est donnée, l'emporte (session d'une marque).
 */
export function useDiscussion(projet: string, cible?: CibleDiscussion) {
  const marque = cible?.genre === 'marque'
  // Clé de la session (champ `projet` des événements) et argument des commandes : primitives, stables d'un rendu à l'autre.
  const cle = cible ? cleDeSession(cible) : projet
  const dossier = cible?.genre === 'marque' ? cible.dossier : null
  const commandes = marque ? COMMANDES_MARQUE : COMMANDES_PROJET
  const chemin = cible?.genre === 'projet' ? cible.chemin : projet
  const cibleArgs = useMemo(() => (dossier !== null ? { dossier } : { projet: chemin }), [dossier, chemin])

  const [etat, setEtat] = useState<Etat>(VIDE)
  const [pret, setPret] = useState(false)
  const [agent, setAgent] = useState<EtatAgent | null>(null)
  const [installation, setInstallation] = useState<PayloadInstallation | null>(null)
  const [alerte, setAlerte] = useState<string | null>(null)
  const pretRef = useRef(false)
  const attente = useRef<Action[]>([])
  const projetRef = useRef(cle)
  projetRef.current = cle

  const agir = useCallback((action: Action) => {
    if (pretRef.current) setEtat(action)
    else attente.current.push(action)
  }, [])

  const lireAgent = useCallback(() => {
    invoke<EtatAgent>('agent_etat')
      .then(setAgent)
      .catch((e: unknown) => setAlerte(`Impossible de savoir quel agent est installé : ${message(e)}`))
  }, [])

  // Chargement : historique, statut (tour, cartes en attente) puis événements arrivés entre-temps.
  useEffect(() => {
    let fini = false
    pretRef.current = false
    attente.current = []
    setPret(false)
    setEtat(VIDE)
    setAlerte(null)
    Promise.all([
      invoke<EntreeDiscussion[]>(commandes.lire, cibleArgs),
      invoke<StatutSession>(commandes.statut, cibleArgs),
    ])
      .then(([historique, statut]) => {
        if (fini) return
        let e: Etat = {
          fil: avecCartesEnAttente(depuisHistorique(historique), statut.cartes),
          tour: statut.tour_en_cours,
        }
        for (const action of attente.current) e = action(e)
        attente.current = []
        pretRef.current = true
        setEtat(e)
        setPret(true)
      })
      .catch((err: unknown) => {
        if (fini) return
        pretRef.current = true
        setEtat(attente.current.reduce((e, a) => a(e), VIDE))
        attente.current = []
        setPret(true)
        setAlerte(`Impossible de lire la discussion : ${message(err)}`)
      })
    lireAgent()
    return () => {
      fini = true
    }
  }, [cle, commandes, cibleArgs, lireAgent])

  // Événements du cœur, filtrés sur le projet.
  useEffect(() => {
    let fini = false
    const offs: Array<() => void> = []
    const sur = <T>(nom: string, traiter: (p: T) => void) => {
      listen<T>(nom, (evt) => traiter(evt.payload)).then((off) => {
        if (fini) off()
        else offs.push(off)
      })
    }
    const duProjet = (p: { projet: string }) => p.projet === projetRef.current

    sur<PayloadEvenement>('agent:evenement', (p) => {
      if (duProjet(p))
        agir((e) => ({
          fil: appliquerEvenement(e.fil, p.evenement),
          tour: e.tour,
        }))
    })
    sur<PayloadCarte>('agent:carte', (p) => {
      if (duProjet(p)) agir((e) => ({ ...e, fil: ajouterCarte(e.fil, p.carte) }))
    })
    sur<PayloadCarteRetiree>('agent:carte_retiree', (p) => {
      if (duProjet(p)) agir((e) => ({ ...e, fil: retirerCarte(e.fil, p.id) }))
    })
    sur<PayloadFin>('agent:fin', (p) => {
      if (duProjet(p)) agir((e) => ({ fil: terminerTour(e.fil, p.fin), tour: false }))
    })
    sur<PayloadErreur>('agent:erreur', (p) => {
      if (duProjet(p))
        agir((e) => ({
          fil: ajouterErreur(terminerTour(e.fil, 'termine'), p.message),
          tour: false,
        }))
    })
    sur<PayloadAccordeSeul>('agent:accorde_seul', (p) => {
      if (duProjet(p)) agir((e) => ({ ...e, fil: ajouterAccordeSeul(e.fil, p.titre) }))
    })
    // Une génération n'arrive que dans un projet, jamais dans la session d'une marque.
    if (!marque) {
      sur<PayloadGeneration>('generation:avancement', (p) => {
        if (duProjet(p)) agir((e) => ({ ...e, fil: avancerGeneration(e.fil, p) }))
      })
      sur<PayloadGenerationFin>('generation:fin', (p) => {
        if (duProjet(p)) agir((e) => ({ ...e, fil: finirGeneration(e.fil, p) }))
      })
      sur<PayloadPreparationGeneration>('generation:preparation', (p) => {
        agir((e) => ({ ...e, fil: preparerGeneration(e.fil, p) }))
      })
    }
    sur<PayloadInstallation>('agent:installation', (p) => {
      setInstallation(p.etat === 'fait' ? null : p)
      if (p.etat === 'fait') lireAgent()
    })

    return () => {
      fini = true
      offs.forEach((off) => off())
    }
  }, [agir, lireAgent, marque])

  // Un message de la personne parti d'ailleurs (la demande du résumé à l'export) : il se montre dans le fil.
  useEffect(() => {
    const surMessage = (e: Event) => {
      const { projet: p, texte } = (e as CustomEvent<DetailMessagePersonne>).detail
      if (p === projetRef.current)
        agir((s) => ({
          fil: ajouterMessagePersonne(s.fil, texte),
          tour: true,
        }))
    }
    window.addEventListener(EVENEMENT_MESSAGE_PERSONNE, surMessage)
    return () => window.removeEventListener(EVENEMENT_MESSAGE_PERSONNE, surMessage)
  }, [agir])

  const envoyer = useCallback(
    async (brut: string, fichiers: string[] = []): Promise<boolean> => {
      // Des fichiers sans un mot : le message le dit à leur place.
      const texte = brut.trim() || (fichiers.length > 0 ? `J'ai ajouté ${fichiers.join(', ')}.` : '')
      if (!texte || etat.tour) return false
      setAlerte(null)
      setEtat((e) => ({
        fil: ajouterMessagePersonne(e.fil, texte, fichiers),
        tour: true,
      }))
      try {
        await invoke(
          commandes.envoyer,
          fichiers.length > 0 && !marque ? { ...cibleArgs, texte, fichiers } : { ...cibleArgs, texte },
        )
        return true
      } catch (e) {
        setEtat((s) => {
          const dernier = s.fil[s.fil.length - 1]
          const fil = dernier?.sorte === 'personne' && dernier.texte === texte ? s.fil.slice(0, -1) : s.fil
          return { fil, tour: false }
        })
        setAlerte(`Message non envoyé : ${message(e)}`)
        return false
      }
    },
    [etat.tour, commandes, cibleArgs, marque],
  )

  const arreter = useCallback(async () => {
    try {
      await invoke(commandes.annuler, cibleArgs)
    } catch (e) {
      setAlerte(`Impossible d'arrêter l'agent : ${message(e)}`)
    }
  }, [commandes, cibleArgs])

  const repondre = useCallback(
    async (id: string, reponse: ReponseCarte) => {
      setAlerte(null)
      setEtat((e) => ({ ...e, fil: reponduCarte(e.fil, id, reponse) }))
      try {
        await invoke(commandes.repondre, { ...cibleArgs, id, reponse })
      } catch (e) {
        setEtat((s) => ({ ...s, fil: annulerReponse(s.fil, id) }))
        setAlerte(`Ta réponse n'est pas partie : ${message(e)}`)
      }
    },
    [commandes, cibleArgs],
  )

  const choisir = useCallback(async (genre: GenreAgent) => {
    try {
      setAgent(await invoke<EtatAgent>('agent_choisir', { genre }))
    } catch (e) {
      setAlerte(`Impossible de changer d'agent : ${message(e)}`)
    }
  }, [])

  const redetecter = useCallback(async () => {
    try {
      setAgent(await invoke<EtatAgent>('agent_redetecter'))
    } catch (e) {
      setAlerte(`La recherche a échoué : ${message(e)}`)
    }
  }, [])

  return {
    fil: etat.fil,
    tour: etat.tour,
    pret,
    agent,
    installation,
    alerte,
    envoyer,
    arreter,
    repondre,
    choisir,
    redetecter,
  }
}
