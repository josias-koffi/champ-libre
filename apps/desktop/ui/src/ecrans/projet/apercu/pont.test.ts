import { describe, expect, it, vi } from 'vitest'
import { envoyerCommande, lireMessage, origineDe, urlHote } from './pont'
import { timecode } from './timecode'

const ORIGINE = 'http://127.0.0.1:4000'

function fenetre(): Window {
  return { postMessage: vi.fn() } as unknown as Window
}

describe('timecode', () => {
  it('s’écrit hh:mm:ss:ii à 30 images par seconde', () => {
    expect(timecode(0)).toBe('00:00:00:00')
    expect(timecode(12.27)).toBe('00:00:12:08')
    expect(timecode(3725.5)).toBe('01:02:05:15')
    expect(timecode(59.999)).toBe('00:00:59:29')
  })
  it('borne les valeurs absurdes', () => {
    expect(timecode(-4)).toBe('00:00:00:00')
    expect(timecode(Number.NaN)).toBe('00:00:00:00')
    expect(timecode(Infinity)).toBe('00:00:00:00')
  })
})

describe('urlHote', () => {
  it('porte la composition, l’origine de la fenêtre et la reprise', () => {
    const u = new URL(urlHote(`${ORIGINE}/jeton/lecteur/champ-hote.html`, `${ORIGINE}/jeton/p-1/scenes/index.html`, 'tauri://localhost', 12.5))
    expect(u.origin).toBe(ORIGINE)
    expect(u.searchParams.get('composition')).toBe(`${ORIGINE}/jeton/p-1/scenes/index.html`)
    expect(u.searchParams.get('parent')).toBe('tauri://localhost')
    expect(u.searchParams.get('t')).toBe('12.500')
  })
  it('n’ajoute pas de reprise à zéro', () => {
    const u = new URL(urlHote(`${ORIGINE}/j/lecteur/champ-hote.html`, `${ORIGINE}/c`, 'http://localhost:1420'))
    expect(u.searchParams.has('t')).toBe(false)
  })
})

describe('lireMessage : seul l’hôte, depuis sa fenêtre et son origine, est cru', () => {
  const hote = fenetre()
  const m = (data: unknown, over: Partial<{ origin: string; source: unknown }> = {}) =>
    lireMessage({ origin: ORIGINE, source: hote, data, ...over }, hote, ORIGINE)

  it('accepte les retours de la page hôte', () => {
    expect(m({ champ: 'hote', type: 'pret', duree: 42 })).toEqual({ type: 'pret', duree: 42 })
    expect(m({ champ: 'hote', type: 'temps', t: 1.5 })).toEqual({ type: 'temps', t: 1.5 })
    expect(m({ champ: 'hote', type: 'duree', duree: 10 })).toEqual({ type: 'duree', duree: 10 })
    expect(m({ champ: 'hote', type: 'lecture', enCours: true })).toEqual({ type: 'lecture', enCours: true })
    expect(m({ champ: 'hote', type: 'fin' })).toEqual({ type: 'fin' })
    expect(m({ champ: 'hote', type: 'hote' })).toEqual({ type: 'hote' })
    expect(m({ champ: 'hote', type: 'erreur', message: 'oups' })).toEqual({ type: 'erreur', message: 'oups' })
  })

  it('refuse une autre origine', () => {
    expect(m({ champ: 'hote', type: 'fin' }, { origin: 'http://127.0.0.1:9999' })).toBeNull()
    expect(m({ champ: 'hote', type: 'fin' }, { origin: 'https://example.org' })).toBeNull()
  })

  it('refuse une autre fenêtre, même avec la bonne origine', () => {
    expect(m({ champ: 'hote', type: 'fin' }, { source: fenetre() })).toBeNull()
    expect(m({ champ: 'hote', type: 'fin' }, { source: null })).toBeNull()
    expect(lireMessage({ origin: ORIGINE, source: hote, data: { champ: 'hote', type: 'fin' } }, null, ORIGINE)).toBeNull()
  })

  it('refuse les messages mal formés ou d’un autre émetteur', () => {
    expect(m(null)).toBeNull()
    expect(m('fin')).toBeNull()
    expect(m({ type: 'fin' })).toBeNull()
    expect(m({ champ: 'autre', type: 'fin' })).toBeNull()
    expect(m({ champ: 'hote', type: 'inconnu' })).toBeNull()
    expect(m({ champ: 'hote', type: 'temps', t: 'abc' })).toBeNull()
    expect(m({ champ: 'hote', type: 'temps', t: Infinity })).toBeNull()
    expect(m({ champ: 'hote', type: 'pret' })).toBeNull()
    expect(m({ champ: 'hote', type: 'lecture', enCours: 'oui' })).toBeNull()
  })
})

describe('envoyerCommande', () => {
  it('envoie à l’origine précise de la page hôte, jamais à « * »', () => {
    const f = fenetre()
    envoyerCommande(f, ORIGINE, { type: 'aller', t: 3 })
    expect(f.postMessage).toHaveBeenCalledWith({ champ: 'hote', type: 'aller', t: 3 }, ORIGINE)
  })
  it('ne fait rien sans fenêtre', () => {
    expect(() => envoyerCommande(null, ORIGINE, { type: 'lire' })).not.toThrow()
  })
  it('déduit l’origine d’une URL', () => {
    expect(origineDe(`${ORIGINE}/jeton/lecteur/champ-hote.html?x=1`)).toBe(ORIGINE)
  })
})
