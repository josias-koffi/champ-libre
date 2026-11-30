import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { render, screen, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import type { Version } from '../../../types'
import { dateVersion } from './dateVersion'
import { TiroirVersions, type TiroirVersionsProps } from './TiroirVersions'

const MAINTENANT = new Date(2026, 10, 28, 15, 0, 0)
const il_y_a = (ms: number) => new Date(MAINTENANT.getTime() - ms).toISOString()

const V1: Version = {
  numero: 1,
  cree_le: new Date(2026, 10, 27, 14, 2).toISOString(),
  origine: 'rendu',
  note: 'Premier jet',
  fichiers: [
    { format: '16:9', fichier: '16x9.mp4' },
    { format: '9:16', fichier: '9x16.mp4' },
  ],
}
const V2: Version = {
  numero: 2,
  cree_le: il_y_a(5 * 60_000),
  origine: 'sauvegarde',
  note: 'avant le retour à la v1',
  fichiers: [],
}
const V3: Version = { numero: 3, cree_le: il_y_a(10_000), origine: 'rendu', fichiers: [{ format: '1:1', fichier: '1x1.mp4' }] }

function monter(p: Partial<TiroirVersionsProps> = {}) {
  const props: TiroirVersionsProps = {
    versions: [V1, V3, V2],
    essais: [],
    onLire: vi.fn(),
    onRevenir: vi.fn().mockResolvedValue(undefined),
    onOuvrirDossier: vi.fn(),
    ...p,
  }
  render(<TiroirVersions {...props} />)
  return props
}

beforeEach(() => {
  vi.useFakeTimers({ toFake: ['Date'] })
  vi.setSystemTime(MAINTENANT)
})
afterEach(() => vi.useRealTimers())

describe('dateVersion', () => {
  it('formule les dates en français', () => {
    expect(dateVersion(il_y_a(10_000), MAINTENANT)).toBe('à l’instant')
    expect(dateVersion(il_y_a(5 * 60_000), MAINTENANT)).toBe('il y a 5 min')
    expect(dateVersion(new Date(2026, 10, 28, 9, 30).toISOString(), MAINTENANT)).toBe('aujourd’hui à 09:30')
    expect(dateVersion(V1.cree_le, MAINTENANT)).toBe('hier à 14:02')
    expect(dateVersion(new Date(2026, 10, 12, 8, 5).toISOString(), MAINTENANT)).toMatch(/^12 nov\.? à 08:05$/)
  })
})

describe('TiroirVersions', () => {
  it('liste la version la plus récente en haut, avec dates relatives', () => {
    monter()
    const items = within(screen.getByRole('list', { name: 'Versions' })).getAllByRole('listitem')
    expect(items.map((li) => li.getAttribute('aria-label'))).toEqual(['Version 3', 'Version 2', 'Version 1'])
    expect(within(items[0]).getByText('à l’instant')).toBeInTheDocument()
    expect(within(items[1]).getByText('il y a 5 min')).toBeInTheDocument()
    expect(within(items[2]).getByText('hier à 14:02')).toBeInTheDocument()
    expect(within(items[2]).getByText('Premier jet')).toBeInTheDocument()
  })

  it('marque la sauvegarde et la version courante', () => {
    monter({ versionCourante: 3 })
    const v2 = screen.getByRole('listitem', { name: 'Version 2' })
    expect(within(v2).getByText('sauvegarde')).toBeInTheDocument()
    expect(within(v2).getByText('avant le retour à la v1')).toBeInTheDocument()
    expect(within(screen.getByRole('listitem', { name: 'Version 3' })).getByText('en cours')).toBeInTheDocument()
    expect(within(screen.getByRole('listitem', { name: 'Version 1' })).queryByText('sauvegarde')).toBeNull()
  })

  it('lit un format rendu', async () => {
    const p = monter({ enLecture: 'rendus/v1/9x16.mp4' })
    const v1 = screen.getByRole('listitem', { name: 'Version 1' })
    await userEvent.click(within(v1).getByRole('button', { name: 'Lire en 16:9' }))
    expect(p.onLire).toHaveBeenCalledWith('rendus/v1/16x9.mp4')
    expect(within(v1).getByRole('button', { name: 'Lire en 9:16' })).toHaveAttribute('aria-pressed', 'true')
  })

  it('demande confirmation puis appelle onRevenir avec le bon numéro', async () => {
    const p = monter()
    const v1 = screen.getByRole('listitem', { name: 'Version 1' })
    await userEvent.click(within(v1).getByRole('button', { name: 'Revenir à cette version' }))
    expect(p.onRevenir).not.toHaveBeenCalled()
    expect(
      within(v1).getByText('La composition actuelle sera gardée comme une nouvelle version, rien n’est perdu.'),
    ).toBeInTheDocument()
    await userEvent.click(within(v1).getByRole('button', { name: 'Revenir à la v1' }))
    expect(p.onRevenir).toHaveBeenCalledExactlyOnceWith(1)
    expect(await screen.findByRole('status')).toHaveTextContent('Retour à la v1 fait')
  })

  it('annule la confirmation', async () => {
    const p = monter()
    const v1 = screen.getByRole('listitem', { name: 'Version 1' })
    await userEvent.click(within(v1).getByRole('button', { name: 'Revenir à cette version' }))
    await userEvent.click(within(v1).getByRole('button', { name: 'Annuler' }))
    expect(p.onRevenir).not.toHaveBeenCalled()
    expect(within(v1).getByRole('button', { name: 'Revenir à cette version' })).toBeInTheDocument()
  })

  it('occupe le bouton pendant l’appel puis affiche l’erreur sur la ligne', async () => {
    let echec!: (e: Error) => void
    const onRevenir = vi.fn(() => new Promise<void>((_, rej) => (echec = rej)))
    monter({ onRevenir })
    const v1 = screen.getByRole('listitem', { name: 'Version 1' })
    await userEvent.click(within(v1).getByRole('button', { name: 'Revenir à cette version' }))
    await userEvent.click(within(v1).getByRole('button', { name: 'Revenir à la v1' }))
    expect(within(v1).getByRole('button', { name: 'Retour en cours…' })).toBeDisabled()
    echec(new Error('Disque plein'))
    expect(await within(v1).findByRole('alert')).toHaveTextContent('Disque plein')
    expect(within(v1).getByRole('button', { name: 'Revenir à la v1' })).toBeEnabled()
    expect(within(screen.getByRole('listitem', { name: 'Version 3' })).queryByRole('alert')).toBeNull()
  })

  it('replie les essais par défaut et les lit', async () => {
    const p = monter({
      essais: [
        { fichier: 'rendus/essais/a.mp4', cree_le: il_y_a(60_000), format: '16:9' },
        { fichier: 'rendus/essais/b.mp4', cree_le: il_y_a(3_600_000 * 30), format: '9:16' },
      ],
    })
    const bascule = screen.getByRole('button', { name: /Essais/ })
    expect(bascule).toHaveAttribute('aria-expanded', 'false')
    expect(screen.queryByRole('list', { name: 'Essais' })).toBeNull()
    await userEvent.click(bascule)
    expect(bascule).toHaveAttribute('aria-expanded', 'true')
    const liste = screen.getByRole('list', { name: 'Essais' })
    expect(within(liste).getAllByRole('listitem')).toHaveLength(2)
    await userEvent.click(within(liste).getByRole('button', { name: 'Lire en 16:9' }))
    expect(p.onLire).toHaveBeenCalledWith('rendus/essais/a.mp4')
    await userEvent.click(bascule)
    expect(screen.queryByRole('list', { name: 'Essais' })).toBeNull()
  })

  it('ouvre le dossier d’une version', async () => {
    const p = monter()
    await userEvent.click(screen.getByRole('button', { name: 'Ouvrir le dossier de la v2' }))
    expect(p.onOuvrirDossier).toHaveBeenCalledWith('rendus/v2')
  })

  it('affiche l’état vide, sans section d’essais', () => {
    monter({ versions: [], essais: [] })
    expect(screen.getByText('Aucune version pour l’instant. Le premier rendu complet créera la v1.')).toBeInTheDocument()
    expect(screen.queryByRole('button', { name: /Essais/ })).toBeNull()
  })

  it('montre discrètement les annexes et les avertissements d’une version', () => {
    monter({
      versions: [
        { ...V3, annexes: ['1x1.srt', 'transcriptions/a.txt'], avertissements: ['sous-titres partiels : sources/x.mp4 n’est pas transcrite'] },
        V1,
      ],
    })
    const v3 = screen.getByRole('listitem', { name: 'Version 3' })
    expect(within(v3).getByRole('list', { name: 'Autres fichiers de la v3' })).toHaveTextContent('1x1.srt')
    expect(within(v3).getByRole('list', { name: 'À savoir sur la v3' })).toHaveTextContent('sous-titres partiels')
    const v1 = screen.getByRole('listitem', { name: 'Version 1' })
    expect(within(v1).queryByRole('list', { name: /À savoir/ })).toBeNull()
  })

  it('liste les images à part, sans bouton de lecture', () => {
    monter({
      versions: [
        {
          numero: 4,
          cree_le: il_y_a(5_000),
          origine: 'rendu',
          fichiers: [
            { format: '16:9', fichier: '16x9.mp4' },
            { format: '1:1', fichier: 'image.png' },
            { format: '4:5', fichier: 'carrousel/01.png' },
            { format: '4:5', fichier: 'carrousel/02.png' },
          ],
        },
      ],
    })
    const v4 = screen.getByRole('listitem', { name: 'Version 4' })
    expect(within(v4).getAllByRole('button', { name: /^Lire en/ })).toHaveLength(1)
    const images = within(v4).getByRole('list', { name: 'Images de la v4' })
    expect(within(images).getAllByRole('listitem').map((li) => li.textContent)).toEqual(['image.png', 'carrousel/01.png', 'carrousel/02.png'])
  })
})
