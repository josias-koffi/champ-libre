import { beforeEach, describe, expect, it, vi } from 'vitest'
import { act, render, screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { invoke } from '@tauri-apps/api/core'
import { listen } from '@tauri-apps/api/event'
import type { JointeVue } from '../sources/jointes'
import type { Carte, EntreeDiscussion, EtatAgent, StatutSession } from '../../../types'
import { source } from '../sources/fabrique'
import { Discussion } from './Discussion'

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }))
vi.mock('@tauri-apps/api/event', () => ({ listen: vi.fn() }))

const PROJET = 'Clients/Nova/Formation'

const PLAN: Carte = {
  id: 'p1',
  contenu: {
    type: 'plan',
    contenu: {
      titre: 'Résumé',
      note: null,
      etapes: [
        { libelle: 'Accueil', duree_s: 30, cochee: true },
        { libelle: 'Démo', duree_s: 60, cochee: true },
      ],
    },
  },
}

const AGENT_OK: EtatAgent = {
  trouves: [{ genre: 'claude_code', executable: '/usr/bin/claude', version: null }],
  choisi: 'claude_code',
  node: true,
  probleme: null,
}

let historique: EntreeDiscussion[]
let statut: StatutSession
let etatAgent: EtatAgent
let envoi: () => Promise<unknown>
let ecouteurs: Record<string, (payload: unknown) => void>

function emettre(nom: string, payload: unknown) {
  act(() => ecouteurs[nom](payload))
}

beforeEach(() => {
  historique = []
  statut = { tour_en_cours: false, session_ouverte: false, cartes: [] }
  etatAgent = AGENT_OK
  envoi = async () => null
  ecouteurs = {}
  vi.mocked(invoke).mockReset()
  vi.mocked(invoke).mockImplementation(async (commande: string, args?: unknown) => {
    switch (commande) {
      case 'discussion_lire':
        return historique
      case 'agent_statut':
        return statut
      case 'agent_etat':
        return etatAgent
      case 'agent_envoyer':
        return envoi()
      case 'agent_annuler':
      case 'agent_repondre':
        return null
      case 'agent_redetecter':
        return AGENT_OK
      case 'agent_choisir':
        return { ...etatAgent, choisi: (args as { genre: EtatAgent['choisi'] }).genre }
    }
    throw new Error(`commande inconnue : ${commande}`)
  })
  vi.mocked(listen).mockReset()
  vi.mocked(listen).mockImplementation((async (nom: string, cb: (e: { payload: unknown }) => void) => {
    ecouteurs[nom] = (payload) => cb({ payload })
    return vi.fn()
  }) as unknown as typeof listen)
})

async function monter() {
  render(<Discussion projet={PROJET} />)
  await screen.findByLabelText("Message à l'agent")
  await waitFor(() => expect(ecouteurs['agent:evenement']).toBeDefined())
  await waitFor(() => expect(ecouteurs['agent:installation']).toBeDefined())
}

describe('Discussion', () => {
  it('garde le texte donné à l’ouverture dans le champ, sans l’envoyer', async () => {
    render(<Discussion projet={PROJET} texteInitial="Une vidéo de bienvenue" />)
    expect(await screen.findByLabelText("Message à l'agent")).toHaveValue('Une vidéo de bienvenue')
    expect(vi.mocked(invoke).mock.calls.some(([c]) => c === 'agent_envoyer')).toBe(false)
  })

  it("montre l'historique, avec la carte sans réponse expirée et celle en attente active", async () => {
    historique = [
      { quand: 'x', contenu: { type: 'personne', texte: 'Fais un résumé' } },
      { quand: 'x', contenu: { type: 'agent', texte: 'Voici **le plan**' } },
      { quand: 'x', contenu: { type: 'outil', id: 'o1', titre: 'Lire notes.md', genre: 'lire', statut: 'fait' } },
      { quand: 'x', contenu: { type: 'accorde_seul', titre: 'Lire notes.md' } },
      { quand: 'x', contenu: { type: 'carte', carte: PLAN, reponse: null } },
      { quand: 'x', contenu: { type: 'fin', fin: 'annule' } },
    ]
    await monter()
    expect(await screen.findByText('Fais un résumé')).toBeInTheDocument()
    expect(screen.getByText('le plan').tagName).toBe('STRONG')
    // Les actions sont repliées en une ligne ; le détail n'apparaît qu'au dépliage.
    const actions = screen.getByRole('button', { name: /^2 actions$/ })
    expect(actions).toHaveAttribute('aria-expanded', 'false')
    expect(screen.queryByText('Accordé seul : Lire notes.md')).not.toBeInTheDocument()
    await userEvent.setup().click(actions)
    expect(actions).toHaveAttribute('aria-expanded', 'true')
    expect(screen.getByText('Accordé seul : Lire notes.md')).toBeInTheDocument()
    expect(screen.getByText('Lire notes.md')).toBeInTheDocument()
    expect(screen.getAllByText('Arrêté.').length).toBeGreaterThan(0)
    expect(screen.getByText('Sans réponse')).toBeInTheDocument()
  })

  it('remontre une carte en attente du statut, et répond avec la bonne forme', async () => {
    statut = { ...statut, cartes: [PLAN] }
    await monter()
    await userEvent.setup().click(await screen.findByRole('button', { name: 'Valider' }))
    expect(invoke).toHaveBeenCalledWith('agent_repondre', {
      projet: PROJET,
      id: 'p1',
      reponse: { type: 'plan', reponse: { validee: true, etapes_gardees: [0, 1], remarque: null, retouches: [] } },
    })
    expect(await screen.findByText('Plan validé')).toBeInTheDocument()
  })

  it("revient en arrière si la réponse à la carte échoue", async () => {
    statut = { ...statut, cartes: [PLAN] }
    await monter()
    vi.mocked(invoke).mockImplementation(async (commande: string) => {
      if (commande === 'agent_repondre') throw new Error('plus de session')
      return null
    })
    await userEvent.setup().click(await screen.findByRole('button', { name: 'Valider' }))
    expect(await screen.findByText(/Ta réponse n'est pas partie : plus de session/)).toBeInTheDocument()
    expect(screen.getByRole('button', { name: 'Valider' })).toBeInTheDocument()
  })

  it('envoie avec Entrée, saute une ligne avec Maj+Entrée, et ajoute le message au fil', async () => {
    await monter()
    const user = userEvent.setup()
    const champ = screen.getByLabelText("Message à l'agent")
    await user.type(champ, 'ligne 1{Shift>}{Enter}{/Shift}ligne 2')
    expect(invoke).not.toHaveBeenCalledWith('agent_envoyer', expect.anything())
    await user.keyboard('{Enter}')
    expect(invoke).toHaveBeenCalledWith('agent_envoyer', { projet: PROJET, texte: 'ligne 1\nligne 2' })
    expect(champ).toHaveValue('')
    expect(screen.getByText(/ligne 1/)).toBeInTheDocument()
  })

  describe('fichiers joints', () => {
    const PRETE: JointeVue = { id: 'j1', nom: 'formation-onboarding.mp4', chemin: 'sources/formation-onboarding.mp4', etat: 'prete', duree: 4324, message: null }
    const COPIE: JointeVue = { id: 'j2', nom: 'voix.mp3', chemin: 'sources/.voix.mp3.partiel', etat: 'copie', duree: null, message: null }

    it('montre une puce par fichier avant l’envoi, et la croix la retire', async () => {
      const onRetirerJointe = vi.fn()
      render(<Discussion projet={PROJET} jointes={[PRETE, COPIE]} onRetirerJointe={onRetirerJointe} />)
      await screen.findByLabelText("Message à l'agent")
      const liste = screen.getByRole('list', { name: 'Fichiers à envoyer avec le message' })
      expect(within(liste).getByText('formation-onboarding.mp4 · 1:12:04')).toBeInTheDocument()
      expect(within(liste).getByText('voix.mp3')).toBeInTheDocument()
      expect(within(liste).getByRole('img', { name: 'Prête' })).toBeInTheDocument()
      expect(within(liste).getByRole('img', { name: 'Copie en cours' })).toBeInTheDocument()
      await userEvent.click(screen.getByRole('button', { name: 'Annuler voix.mp3' }))
      expect(onRetirerJointe).toHaveBeenCalledWith('j2')
      await userEvent.click(screen.getByRole('button', { name: 'Retirer formation-onboarding.mp4' }))
      expect(onRetirerJointe).toHaveBeenCalledWith('j1')
    })

    it('envoie les puces avec le message, les montre dans la bulle et vide la zone de composition', async () => {
      const onJointesEnvoyees = vi.fn()
      const sources = [source('sources/formation-onboarding.mp4', { infos: { duree: 4324, largeur: null, hauteur: null, images_par_seconde: null, a_audio: true, codec_video: null, rotation: 0 } })]
      render(<Discussion projet={PROJET} jointes={[PRETE]} sources={sources} onJointesEnvoyees={onJointesEnvoyees} />)
      const champ = await screen.findByLabelText("Message à l'agent")
      await waitFor(() => expect(ecouteurs['agent:evenement']).toBeDefined())
      await userEvent.type(champ, 'Fais un résumé{Enter}')
      expect(invoke).toHaveBeenCalledWith('agent_envoyer', {
        projet: PROJET,
        texte: 'Fais un résumé',
        fichiers: ['sources/formation-onboarding.mp4'],
      })
      expect(onJointesEnvoyees).toHaveBeenCalledWith(['j1'])
      const fil = screen.getByRole('region', { name: 'Fil de la discussion' })
      expect(within(fil).getByText('Fais un résumé')).toBeInTheDocument()
      expect(within(fil).getByText('formation-onboarding.mp4 · 1:12:04')).toBeInTheDocument()
    })

    it('envoie les puces sans texte, et attend la fin de la copie', async () => {
      const { rerender } = render(<Discussion projet={PROJET} jointes={[PRETE, COPIE]} />)
      const envoyer = await screen.findByRole('button', { name: 'Envoyer' })
      expect(envoyer).toBeDisabled()
      rerender(<Discussion projet={PROJET} jointes={[PRETE]} />)
      expect(envoyer).toBeEnabled()
      await userEvent.click(envoyer)
      expect(invoke).toHaveBeenCalledWith('agent_envoyer', {
        projet: PROJET,
        texte: "J'ai ajouté sources/formation-onboarding.mp4.",
        fichiers: ['sources/formation-onboarding.mp4'],
      })
    })

    it('garde les puces si l’envoi échoue', async () => {
      envoi = async () => {
        throw new Error('plus de session')
      }
      const onJointesEnvoyees = vi.fn()
      render(<Discussion projet={PROJET} jointes={[PRETE]} onJointesEnvoyees={onJointesEnvoyees} />)
      await userEvent.click(await screen.findByRole('button', { name: 'Envoyer' }))
      expect(await screen.findByText(/Message non envoyé : plus de session/)).toBeInTheDocument()
      expect(onJointesEnvoyees).not.toHaveBeenCalled()
    })

    it('réaffiche les fichiers du journal, avec la durée quand on la connaît, le nom seul sinon', async () => {
      historique = [
        { quand: 'x', contenu: { type: 'personne', texte: 'Résume', fichiers: ['sources/a.mp4', 'sources/b.mp4'] } },
        { quand: 'x', contenu: { type: 'personne', texte: 'Merci' } },
      ]
      const sources = [source('sources/a.mp4', { infos: { duree: 60, largeur: null, hauteur: null, images_par_seconde: null, a_audio: true, codec_video: null, rotation: 0 } })]
      render(<Discussion projet={PROJET} sources={sources} />)
      expect(await screen.findByText('a.mp4 · 1:00')).toBeInTheDocument()
      expect(screen.getByText('b.mp4')).toBeInTheDocument()
      expect(screen.getAllByRole('list', { name: 'Fichiers joints' })).toHaveLength(1)
    })
  })

  it('pendant un tour : « Arrêter », pas d’envoi, puis fin du tour', async () => {
    await monter()
    const user = userEvent.setup()
    const champ = screen.getByLabelText("Message à l'agent")
    await user.type(champ, 'Salut{Enter}')
    const arreter = await screen.findByRole('button', { name: 'Arrêter' })
    await user.type(champ, 'autre{Enter}')
    expect(vi.mocked(invoke).mock.calls.filter((c) => c[0] === 'agent_envoyer')).toHaveLength(1)
    expect(champ).toHaveValue('autre')
    await user.click(arreter)
    expect(invoke).toHaveBeenCalledWith('agent_annuler', { projet: PROJET })
    emettre('agent:fin', { projet: PROJET, fin: 'annule' })
    expect(await screen.findByRole('button', { name: 'Envoyer' })).toBeInTheDocument()
    expect(screen.getAllByText('Arrêté.').length).toBeGreaterThan(0)
  })

  it('suit un tour : texte en morceaux, outil mis à jour, événements des autres projets ignorés', async () => {
    await monter()
    emettre('agent:evenement', { projet: PROJET, evenement: { type: 'texte', morceau: 'Je ' } })
    emettre('agent:evenement', { projet: PROJET, evenement: { type: 'texte', morceau: 'regarde.' } })
    emettre('agent:evenement', { projet: 'Autre', evenement: { type: 'texte', morceau: 'INTRUS' } })
    emettre('agent:evenement', {
      projet: PROJET,
      evenement: { type: 'outil', id: 'o1', titre: 'Lire a.md', genre: 'lire', statut: 'en_cours', chemins: [] },
    })
    expect(screen.getByText('Je regarde.')).toBeInTheDocument()
    expect(screen.queryByText('INTRUS')).not.toBeInTheDocument()
    expect(screen.getByRole('button', { name: /1 action · en cours…/ })).toBeInTheDocument()
    emettre('agent:evenement', {
      projet: PROJET,
      evenement: { type: 'outil_maj', id: 'o1', statut: 'fait', titre: null, chemins: null, sortie: 'contenu du fichier' },
    })
    const resume = screen.getByRole('button', { name: /^1 action$/ })
    await userEvent.setup().click(resume)
    expect(screen.getByRole('img', { name: 'Fait' })).toBeInTheDocument()
    expect(screen.getByText('contenu du fichier')).toBeInTheDocument()
    emettre('agent:carte', { projet: PROJET, carte: PLAN })
    expect(screen.getByRole('button', { name: 'Valider' })).toBeInTheDocument()
    emettre('agent:carte_retiree', { projet: PROJET, id: 'p1' })
    expect(screen.getByText('Sans réponse')).toBeInTheDocument()
    emettre('agent:erreur', { projet: PROJET, message: 'Connexion perdue' })
    expect(screen.getByRole('alert')).toHaveTextContent('Connexion perdue')
  })

  it("montre une erreur d'envoi et rend le texte à la personne", async () => {
    envoi = async () => {
      throw new Error('Un tour est déjà en cours')
    }
    await monter()
    const user = userEvent.setup()
    await user.type(screen.getByLabelText("Message à l'agent"), 'Salut{Enter}')
    expect(await screen.findByText(/Message non envoyé : Un tour est déjà en cours/)).toBeInTheDocument()
    expect(screen.getByLabelText("Message à l'agent")).toHaveValue('Salut')
    expect(screen.queryByText('Salut', { selector: 'div' })).not.toBeInTheDocument()
  })

  it('agent indisponible : phrase claire et « Chercher à nouveau »', async () => {
    etatAgent = { trouves: [], choisi: null, node: false, probleme: 'Node.js est absent.' }
    render(<Discussion projet={PROJET} />)
    expect(await screen.findByText('Node.js est absent.')).toBeInTheDocument()
    expect(screen.queryByLabelText("Message à l'agent")).not.toBeInTheDocument()
    await userEvent.setup().click(screen.getByRole('button', { name: 'Chercher à nouveau' }))
    expect(invoke).toHaveBeenCalledWith('agent_redetecter')
    expect(await screen.findByLabelText("Message à l'agent")).toBeInTheDocument()
  })

  it('plusieurs agents : un sélecteur appelle agent_choisir', async () => {
    etatAgent = {
      ...AGENT_OK,
      trouves: [
        { genre: 'claude_code', executable: '/a', version: null },
        { genre: 'codex', executable: '/b', version: null },
      ],
    }
    await monter()
    await userEvent.setup().selectOptions(await screen.findByRole('combobox', { name: 'Agent' }), 'codex')
    expect(invoke).toHaveBeenCalledWith('agent_choisir', { genre: 'codex' })
  })

  it("annonce l'installation de l'agent", async () => {
    await monter()
    emettre('agent:installation', { etat: 'en_cours', message: '' })
    expect(screen.getByText(/Je prépare l’agent… \(une seule fois\)/)).toBeInTheDocument()
    emettre('agent:installation', { etat: 'echec', message: 'Pas de réseau' })
    expect(screen.getByRole('alert')).toHaveTextContent('Pas de réseau')
  })
})

describe('Discussion avec une cible marque', () => {
  const DOSSIER = 'atelier-lumen'
  const CLE = `marques/${DOSSIER}`

  beforeEach(() => {
    vi.mocked(invoke).mockImplementation(async (commande: string, args?: unknown) => {
      switch (commande) {
        case 'marque_discussion_lire':
          return historique
        case 'marque_agent_statut':
          return statut
        case 'agent_etat':
          return etatAgent
        case 'marque_agent_envoyer':
        case 'marque_agent_annuler':
        case 'marque_agent_repondre':
          return null
      }
      void args
      throw new Error(`commande inconnue : ${commande}`)
    })
  })

  async function monterMarque() {
    render(
      <Discussion
        projet="ignore"
        cible={{ genre: 'marque', dossier: DOSSIER }}
        placeholder="Dis ce qui ne va pas dans la fiche…"
        onAjouter={() => {}}
        jointes={[{ id: 'j', chemin: '/x.mp4', nom: 'x.mp4', etat: 'prete' } as JointeVue]}
      />,
    )
    await screen.findByLabelText("Message à l'agent")
    await waitFor(() => expect(ecouteurs['agent:evenement']).toBeDefined())
  }

  it('lit et écrit par les commandes de marque, sans bouton + ni fichiers', async () => {
    await monterMarque()
    expect(invoke).toHaveBeenCalledWith('marque_discussion_lire', { dossier: DOSSIER })
    expect(invoke).toHaveBeenCalledWith('marque_agent_statut', { dossier: DOSSIER })
    expect(screen.getByPlaceholderText('Dis ce qui ne va pas dans la fiche…')).toBeInTheDocument()
    expect(screen.queryByRole('button', { name: 'Ajouter une vidéo' })).toBeNull()
    expect(screen.queryByRole('list', { name: 'Fichiers à envoyer avec le message' })).toBeNull()
    await userEvent.setup().type(screen.getByLabelText("Message à l'agent"), 'Plus sobre{Enter}')
    expect(invoke).toHaveBeenCalledWith('marque_agent_envoyer', { dossier: DOSSIER, texte: 'Plus sobre' })
  })

  it('ne garde que les événements de sa clé de session', async () => {
    await monterMarque()
    emettre('agent:evenement', { projet: 'ignore', evenement: { type: 'texte', morceau: 'du projet' } })
    emettre('agent:evenement', { projet: CLE, evenement: { type: 'texte', morceau: 'de la marque' } })
    expect(await screen.findByText('de la marque')).toBeInTheDocument()
    expect(screen.queryByText('du projet')).toBeNull()
  })

  it('répond à une carte de fiche par la commande de marque', async () => {
    statut = {
      ...statut,
      cartes: [
        {
          id: 'm1',
          contenu: { type: 'marque', contenu: { nom: 'Lumen', couleurs: [], polices: [], regles: [] } },
        },
      ],
    }
    await monterMarque()
    await userEvent.setup().click(await screen.findByRole('button', { name: 'Valider la fiche' }))
    expect(invoke).toHaveBeenCalledWith('marque_agent_repondre', {
      dossier: DOSSIER,
      id: 'm1',
      reponse: { type: 'marque', reponse: { validee: true, fiche: { nom: 'Lumen', couleurs: [], polices: [], regles: [] }, remarque: null } },
    })
    expect(await screen.findByText('Fiche validée')).toBeInTheDocument()
  })
})

describe('Discussion · génération', () => {
  const avancement = (etape: unknown, projet = PROJET) => ({
    projet,
    usage: 'video',
    etape,
    message: null,
    fournisseur: 'sandai',
    nom_fournisseur: 'Sand.ai',
    modele: 'magi-2',
    nom_modele: 'MAGI-2',
  })

  it("montre l'avancement du projet, l'arrête, puis se fige sur la fin", async () => {
    await monter()
    await waitFor(() => expect(ecouteurs['generation:avancement']).toBeDefined())
    emettre('generation:avancement', avancement({ type: 'en_file', position: 3 }, 'Autre/projet'))
    expect(screen.queryByText(/En file d'attente/)).toBeNull()
    emettre('generation:preparation', { etape: 'installation', message: 'Préparation des outils de génération (une seule fois)…' })
    expect(screen.getByText('Préparation des outils de génération (une seule fois)…')).toBeInTheDocument()
    emettre('generation:preparation', { etape: 'pret', message: 'Outils prêts.' })
    expect(screen.getByText('Outils prêts.')).toBeInTheDocument()
    emettre('generation:avancement', avancement({ type: 'en_file', position: 3 }))
    expect(screen.getByText("En file d'attente (position 3)")).toBeInTheDocument()
    emettre('generation:avancement', avancement({ type: 'en_cours', pourcent: 40 }))
    expect(screen.getAllByText(/Génération en cours/)).toHaveLength(1)
    await userEvent.setup().click(screen.getByRole('button', { name: 'Arrêter' }))
    expect(invoke).toHaveBeenCalledWith('agent_annuler', { projet: PROJET })
    emettre('generation:fin', {
      projet: PROJET,
      usage: 'video',
      issue: 'reussie',
      fichier: 'sources/genere/ouverture.mp4',
      message: '0,64 $',
      fournisseur: 'sandai',
      nom_fournisseur: 'Sand.ai',
      modele: 'magi-2',
      nom_modele: 'MAGI-2',
    })
    expect(screen.getByText('Vidéo prête : sources/genere/ouverture.mp4')).toBeInTheDocument()
    expect(screen.queryByRole('button', { name: 'Arrêter' })).toBeNull()
  })

  it('ne branche pas la génération dans la session d’une marque', async () => {
    render(<Discussion projet="" cible={{ genre: 'marque', dossier: 'atelier' }} />)
    await screen.findByLabelText("Message à l'agent")
    await waitFor(() => expect(ecouteurs['agent:evenement']).toBeDefined())
    expect(ecouteurs['generation:avancement']).toBeUndefined()
  })
})
