import { describe, expect, it } from 'vitest'
import type { Mot } from '../../../types/Mot'
import { aligner, diffMots, motsDuTexte, normaliser, paragraphes, repartir, timecode } from './alignement'

/** Mots d'une seconde chacun, contigus, `proba` 0.9. */
function mots(texte: string, pas = 1): Mot[] {
  return motsDuTexte(texte).map((t, i) => ({ texte: t, debut_s: i * pas, fin_s: (i + 1) * pas, proba: 0.9 }))
}
const textes = (r: { texte: string }[]) => r.map((m) => m.texte).join(' ')
const proche = (a: number, b: number) => expect(a).toBeCloseTo(b, 6)

describe('aligner', () => {
  it('texte identique : mots, temps et confiance inchangés', () => {
    const a = mots('Bonjour tout le monde.')
    const r = aligner(a, 'Bonjour tout le monde.')
    expect(r).toEqual(a.map((m) => ({ texte: m.texte, debut_s: m.debut_s, fin_s: m.fin_s, proba: 0.9 })))
  })

  it('ignore les espaces et retours à la ligne en trop', () => {
    const a = mots('un deux trois')
    expect(aligner(a, '  un\n deux\t\ttrois  ')).toHaveLength(3)
    expect(textes(aligner(a, '  un\n deux\t\ttrois  '))).toBe('un deux trois')
  })

  it('remplacement un pour un : prend les temps du mot remplacé, sans proba', () => {
    const r = aligner(mots('le chat dort'), 'le chien dort')
    expect(r[1]).toEqual({ texte: 'chien', debut_s: 1, fin_s: 2 })
    expect(r[0].proba).toBe(0.9)
    expect(r[2].proba).toBe(0.9)
  })

  it('la ponctuation fait partie du mot', () => {
    const r = aligner(mots('Salut, ça va ?'), 'Salut ça va ?')
    expect(textes(r)).toBe('Salut ça va ?')
    expect(r[0]).toEqual({ texte: 'Salut', debut_s: 0, fin_s: 1 })
    const r2 = aligner(mots('fin du monde'), 'fin du monde.')
    expect(r2[2]).toEqual({ texte: 'monde.', debut_s: 2, fin_s: 3 })
  })

  it('suppression : le mot disparaît, les voisins gardent leurs temps', () => {
    const r = aligner(mots('a b c d'), 'a c d')
    expect(r.map((m) => [m.texte, m.debut_s, m.fin_s])).toEqual([
      ['a', 0, 1],
      ['c', 2, 3],
      ['d', 3, 4],
    ])
  })

  it('suppression de plusieurs mots, du début et de la fin', () => {
    expect(aligner(mots('a b c d e'), 'c').map((m) => [m.texte, m.debut_s])).toEqual([['c', 2]])
    expect(textes(aligner(mots('a b c d e'), 'b c d'))).toBe('b c d')
  })

  it('tout supprimer donne une liste vide', () => {
    expect(aligner(mots('a b'), '   ')).toEqual([])
  })

  it('insertion au milieu sans silence : partage le temps du mot qui précède', () => {
    const r = aligner(mots('a b c'), 'a b très c')
    expect(textes(r)).toBe('a b très c')
    // « b » (1 s à 2 s) est partagé avec « très » au prorata (1 et 4 caractères).
    proche(r[1].debut_s, 1)
    proche(r[1].fin_s, 1.2)
    proche(r[2].debut_s, 1.2)
    proche(r[2].fin_s, 2)
    expect(r[3]).toMatchObject({ texte: 'c', debut_s: 2, fin_s: 3, proba: 0.9 })
    expect(r[1].proba).toBe(0.9)
    expect(r[2].proba).toBeUndefined()
  })

  it("insertion dans un silence : les mots se partagent l'intervalle", () => {
    const a: Mot[] = [
      { texte: 'avant', debut_s: 0, fin_s: 1, proba: 1 },
      { texte: 'après', debut_s: 3, fin_s: 4, proba: 1 },
    ]
    const r = aligner(a, 'avant ah oh après')
    expect(r[0].fin_s).toBe(1)
    expect(r[3].debut_s).toBe(3)
    expect([r[1].debut_s, r[1].fin_s, r[2].debut_s, r[2].fin_s]).toEqual([1, 2, 2, 3])
  })

  it('insertion en tête : partage le temps du premier mot', () => {
    const r = aligner(mots('monde'), 'bonjour monde')
    expect(r[0].debut_s).toBe(0)
    expect(r[0].fin_s).toBeCloseTo(r[1].debut_s, 9)
    expect(r[1]).toMatchObject({ texte: 'monde', fin_s: 1, proba: 0.9 })
    expect(r[1].debut_s).toBeGreaterThan(0)
  })

  it('insertion en fin : partage le temps du dernier mot', () => {
    const r = aligner(mots('a b'), 'a b c')
    expect(r[2].fin_s).toBe(2)
    expect(r[1].fin_s).toBeLessThan(2)
    expect(r[1].fin_s).toBe(r[2].debut_s)
  })

  it('bloc remplacé par plus de mots : ils se partagent tout le bloc', () => {
    const r = aligner(mots('a XX d'), 'a un deux trois d')
    expect(r).toHaveLength(5)
    expect(r[1].debut_s).toBe(1)
    expect(r[3].fin_s).toBe(2)
    expect(r[4]).toMatchObject({ texte: 'd', debut_s: 2, fin_s: 3 })
  })

  it('bloc remplacé par moins de mots', () => {
    const r = aligner(mots('a x y z d'), 'a w d')
    expect(r.map((m) => [m.texte, m.debut_s, m.fin_s])).toEqual([
      ['a', 0, 1],
      ['w', 1, 4],
      ['d', 4, 5],
    ])
  })

  it('une répétition ne se mélange pas : la dernière occurrence est supprimée', () => {
    const r = aligner(mots('non non non oui'), 'non non oui')
    expect(r.map((m) => [m.texte, m.debut_s])).toEqual([
      ['non', 0],
      ['non', 1],
      ['oui', 3],
    ])
  })

  it('un mot déplacé est supprimé puis réinséré', () => {
    const r = aligner(mots('a b c'), 'b c a')
    expect(textes(r)).toBe('b c a')
    expect(r.every((m) => m.fin_s >= m.debut_s)).toBe(true)
  })

  it('texte d’origine vide : répartit sur la durée de la source', () => {
    const r = aligner([], 'un deux', 10)
    expect(r[0].debut_s).toBe(0)
    expect(r[1].fin_s).toBe(10)
    expect(aligner([], 'un deux')[1].fin_s).toBeCloseTo(0.8)
  })

  it('les temps restent ordonnés et sans trou sur plusieurs modifications', () => {
    const a = mots('il était une fois un petit chat qui dormait sur le toit de la maison')
    const r = aligner(a, 'Il était une fois deux petits chats qui dormaient très profondément sur le toit')
    for (let i = 0; i < r.length; i++) {
      expect(r[i].fin_s).toBeGreaterThanOrEqual(r[i].debut_s)
      if (i > 0) expect(r[i].debut_s).toBeGreaterThanOrEqual(r[i - 1].debut_s - 1e-9)
    }
    expect(r[0].texte).toBe('Il')
    expect(r[0]).toMatchObject({ debut_s: 0, fin_s: 1 })
  })

  it('très grande transcription avec quelques corrections reste rapide', () => {
    const a = mots(Array.from({ length: 20000 }, (_, i) => `mot${i}`).join(' '))
    const nouveau = a.map((m) => m.texte)
    nouveau[100] = 'corrigé'
    nouveau.splice(15000, 1)
    nouveau.splice(7000, 0, 'ajout')
    const t0 = Date.now()
    const r = aligner(a, nouveau.join(' '))
    expect(Date.now() - t0).toBeLessThan(2000)
    expect(r).toHaveLength(20000)
    expect(r[100]).toEqual({ texte: 'corrigé', debut_s: 100, fin_s: 101 })
    expect(r[19999].texte).toBe('mot19999')
  })

  it('trop de différences : un seul bloc remplacé, temps conservés', () => {
    const a = mots(Array.from({ length: 3000 }, (_, i) => `a${i}`).join(' '))
    const r = aligner(a, Array.from({ length: 3000 }, (_, i) => `b${i}`).join(' '))
    expect(r).toHaveLength(3000)
    expect(r[0].debut_s).toBe(0)
    expect(r[2999].fin_s).toBeCloseTo(3000)
  })
})

describe('diffMots', () => {
  it('liste égalités, suppressions et insertions dans l’ordre', () => {
    const ops = diffMots(['a', 'b', 'c'], ['a', 'x', 'c'])
    expect(ops.map((o) => o.t).join('')).toMatch(/^=(-\+|\+-)=$/)
  })
})

describe('repartir', () => {
  it('somme exacte et ordre croissant', () => {
    const r = repartir(['a', 'bb', 'cccc'], 2, 9)
    expect(r[0].debut_s).toBe(2)
    expect(r[2].fin_s).toBe(9)
    expect(r[0].fin_s).toBe(r[1].debut_s)
  })
  it('durée nulle : tous au même instant', () => {
    expect(repartir(['a', 'b'], 5, 5).map((m) => [m.debut_s, m.fin_s])).toEqual([
      [5, 5],
      [5, 5],
    ])
  })
})

describe('paragraphes', () => {
  it('coupe vers 15 s à une fin de phrase', () => {
    const a = mots('un deux trois quatre cinq six sept huit neuf dix onze douze treize quatorze quinze. seize dix-sept dix-huit')
    const p = paragraphes(a)
    expect(p).toHaveLength(2)
    expect(p[0].mots).toHaveLength(15)
    expect(p[1].debut_s).toBe(15)
    expect(p[1].texte).toBe('seize dix-sept dix-huit')
  })
  it('ne coupe pas avant 15 s sauf long silence, et force à 30 s', () => {
    expect(paragraphes(mots('a b c d e f. g h'))).toHaveLength(1)
    const long = mots(Array.from({ length: 70 }, (_, i) => `m${i}`).join(' '))
    expect(paragraphes(long).length).toBeGreaterThan(1)
    const silence: Mot[] = [...mots('a b c d e f g'), { texte: 'après', debut_s: 20, fin_s: 21, proba: 1 }]
    expect(paragraphes(silence)).toHaveLength(2)
  })
  it('vide', () => expect(paragraphes([])).toEqual([]))
})

describe('divers', () => {
  it('timecode', () => {
    expect(timecode(0)).toBe('[00:00]')
    expect(timecode(75.9)).toBe('[01:15]')
    expect(timecode(3725)).toBe('[62:05]')
  })
  it('normaliser', () => expect(normaliser(' a \n b  ')).toBe('a b'))
})
