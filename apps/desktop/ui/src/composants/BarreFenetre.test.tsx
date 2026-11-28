import { beforeEach, describe, expect, it, vi } from 'vitest'
import { act, render, screen } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { BarreFenetre } from './BarreFenetre'
import { detecterSysteme, estMac } from './systeme'

const fenetre = vi.hoisted(() => ({
  minimize: vi.fn(async () => {}),
  toggleMaximize: vi.fn(async () => {}),
  close: vi.fn(async () => {}),
  isMaximized: vi.fn(async () => false),
  // eslint-disable-next-line @typescript-eslint/no-unused-vars
  onResized: vi.fn(async (_cb: () => void) => () => {}),
}))
vi.mock('@tauri-apps/api/window', () => ({ getCurrentWindow: () => fenetre }))

beforeEach(() => {
  for (const f of Object.values(fenetre)) f.mockClear()
  fenetre.isMaximized.mockImplementation(async () => false)
})

describe('détection du système', () => {
  it('reconnaît macOS, Windows et Linux', () => {
    expect(detecterSysteme('Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15')).toBe('mac')
    expect(detecterSysteme('Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 Edg/120')).toBe('windows')
    expect(detecterSysteme('Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/605.1.15')).toBe('linux')
    expect(detecterSysteme('')).toBe('linux')
    expect(estMac('Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7)')).toBe(true)
    expect(estMac('Mozilla/5.0 (X11; Linux x86_64)')).toBe(false)
  })
})

describe('BarreFenetre', () => {
  it('toute la bande est une zone de glisser, sans rien d’autre que les boutons', () => {
    const { container } = render(<BarreFenetre mac={false} />)
    expect(container.firstElementChild).toHaveAttribute('data-tauri-drag-region', 'deep')
    expect(container.textContent).toBe('')
    for (const b of screen.getAllByRole('button')) expect(b).not.toHaveAttribute('data-tauri-drag-region')
  })

  it('les boutons appellent réduire, agrandir et fermer', async () => {
    const u = userEvent.setup()
    render(<BarreFenetre mac={false} />)
    await u.click(screen.getByRole('button', { name: 'Réduire' }))
    expect(fenetre.minimize).toHaveBeenCalledTimes(1)
    await u.click(screen.getByRole('button', { name: 'Agrandir' }))
    expect(fenetre.toggleMaximize).toHaveBeenCalledTimes(1)
    await u.click(screen.getByRole('button', { name: 'Fermer la fenêtre' }))
    expect(fenetre.close).toHaveBeenCalledTimes(1)
  })

  it('l’icône suit l’état agrandi, relu à chaque redimensionnement', async () => {
    fenetre.isMaximized.mockImplementation(async () => true)
    render(<BarreFenetre mac={false} />)
    expect(await screen.findByRole('button', { name: 'Restaurer' })).toBeInTheDocument()
    expect(fenetre.onResized).toHaveBeenCalled()

    fenetre.isMaximized.mockImplementation(async () => false)
    await act(async () => {
      fenetre.onResized.mock.calls[0][0]()
    })
    expect(await screen.findByRole('button', { name: 'Agrandir' })).toBeInTheDocument()
  })

  it('se désabonne au démontage', async () => {
    const off = vi.fn()
    fenetre.onResized.mockImplementation(async () => off)
    const { unmount } = render(<BarreFenetre mac={false} />)
    await act(async () => {})
    unmount()
    expect(off).toHaveBeenCalled()
  })

  it('sous macOS : pas de boutons (les pastilles natives sont posées dans la bande), toujours à glisser', () => {
    const { container } = render(<BarreFenetre mac />)
    expect(screen.queryByRole('button')).not.toBeInTheDocument()
    expect(container.firstElementChild).toHaveAttribute('data-tauri-drag-region', 'deep')
    expect(container.firstElementChild).toHaveAttribute('data-systeme', 'mac')
  })
})
