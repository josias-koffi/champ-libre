import { beforeEach, describe, expect, it, vi } from 'vitest'
import { render, screen, waitFor } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { invoke } from '@tauri-apps/api/core'
import type { Entree } from '../../types'
import { source } from './sources/fabrique'
import { TiroirFichiers } from './TiroirFichiers'

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }))

const fichier = (nom: string): Entree => ({
  nom,
  chemin_relatif: `Clients/P/sources/${nom}`,
  genre: 'fichier',
  taille: 1024,
  modifie_ms: null,
}) as Entree

const fait = { etat: 'fait' } as const
const infos = { duree: 4324, largeur: 1920, hauteur: 1080, images_par_seconde: 25, a_audio: true, codec_video: 'h264', rotation: 0 }

beforeEach(() => {
  vi.mocked(invoke).mockReset()
  vi.mocked(invoke).mockResolvedValue([fichier('formation.mp4'), fichier('encours.mp4'), fichier('notes.txt')])
})

function monter(onCorriger = vi.fn()) {
  render(
    <TiroirFichiers
      racine="Clients/P"
      sous="sources"
      onSousChange={vi.fn()}
      version={0}
      nomProjet="P"
      onCorriger={onCorriger}
      sources={[
        source('sources/formation.mp4', { infos, import: fait, proxy: fait, transcription: fait }),
        source('sources/encours.mp4', { import: fait, transcription: { etat: 'en_cours', fraction: 0.2 } }),
      ]}
    />,
  )
  return onCorriger
}

describe('TiroirFichiers : sources', () => {
  it('montre la durée et la marque d’état des sources', async () => {
    monter()
    await screen.findByText('formation.mp4')
    expect(screen.getByText('1:12:04')).toBeInTheDocument()
    expect(screen.getByRole('img', { name: 'Transcrite' })).toBeInTheDocument()
    expect(screen.getByRole('img', { name: 'Transcription en cours' })).toBeInTheDocument()
  })

  it('propose « Corriger le texte » seulement quand la transcription est faite', async () => {
    const onCorriger = monter()
    await waitFor(() => expect(screen.getAllByRole('button', { name: /Corriger le texte/ })).toHaveLength(1))
    await userEvent.click(screen.getByRole('button', { name: 'Corriger le texte de formation.mp4' }))
    expect(onCorriger).toHaveBeenCalledWith('sources/formation.mp4')
  })
})
