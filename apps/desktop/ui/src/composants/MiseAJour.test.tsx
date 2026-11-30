import { beforeEach, describe, expect, it, vi } from 'vitest'
import { render, screen } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { invoke } from '@tauri-apps/api/core'
import { check } from '@tauri-apps/plugin-updater'
import { relaunch } from '@tauri-apps/plugin-process'
import { MiseAJour } from './MiseAJour'

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }))
vi.mock('@tauri-apps/plugin-updater', () => ({ check: vi.fn() }))
vi.mock('@tauri-apps/plugin-process', () => ({ relaunch: vi.fn(async () => {}) }))

const downloadAndInstall = vi.fn(async () => {})
const nouvelle = { version: '0.2.0', downloadAndInstall }

beforeEach(() => {
  vi.mocked(check).mockReset()
  vi.mocked(invoke).mockReset()
  vi.mocked(relaunch).mockClear()
  downloadAndInstall.mockClear()
})

describe('MiseAJour', () => {
  it('ne vérifie rien en développement', () => {
    render(<MiseAJour verifier={false} />)
    expect(check).not.toHaveBeenCalled()
  })

  it('ne montre rien quand l’app est à jour', async () => {
    vi.mocked(check).mockResolvedValue(null)
    const { container } = render(<MiseAJour verifier />)
    await vi.waitFor(() => expect(check).toHaveBeenCalledTimes(1))
    expect(container).toBeEmptyDOMElement()
  })

  it('reste silencieux hors ligne ou en erreur', async () => {
    vi.mocked(check).mockRejectedValue(new Error('réseau'))
    const { container } = render(<MiseAJour verifier />)
    await vi.waitFor(() => expect(check).toHaveBeenCalledTimes(1))
    expect(container).toBeEmptyDOMElement()
  })

  it('propose la nouvelle version, et « Plus tard » masque le bandeau', async () => {
    vi.mocked(check).mockResolvedValue(nouvelle as never)
    render(<MiseAJour verifier />)
    expect(await screen.findByText('Nouvelle version 0.2.0')).toBeInTheDocument()
    await userEvent.click(screen.getByRole('button', { name: 'Plus tard' }))
    expect(screen.queryByRole('status')).not.toBeInTheDocument()
  })

  it('installe puis relance quand rien ne tourne', async () => {
    vi.mocked(check).mockResolvedValue(nouvelle as never)
    vi.mocked(invoke).mockResolvedValue(false)
    render(<MiseAJour verifier />)
    await userEvent.click(await screen.findByRole('button', { name: 'Installer et relancer' }))
    await vi.waitFor(() => expect(relaunch).toHaveBeenCalledTimes(1))
    expect(invoke).toHaveBeenCalledWith('travail_en_cours')
    expect(downloadAndInstall).toHaveBeenCalledTimes(1)
  })

  it('n’installe pas pendant un rendu ou une génération', async () => {
    vi.mocked(check).mockResolvedValue(nouvelle as never)
    vi.mocked(invoke).mockResolvedValue(true)
    render(<MiseAJour verifier />)
    await userEvent.click(await screen.findByRole('button', { name: 'Installer et relancer' }))
    expect(
      await screen.findByText('Un rendu est en cours : la mise à jour attendra la fin'),
    ).toBeInTheDocument()
    expect(downloadAndInstall).not.toHaveBeenCalled()
    expect(relaunch).not.toHaveBeenCalled()
  })

  it('dit l’échec de l’installation sans relancer', async () => {
    vi.mocked(check).mockResolvedValue(nouvelle as never)
    vi.mocked(invoke).mockResolvedValue(false)
    downloadAndInstall.mockRejectedValueOnce(new Error('signature'))
    render(<MiseAJour verifier />)
    await userEvent.click(await screen.findByRole('button', { name: 'Installer et relancer' }))
    expect(await screen.findByText(/n’a pas pu être installée/)).toBeInTheDocument()
    expect(relaunch).not.toHaveBeenCalled()
  })
})
