import type {
  Carte,
  EntreeDiscussion,
  EntreePlan,
  EvenementAgent,
  FinDeTour,
  GenreAction,
  PayloadGeneration,
  PayloadGenerationFin,
  PayloadPreparationGeneration,
  ReponseCarte,
  StatutAgent,
} from '../../../types'

import type { VueGeneration } from '../cartes/CarteGeneration'

export type EtatCarteFil = 'en_attente' | 'repondue' | 'expiree'

/** Une ligne du fil de discussion. `cle` est stable (position d'arrivée). */
export type Ligne =
  | { sorte: 'personne'; cle: string; texte: string; fichiers: string[] }
  | { sorte: 'agent'; cle: string; texte: string }
  | {
      sorte: 'outil'
      cle: string
      id: string
      titre: string
      genre: GenreAction
      statut: StatutAgent
      sortie: string | null
    }
  | { sorte: 'plan'; cle: string; entrees: EntreePlan[] }
  | { sorte: 'accorde_seul'; cle: string; titre: string }
  | {
      sorte: 'carte'
      cle: string
      carte: Carte
      etat: EtatCarteFil
      reponse: ReponseCarte | null
    }
  | ({ sorte: 'generation'; cle: string } & VueGeneration)
  | {
      sorte: 'preparation'
      cle: string
      etape: PayloadPreparationGeneration['etape']
      message: string
    }
  | { sorte: 'fin'; cle: string; fin: FinDeTour }
  | { sorte: 'erreur'; cle: string; message: string }

export type Fil = Ligne[]

type SansCle<T> = T extends { cle: string } ? Omit<T, 'cle'> : never

function ajouter(fil: Fil, ligne: SansCle<Ligne>): Fil {
  return [...fil, { ...ligne, cle: `l${fil.length}` } as Ligne]
}

function remplacer(fil: Fil, index: number, ligne: Ligne): Fil {
  return fil.map((l, i) => (i === index ? ligne : l))
}

/** Le fil tel que le journal le raconte. Une carte sans réponse y est « expirée ». */
export function depuisHistorique(entrees: EntreeDiscussion[]): Fil {
  let fil: Fil = []
  for (const { contenu: c } of entrees) {
    switch (c.type) {
      case 'personne':
        fil = ajouter(fil, {
          sorte: 'personne',
          texte: c.texte,
          fichiers: c.fichiers ?? [],
        })
        break
      case 'agent':
        fil = ajouter(fil, { sorte: 'agent', texte: c.texte })
        break
      case 'outil':
        fil = ajouter(fil, {
          sorte: 'outil',
          id: c.id,
          titre: c.titre,
          genre: c.genre,
          statut: c.statut,
          sortie: null,
        })
        break
      case 'carte':
        fil = ajouter(fil, {
          sorte: 'carte',
          carte: c.carte,
          etat: c.reponse ? 'repondue' : 'expiree',
          reponse: c.reponse,
        })
        break
      case 'accorde_seul':
        fil = ajouter(fil, { sorte: 'accorde_seul', titre: c.titre })
        break
      case 'fin':
        fil = ajouter(fil, { sorte: 'fin', fin: c.fin })
        break
      case 'erreur':
        fil = ajouter(fil, { sorte: 'erreur', message: c.message })
        break
    }
  }
  return fil
}

/** Remet « en attente » les cartes que le cœur attend encore (en ajoute si le journal ne les a pas). */
export function avecCartesEnAttente(fil: Fil, cartes: Carte[]): Fil {
  let sortie = fil
  for (const carte of cartes) {
    const index = sortie.findIndex((l) => l.sorte === 'carte' && l.carte.id === carte.id)
    if (index >= 0) {
      sortie = remplacer(sortie, index, {
        ...(sortie[index] as Extract<Ligne, { sorte: 'carte' }>),
        etat: 'en_attente',
      })
    } else {
      sortie = ajouter(sortie, {
        sorte: 'carte',
        carte,
        etat: 'en_attente',
        reponse: null,
      })
    }
  }
  return sortie
}

export function ajouterMessagePersonne(fil: Fil, texte: string, fichiers: string[] = []): Fil {
  return ajouter(fil, { sorte: 'personne', texte, fichiers })
}

export function appliquerEvenement(fil: Fil, evt: EvenementAgent): Fil {
  switch (evt.type) {
    case 'texte': {
      const dernier = fil[fil.length - 1]
      if (dernier?.sorte === 'agent') {
        return remplacer(fil, fil.length - 1, {
          ...dernier,
          texte: dernier.texte + evt.morceau,
        })
      }
      return ajouter(fil, { sorte: 'agent', texte: evt.morceau })
    }
    case 'pensee':
      // Sobre : les pensées ne sont pas montrées.
      return fil
    case 'outil': {
      const index = fil.findIndex((l) => l.sorte === 'outil' && l.id === evt.id)
      if (index >= 0) {
        const l = fil[index] as Extract<Ligne, { sorte: 'outil' }>
        return remplacer(fil, index, {
          ...l,
          titre: evt.titre,
          genre: evt.genre,
          statut: evt.statut,
        })
      }
      return ajouter(fil, {
        sorte: 'outil',
        id: evt.id,
        titre: evt.titre,
        genre: evt.genre,
        statut: evt.statut,
        sortie: null,
      })
    }
    case 'outil_maj': {
      const index = fil.findIndex((l) => l.sorte === 'outil' && l.id === evt.id)
      if (index < 0) return fil
      const l = fil[index] as Extract<Ligne, { sorte: 'outil' }>
      return remplacer(fil, index, {
        ...l,
        statut: evt.statut ?? l.statut,
        titre: evt.titre ?? l.titre,
        sortie: evt.sortie ?? l.sortie,
      })
    }
    case 'plan': {
      // Le plan de l'agent se met à jour sur place tant que le tour dure.
      const index = findLastIndex(fil, (l) => l.sorte === 'plan')
      if (index >= 0 && !fil.slice(index + 1).some((l) => l.sorte === 'personne')) {
        return remplacer(fil, index, {
          ...(fil[index] as Extract<Ligne, { sorte: 'plan' }>),
          entrees: evt.entrees,
        })
      }
      return ajouter(fil, { sorte: 'plan', entrees: evt.entrees })
    }
    case 'mode_force':
      return fil
    case 'erreur':
      return ajouter(fil, { sorte: 'erreur', message: evt.message })
  }
}

function findLastIndex<T>(liste: T[], pred: (t: T) => boolean): number {
  for (let i = liste.length - 1; i >= 0; i--) if (pred(liste[i])) return i
  return -1
}

export function ajouterCarte(fil: Fil, carte: Carte): Fil {
  if (fil.some((l) => l.sorte === 'carte' && l.carte.id === carte.id)) return fil
  return ajouter(fil, {
    sorte: 'carte',
    carte,
    etat: 'en_attente',
    reponse: null,
  })
}

function changerCarte(fil: Fil, id: string, f: (l: Extract<Ligne, { sorte: 'carte' }>) => Ligne): Fil {
  return fil.map((l) => (l.sorte === 'carte' && l.carte.id === id ? f(l) : l))
}

/** La carte disparaît sans réponse : elle est « expirée ». Une carte déjà répondue ne bouge pas. */
export function retirerCarte(fil: Fil, id: string): Fil {
  return changerCarte(fil, id, (l) => (l.etat === 'en_attente' ? { ...l, etat: 'expiree' } : l))
}

export function reponduCarte(fil: Fil, id: string, reponse: ReponseCarte): Fil {
  return changerCarte(fil, id, (l) => ({ ...l, etat: 'repondue', reponse }))
}

/** Retour en arrière quand `agent_repondre` échoue. */
export function annulerReponse(fil: Fil, id: string): Fil {
  return changerCarte(fil, id, (l) => ({
    ...l,
    etat: 'en_attente',
    reponse: null,
  }))
}

function derniereGenerationEnCours(fil: Fil, usage: string): number {
  return findLastIndex(fil, (l) => l.sorte === 'generation' && l.fin === null && l.usage === usage)
}

/** `generation:avancement` : la carte de la génération en cours se met à jour, sinon elle apparaît. */
export function avancerGeneration(fil: Fil, p: PayloadGeneration): Fil {
  const vue: VueGeneration = {
    usage: p.usage,
    etape: p.etape,
    message: p.message,
    nom_fournisseur: p.nom_fournisseur,
    nom_modele: p.nom_modele,
    lot: p.lot,
    fin: null,
  }
  const index = derniereGenerationEnCours(fil, p.usage)
  if (index >= 0)
    return remplacer(fil, index, {
      ...vue,
      sorte: 'generation',
      cle: fil[index].cle,
    })
  return ajouter(fil, { ...vue, sorte: 'generation' })
}

/** `generation:fin` : la carte se fige sur l'issue. */
export function finirGeneration(fil: Fil, p: PayloadGenerationFin): Fil {
  const fin = { issue: p.issue, fichier: p.fichier, message: p.message }
  const index = derniereGenerationEnCours(fil, p.usage)
  if (index >= 0) {
    const l = fil[index] as Extract<Ligne, { sorte: 'generation' }>
    return remplacer(fil, index, { ...l, fin })
  }
  return ajouter(fil, {
    sorte: 'generation',
    usage: p.usage,
    etape: { type: 'depart' },
    message: null,
    nom_fournisseur: p.nom_fournisseur,
    nom_modele: p.nom_modele,
    lot: p.lot,
    fin,
  })
}

/** `generation:preparation` : une ligne, mise à jour jusqu'à « prêt » ou « échec ». */
export function preparerGeneration(fil: Fil, p: PayloadPreparationGeneration): Fil {
  const index = findLastIndex(fil, (l) => l.sorte === 'preparation' && l.etape === 'installation')
  if (index >= 0)
    return remplacer(fil, index, {
      sorte: 'preparation',
      cle: fil[index].cle,
      etape: p.etape,
      message: p.message,
    })
  // Un « prêt » sans préparation montrée avant n'apprend rien.
  if (p.etape === 'pret') return fil
  return ajouter(fil, {
    sorte: 'preparation',
    etape: p.etape,
    message: p.message,
  })
}

export function ajouterAccordeSeul(fil: Fil, titre: string): Fil {
  return ajouter(fil, { sorte: 'accorde_seul', titre })
}

export function ajouterErreur(fil: Fil, message: string): Fil {
  return ajouter(fil, { sorte: 'erreur', message })
}

/** Fin de tour : les cartes encore en attente expirent ; `termine` n'ajoute aucune ligne. */
export function terminerTour(fil: Fil, fin: FinDeTour): Fil {
  const sans = fil.map((l) => (l.sorte === 'carte' && l.etat === 'en_attente' ? { ...l, etat: 'expiree' as const } : l))
  return fin === 'termine' ? sans : ajouter(sans, { sorte: 'fin', fin })
}

export const PHRASES_FIN: Record<Exclude<FinDeTour, 'termine'>, string> = {
  annule: 'Arrêté.',
  refus: "L'agent a refusé de continuer.",
  limite_atteinte: "L'agent a atteint sa limite pour ce message. Écris-lui pour qu'il continue.",
}

export type LigneAction = Extract<Ligne, { sorte: 'outil' | 'plan' | 'accorde_seul' }>

/** Une suite continue d'actions de l'agent (outils, plan, « accordé seul »), montrée repliée en une ligne. */
export type GroupeActions = {
  sorte: 'actions'
  cle: string
  lignes: LigneAction[]
}
export type ElementFil = Ligne | GroupeActions

function estAction(l: Ligne): l is LigneAction {
  return l.sorte === 'outil' || l.sorte === 'plan' || l.sorte === 'accorde_seul'
}

/** Regroupe chaque suite continue d'actions ; tout autre élément (texte, carte, erreur, fin) la coupe. */
export function regrouperActions(fil: Fil): ElementFil[] {
  const sortie: ElementFil[] = []
  for (const l of fil) {
    if (!estAction(l)) {
      sortie.push(l)
      continue
    }
    const dernier = sortie[sortie.length - 1]
    if (dernier?.sorte === 'actions') dernier.lignes.push(l)
    else sortie.push({ sorte: 'actions', cle: `g${l.cle}`, lignes: [l] })
  }
  return sortie
}

/** Ce que la ligne repliée dit : « 4 actions · 1 échec », « 2 actions · en cours… ». */
export function resumeActions(lignes: LigneAction[]): {
  texte: string
  enCours: boolean
  echecs: number
} {
  // Le plan de l'agent compte pour une action, comme un outil ; ses étapes comptent pour l'état.
  const statuts = lignes.flatMap((l) =>
    l.sorte === 'outil' ? [l.statut] : l.sorte === 'plan' ? l.entrees.map((e) => e.statut) : [],
  )
  const enCours = lignes.some((l) => l.sorte === 'outil' && l.statut === 'en_cours')
  const echecs = statuts.filter((s) => s === 'echec').length
  const n = lignes.length
  const parties = [`${n} ${n > 1 ? 'actions' : 'action'}`]
  if (echecs > 0) parties.push(`${echecs} ${echecs > 1 ? 'échecs' : 'échec'}`)
  if (enCours) parties.push('en cours…')
  return { texte: parties.join(' · '), enCours, echecs }
}
