import { beforeEach, describe, expect, it, vi } from 'vitest'
import { render, screen } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { invoke } from '@tauri-apps/api/core'
import { open } from '@tauri-apps/plugin-dialog'
import App from '../../App'
import { nomSuggere } from './EtapeMarque'

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }))
vi.mock('@tauri-apps/plugin-dialog', () => ({ open: vi.fn() }))
vi.mock('@tauri-apps/api/window', () => ({
  getCurrentWindow: () => ({
    minimize: vi.fn(async () => {}),
    toggleMaximize: vi.fn(async () => {}),
    close: vi.fn(async () => {}),
    isMaximized: vi.fn(async () => false),
    onResized: vi.fn(async () => () => {}),
  }),
}))
vi.mock('@tauri-apps/api/event', () => ({ listen: vi.fn(async () => () => {}) }))
// Les écrans d'arrivée sont testés ailleurs : ici on vérifie seulement où l'onboarding mène.
vi.mock('../Projet', () => ({
  Projet: ({ chemin, invite, texte }: { chemin: string; invite?: string; texte?: string }) => (
    <p>
      Projet ouvert : {chemin} · {invite ?? 'sans invite'} · texte : {texte ?? 'aucun'}
    </p>
  ),
}))
vi.mock('../marques/Marques', () => ({ default: () => <p>Écran Marques</p> }))

const claude = { genre: 'claude_code', executable: '/bin/claude', version: '2.1.0 (Claude Code)' }
let trouves: unknown[] = [claude]
let exempleEchoue = false

function simuler() {
  vi.mocked(invoke).mockImplementation(async (commande: string, args?: unknown) => {
    switch (commande) {
      case 'version':
        return '0.1.0'
      case 'dossier_travail_lire':
        return { actuel: null, propose: '/home/a/Documents/Champ Libre', avertissement: null }
      case 'onboarding_etat':
        return false
      case 'dossier_travail_choisir':
        return (args as { chemin: string }).chemin
      case 'agent_etat':
      case 'agent_choisir':
        return { trouves, choisi: trouves.length ? 'claude_code' : null, node: true, probleme: null }
      case 'agent_redetecter':
        trouves = [claude, { genre: 'codex', executable: '/bin/codex', version: null }]
        return { trouves, choisi: 'claude_code', node: true, probleme: null }
      case 'agent_cle_presente':
        return false
      case 'projet_creer':
        return (args as { nom: string }).nom
      case 'exemple_ouvrir':
        if (exempleEchoue) throw 'Le projet d’exemple est introuvable.'
        return 'Exemple'
      case 'marque_creer':
        return 'atelier'
      case 'arbre_lire':
        return { racine: { nom: 'Champ Libre', chemin_relatif: '', genre: 'dossier', enfants: [] } }
      default:
        return undefined
    }
  })
}

const appels = (c: string) => vi.mocked(invoke).mock.calls.filter(([n]) => n === c)

async function jusquAuxAgents(u: ReturnType<typeof userEvent.setup>) {
  render(<App />)
  expect(await screen.findByText('1 sur 4 · pas de compte à créer')).toBeInTheDocument()
  await u.click(screen.getByRole('button', { name: /Commencer/ }))
  expect(await screen.findByRole('heading', { name: 'Ton agent' })).toBeInTheDocument()
}

describe('Onboarding', () => {
  beforeEach(() => {
    vi.mocked(invoke).mockReset()
    vi.mocked(open).mockReset()
    trouves = [claude]
    exempleEchoue = false
    simuler()
  })

  it('suit les quatre écrans puis ouvre le projet créé à partir d’un point de départ', async () => {
    const u = userEvent.setup()
    await jusquAuxAgents(u)
    expect(screen.getByText('2 sur 4')).toBeInTheDocument()
    expect(await screen.findByRole('radio', { name: /Claude Code/ })).toBeChecked()
    expect(screen.getByRole('radio', { name: /Codex/ })).toHaveTextContent('À installer')
    expect(screen.getByRole('radio', { name: /Claude Code/ })).toHaveTextContent('Prêt')
    await u.click(screen.getByRole('button', { name: 'Continuer avec Claude Code' }))
    expect(appels('agent_choisir')[0][1]).toEqual({ genre: 'claude_code' })

    expect(await screen.findByRole('heading', { name: 'Ta marque' })).toBeInTheDocument()
    expect(screen.getByText('3 sur 4 · facultatif')).toBeInTheDocument()
    await u.click(screen.getByRole('button', { name: 'Plus tard' }))

    expect(await screen.findByRole('heading', { name: 'Ta première vidéo' })).toBeInTheDocument()
    expect(screen.getByText('4 sur 4')).toBeInTheDocument()
    await u.click(screen.getByRole('button', { name: /Faire une campagne/ }))
    expect(appels('projet_creer')[0][1]).toEqual({ parent: '', nom: 'Ma campagne', depart: 'campagne' })
    expect(await screen.findByText(/Projet ouvert : Ma campagne · Décris ta campagne/)).toBeInTheDocument()
    expect(appels('onboarding_terminer')).toHaveLength(1)
  })

  it('« ← Retour » revient à l’étape précédente', async () => {
    const u = userEvent.setup()
    await jusquAuxAgents(u)
    await u.click(screen.getByRole('button', { name: '← Retour' }))
    expect(await screen.findByRole('heading', { level: 1, name: 'Champ libre.' })).toBeInTheDocument()
  })

  it('agent absent : guide d’installation par l’opener et relance de la recherche', async () => {
    const u = userEvent.setup()
    await jusquAuxAgents(u)
    await u.click(await screen.findByRole('radio', { name: /Codex/ }))
    expect(screen.getByText(/Codex n’est pas encore installé/)).toBeInTheDocument()
    expect(screen.queryByRole('button', { name: /Continuer avec/ })).not.toBeInTheDocument()
    await u.click(screen.getByRole('button', { name: 'Voir le guide d’installation' }))
    expect(invoke).toHaveBeenCalledWith('plugin:opener|open_url', { url: expect.stringContaining('https://') })
    await u.click(screen.getByRole('button', { name: 'Relancer la recherche' }))
    expect(appels('agent_redetecter')).toHaveLength(1)
    expect(await screen.findByRole('button', { name: 'Continuer avec Codex' })).toBeInTheDocument()
  })

  it('la clé API va au coffre par la commande dédiée, et le champ est vidé', async () => {
    const u = userEvent.setup()
    await jusquAuxAgents(u)
    await u.click(await screen.findByRole('button', { name: 'Utiliser une clé API à la place' }))
    const champ = screen.getByLabelText(/Clé API de Claude Code/)
    expect(champ).toHaveAttribute('type', 'password')
    expect(screen.getByRole('button', { name: 'Ranger la clé' })).toBeDisabled()
    await u.type(champ, 'sk-ant-secret')
    await u.click(screen.getByRole('button', { name: 'Ranger la clé' }))
    expect(appels('agent_cle_enregistrer')[0][1]).toEqual({ cle: 'sk-ant-secret' })
    expect(champ).toHaveValue('')
    expect(screen.getByRole('button', { name: 'Retirer la clé rangée' })).toBeInTheDocument()
  })

  it('sans agent : le projet d’exemple s’ouvre et l’onboarding est terminé', async () => {
    const u = userEvent.setup()
    await jusquAuxAgents(u)
    await u.click(screen.getByRole('button', { name: 'Explorer le projet d’exemple, sans agent' }))
    expect(await screen.findByText(/Projet ouvert : Exemple/)).toBeInTheDocument()
    expect(appels('onboarding_terminer')).toHaveLength(1)
  })

  it('le projet d’exemple introuvable est dit, sans quitter l’onboarding', async () => {
    const u = userEvent.setup()
    exempleEchoue = true
    await jusquAuxAgents(u)
    await u.click(screen.getByRole('button', { name: 'Explorer le projet d’exemple, sans agent' }))
    expect(await screen.findByRole('alert')).toHaveTextContent('Le projet d’exemple est introuvable.')
    expect(appels('onboarding_terminer')).toHaveLength(0)
  })

  it('« Passer cette étape » saute l’agent', async () => {
    const u = userEvent.setup()
    await jusquAuxAgents(u)
    await u.click(screen.getByRole('button', { name: 'Passer cette étape' }))
    expect(await screen.findByRole('heading', { name: 'Ta marque' })).toBeInTheDocument()
  })

  it('la marque crée la fiche, lance l’import et propose de le suivre dans Marques', async () => {
    const u = userEvent.setup()
    await jusquAuxAgents(u)
    await u.click(await screen.findByRole('button', { name: 'Continuer avec Claude Code' }))
    await screen.findByRole('heading', { name: 'Ta marque' })
    expect(screen.getByRole('button', { name: 'Valider la marque' })).toBeDisabled()
    vi.mocked(open).mockResolvedValue(['/tmp/charte-atelier-lumen.pdf'])
    await u.click(screen.getByRole('button', { name: /Dépose ta charte/ }))
    expect(screen.getByLabelText('Nom de la marque')).toHaveValue('Atelier lumen')
    await u.type(screen.getByLabelText('ou ton site'), 'https://www.atelier.fr')
    await u.click(screen.getByRole('button', { name: 'Valider la marque' }))
    expect(appels('marque_creer')[0][1]).toEqual({ nom: 'Atelier' })
    expect(appels('marque_importer')[0][1]).toEqual({ dossier: 'atelier', fichiers: ['/tmp/charte-atelier-lumen.pdf'] })
    expect(appels('marque_lancer_import')[0][1]).toEqual({ dossier: 'atelier', adresse: 'https://www.atelier.fr' })
    await u.click(await screen.findByRole('button', { name: 'Suivre l’import dans Marques' }))
    expect(await screen.findByText('Écran Marques')).toBeInTheDocument()
    expect(appels('onboarding_terminer')).toHaveLength(1)
  })

  it('première vidéo : une phrase crée un projet « texte » et l’exemple défile', async () => {
    const u = userEvent.setup()
    await jusquAuxAgents(u)
    await u.click(await screen.findByRole('button', { name: 'Passer cette étape' }))
    await u.click(await screen.findByRole('button', { name: 'Plus tard' }))
    const champ = await screen.findByLabelText('Ce que tu veux faire')
    const avant = champ.getAttribute('placeholder')
    await u.click(screen.getByRole('button', { name: 'autre exemple' }))
    expect(champ.getAttribute('placeholder')).not.toBe(avant)
    await u.type(champ, 'Une vidéo de bienvenue')
    await u.click(screen.getByRole('button', { name: 'Envoyer' }))
    expect(appels('projet_creer')[0][1]).toEqual({ parent: '', nom: 'Ma première vidéo', depart: 'texte' })
    expect(await screen.findByText(/texte : Une vidéo de bienvenue/)).toBeInTheDocument()
  })

  it('un nom de projet déjà pris reçoit un numéro', async () => {
    const u = userEvent.setup()
    const base = vi.mocked(invoke).getMockImplementation()!
    let essais = 0
    vi.mocked(invoke).mockImplementation(async (c: string, a?: unknown) => {
      if (c === 'projet_creer' && essais++ === 0) throw '« Ma vidéo » existe déjà ici.'
      return base(c, a as never)
    })
    await jusquAuxAgents(u)
    await u.click(await screen.findByRole('button', { name: 'Passer cette étape' }))
    await u.click(await screen.findByRole('button', { name: 'Plus tard' }))
    await u.click(await screen.findByRole('button', { name: /Partir d’une vidéo/ }))
    expect(await screen.findByText(/Projet ouvert : Ma vidéo 2/)).toBeInTheDocument()
  })
})

describe('nomSuggere', () => {
  it('prend le site, sinon le premier fichier', () => {
    expect(nomSuggere('https://www.atelier-lumen.fr/a-propos', [])).toBe('Atelier-lumen')
    expect(nomSuggere('atelier.fr', ['/x/y.pdf'])).toBe('Atelier')
    expect(nomSuggere('', ['/x/charte_nova-studio.pdf'])).toBe('Nova studio')
    expect(nomSuggere('', [])).toBe('')
  })
})
