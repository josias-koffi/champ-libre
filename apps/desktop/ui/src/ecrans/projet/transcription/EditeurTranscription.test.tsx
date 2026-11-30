import { beforeEach, describe, expect, it, vi } from 'vitest'
import { fireEvent, render, screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { invoke } from '@tauri-apps/api/core'
import type { Transcription } from '../../../types/Transcription'
import { EditeurTranscription } from './EditeurTranscription'

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }))

const mockInvoke = vi.mocked(invoke)

function transcription(): Transcription {
  const mots = 'Bonjour à tous, bienvenue dans cette formation.'.split(' ').map((texte, i) => ({
    texte,
    debut_s: i,
    fin_s: i + 1,
    proba: texte === 'bienvenue' ? 0.3 : 0.95,
  }))
  return { langue: 'fr', modele: 'small-q5_1', duree_s: 8, mots }
}

let original: boolean
let ecritures: unknown[]

beforeEach(() => {
  original = false
  ecritures = []
  mockInvoke.mockReset()
  mockInvoke.mockImplementation(async (cmd: string, args?: unknown) => {
    if (cmd === 'transcription_lire') return transcription()
    if (cmd === 'transcription_originale_existe') return original
    if (cmd === 'transcription_ecrire') {
      ecritures.push(args)
      return undefined
    }
    if (cmd === 'transcription_revenir') return transcription()
    throw new Error(`commande inattendue ${cmd}`)
  })
})

async function ouvrir(onFermer = vi.fn()) {
  render(<EditeurTranscription projet="Clients/Nova" source="sources/formation.mp4" onFermer={onFermer} />)
  await screen.findByText(/bienvenue/)
  return onFermer
}

async function corriger(texte: string) {
  const user = userEvent.setup()
  await user.click(screen.getByText(/Bonjour/))
  const zone = await screen.findByRole('textbox', { name: 'Paragraphe à [00:00]' })
  await user.clear(zone)
  await user.type(zone, texte)
  return user
}

describe('EditeurTranscription', () => {
  it('charge la transcription et affiche titre, timecode et mots à vérifier', async () => {
    await ouvrir()
    expect(mockInvoke).toHaveBeenCalledWith('transcription_lire', { projet: 'Clients/Nova', source: 'sources/formation.mp4' })
    expect(screen.getByRole('dialog', { name: 'Transcription · formation.mp4' })).toBeInTheDocument()
    expect(screen.getByText('[00:00]')).toBeInTheDocument()
    const douteux = screen.getByTitle('à vérifier')
    expect(douteux).toHaveTextContent('bienvenue')
    expect(screen.getAllByTitle('à vérifier')).toHaveLength(1)
    expect(screen.getByRole('button', { name: 'Enregistrer' })).toBeDisabled()
    expect(screen.queryByRole('button', { name: /Revenir au texte/ })).not.toBeInTheDocument()
  })

  it('affiche l’erreur de chargement', async () => {
    mockInvoke.mockRejectedValue('« sources/formation.mp4 » n’a pas encore de transcription.')
    render(<EditeurTranscription projet="p" source="sources/formation.mp4" onFermer={vi.fn()} />)
    expect(await screen.findByRole('alert')).toHaveTextContent('pas encore de transcription')
  })

  it('enregistre avec les bons temps : un mot remplacé garde ses temps', async () => {
    await ouvrir()
    await corriger('Bonjour à tous, bienvenue dans cette formation !')
        fireEvent.click(screen.getByRole('button', { name: 'Enregistrer' }))
    await waitFor(() => expect(ecritures).toHaveLength(1))
    const { mots, projet, source } = ecritures[0] as { mots: { texte: string; debut_s: number; fin_s: number; proba?: number }[]; projet: string; source: string }
    expect(projet).toBe('Clients/Nova')
    expect(source).toBe('sources/formation.mp4')
    // « formation. » (6 s à 7 s) devient « formation » et « ! » qui se partagent ce temps, sans proba.
    expect(mots).toHaveLength(8)
    expect(mots.slice(0, 6).map((m) => m.texte).join(' ')).toBe('Bonjour à tous, bienvenue dans cette')
    expect(mots[6].debut_s).toBe(6)
    expect(mots[7].fin_s).toBe(7)
    expect(mots[6].fin_s).toBe(mots[7].debut_s)
    expect(mots[7].proba).toBeUndefined()
    expect(mots[0]).toEqual({ texte: 'Bonjour', debut_s: 0, fin_s: 1, proba: 0.95 })
    expect(mots[3]).toEqual({ texte: 'bienvenue', debut_s: 3, fin_s: 4, proba: 0.3 })
    expect(await screen.findByRole('status')).toHaveTextContent('enregistrée')
  })

  it('deux mots remplacés par un seul prennent leurs deux temps, les voisins sont inchangés', async () => {
    await ouvrir()
    await corriger('Salut tous, bienvenue dans cette formation.')
    fireEvent.click(screen.getByRole('button', { name: 'Enregistrer' }))
    await waitFor(() => expect(ecritures).toHaveLength(1))
    const { mots } = ecritures[0] as { mots: { texte: string; debut_s: number; fin_s: number; proba?: number }[] }
    expect(mots.map((m) => m.texte)).toEqual(['Salut', 'tous,', 'bienvenue', 'dans', 'cette', 'formation.'])
    expect(mots[0]).toEqual({ texte: 'Salut', debut_s: 0, fin_s: 2 })
    expect(mots[1]).toMatchObject({ texte: 'tous,', debut_s: 2, fin_s: 3 })
  })

  it('Ctrl+S enregistre', async () => {
    await ouvrir()
    await corriger('Bonjour tout le monde')
    fireEvent.keyDown(screen.getByRole('dialog'), { key: 's', ctrlKey: true })
    await waitFor(() => expect(ecritures).toHaveLength(1))
  })

  it('Échap sans modification ferme tout de suite', async () => {
    const onFermer = await ouvrir()
    fireEvent.keyDown(screen.getByRole('dialog'), { key: 'Escape' })
    expect(onFermer).toHaveBeenCalledTimes(1)
  })

  it('Échap avec modifications demande confirmation dans la surcouche', async () => {
    const confirm = vi.spyOn(window, 'confirm')
    const onFermer = await ouvrir()
    await corriger('Autre texte')
    fireEvent.keyDown(screen.getByRole('dialog'), { key: 'Escape' })
    expect(onFermer).not.toHaveBeenCalled()
    expect(screen.getByRole('alertdialog')).toHaveTextContent('ne sont pas enregistrées')
    expect(confirm).not.toHaveBeenCalled()
    // Échap de nouveau : on continue à corriger
    fireEvent.keyDown(screen.getByRole('dialog'), { key: 'Escape' })
    expect(screen.queryByRole('alertdialog')).not.toBeInTheDocument()
    fireEvent.keyDown(screen.getByRole('dialog'), { key: 'Escape' })
    fireEvent.click(screen.getByRole('button', { name: 'Fermer sans enregistrer' }))
    expect(onFermer).toHaveBeenCalledTimes(1)
    expect(ecritures).toHaveLength(0)
  })

  it('« Enregistrer et fermer » enregistre puis ferme', async () => {
    const onFermer = await ouvrir()
    await corriger('Autre texte')
    fireEvent.click(screen.getByRole('button', { name: 'Annuler' }))
    fireEvent.click(screen.getByRole('button', { name: 'Enregistrer et fermer' }))
    await waitFor(() => expect(onFermer).toHaveBeenCalled())
    expect(ecritures).toHaveLength(1)
  })

  it('une erreur d’écriture reste affichée et ne ferme pas', async () => {
    const onFermer = await ouvrir()
    await corriger('Autre texte')
    mockInvoke.mockRejectedValueOnce('Disque plein')
    fireEvent.click(screen.getByRole('button', { name: 'Enregistrer' }))
    expect(await screen.findByRole('alert')).toHaveTextContent('Disque plein')
    expect(onFermer).not.toHaveBeenCalled()
  })

  it('« Revenir au texte d’origine » n’apparaît que s’il existe une version brute, avec confirmation', async () => {
    original = true
    await ouvrir()
    fireEvent.click(screen.getByRole('button', { name: 'Revenir au texte d’origine' }))
    expect(mockInvoke).not.toHaveBeenCalledWith('transcription_revenir', expect.anything())
    fireEvent.click(within(screen.getByRole('alertdialog')).getByRole('button', { name: 'Revenir au texte d’origine' }))
    await waitFor(() =>
      expect(mockInvoke).toHaveBeenCalledWith('transcription_revenir', { projet: 'Clients/Nova', source: 'sources/formation.mp4' }),
    )
    await waitFor(() => expect(screen.queryByRole('button', { name: 'Revenir au texte d’origine' })).not.toBeInTheDocument())
  })

  it('Ctrl+F ouvre la recherche et compte les paragraphes', async () => {
    await ouvrir()
    fireEvent.keyDown(screen.getByRole('dialog'), { key: 'f', ctrlKey: true })
    const champ = screen.getByRole('searchbox', { name: 'Chercher dans la transcription' })
    await userEvent.type(champ, 'formation')
    expect(screen.getByText('1 paragraphe')).toBeInTheDocument()
  })
})
