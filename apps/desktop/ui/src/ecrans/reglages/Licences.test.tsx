import { beforeEach, describe, expect, it, vi } from 'vitest'
import { render, screen, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { invoke } from '@tauri-apps/api/core'
import type { Licence } from '../../types'
import { Licences } from './Licences'

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }))

const liste: Licence[] = [
  { nom: 'Champ Libre', version: '', licence: 'AGPL-3.0', groupe: 'app', fichier: 'app/champ-libre-LICENSE.txt' },
  { nom: 'serde', version: '1.0.0', licence: 'MIT OR Apache-2.0', groupe: 'app', fichier: 'app/serde@1.0.0.txt' },
  { nom: 'react', version: '19.0.0', licence: 'MIT', groupe: 'interface', fichier: 'interface/react@19.0.0.txt' },
  { nom: 'hyperframes', version: '0.9.104', licence: 'Apache-2.0', groupe: 'embarque', fichier: 'embarque/hyperframes@0.9.104.txt' },
  { nom: 'FFmpeg', version: '9.0.2', licence: 'GPL-3.0-or-later (programme séparé)', groupe: 'telecharge', fichier: 'telecharge/FFmpeg@9.0.2.txt' },
]

let reponse: Licence[] | Error

beforeEach(() => {
  reponse = liste
  vi.mocked(invoke).mockReset()
  vi.mocked(invoke).mockImplementation(async (commande: string, args?: unknown) => {
    if (commande === 'licences_lire') {
      if (reponse instanceof Error) throw reponse.message
      return reponse
    }
    if (commande === 'licence_texte') return `Texte de ${(args as { fichier: string }).fichier}`
    return undefined
  })
})

describe('Licences', () => {
  it('annonce la licence de Champ Libre puis liste les composants par groupe', async () => {
    render(<Licences />)
    expect(await screen.findByRole('region', { name: /Application/ })).toBeInTheDocument()
    expect(screen.getByText(/GNU Affero General Public License version 3/)).toBeInTheDocument()
    expect(screen.getByRole('region', { name: /Interface/ })).toBeInTheDocument()
    expect(screen.getByRole('region', { name: /Joints à l’installeur/ })).toBeInTheDocument()
    const tel = screen.getByRole('region', { name: /Téléchargés au premier usage/ })
    expect(within(tel).getByText('GPL-3.0-or-later (programme séparé)')).toBeInTheDocument()
    // Champ Libre n'apparaît pas dans la liste des crates.
    expect(within(screen.getByRole('region', { name: /Application/ })).queryByText('Champ Libre')).toBeNull()
  })

  it('cherche par nom ou par licence, sans tenir compte des accents ni de la casse', async () => {
    const user = userEvent.setup()
    render(<Licences />)
    await screen.findByText('serde 1.0.0')
    await user.type(screen.getByRole('searchbox'), 'APACHE')
    expect(screen.getByText('hyperframes 0.9.104')).toBeInTheDocument()
    expect(screen.getByText('serde 1.0.0')).toBeInTheDocument()
    expect(screen.queryByText('react 19.0.0')).toBeNull()
    await user.clear(screen.getByRole('searchbox'))
    await user.type(screen.getByRole('searchbox'), 'zzz')
    expect(screen.getByText('Aucun composant ne correspond.')).toBeInTheDocument()
  })

  it('lit le texte au clic, et le referme', async () => {
    const user = userEvent.setup()
    render(<Licences />)
    await user.click(await screen.findByRole('button', { name: 'react 19.0.0' }))
    const texte = await screen.findByRole('region', { name: 'Texte de la licence : react' })
    expect(texte).toHaveTextContent('Texte de interface/react@19.0.0.txt')
    expect(vi.mocked(invoke)).toHaveBeenCalledWith('licence_texte', { fichier: 'interface/react@19.0.0.txt' })
    await user.click(within(texte).getByRole('button', { name: 'Fermer' }))
    expect(screen.queryByRole('region', { name: /Texte de la licence/ })).toBeNull()
  })

  it('lit la licence de Champ Libre', async () => {
    const user = userEvent.setup()
    render(<Licences />)
    await user.click(await screen.findByRole('button', { name: 'Lire la licence de Champ Libre' }))
    expect(await screen.findByRole('region', { name: 'Texte de la licence : Champ Libre' })).toHaveTextContent('app/champ-libre-LICENSE.txt')
  })

  it('liste vide : les licences sont jointes à l’installeur', async () => {
    reponse = []
    render(<Licences />)
    expect(await screen.findByText('Les licences sont jointes à l’installeur.')).toBeInTheDocument()
    expect(screen.queryByRole('searchbox')).toBeNull()
  })

  it('affiche l’erreur de lecture', async () => {
    reponse = new Error('Lecture impossible')
    render(<Licences />)
    expect(await screen.findByRole('alert')).toHaveTextContent('Lecture impossible')
  })
})
