import { describe, expect, it } from 'vitest'
import { estSousOuEgal, joindre, reagirAEvenement } from './evenements'
import { dateRelative, tailleLisible } from './format'

const P = 'Clients/Nova/Formation'

describe('estSousOuEgal et joindre', () => {
  it('compare par segments entiers', () => {
    expect(estSousOuEgal('a/b', 'a')).toBe(true)
    expect(estSousOuEgal('a', 'a')).toBe(true)
    expect(estSousOuEgal('ab', 'a')).toBe(false)
    expect(estSousOuEgal('a', 'a/b')).toBe(false)
    expect(estSousOuEgal('x', '')).toBe(true)
  })
  it('joint les chemins', () => {
    expect(joindre('', 'a')).toBe('a')
    expect(joindre('a', '')).toBe('a')
    expect(joindre('a', 'b/c')).toBe('a/b/c')
  })
})

describe('reagirAEvenement', () => {
  it('rescanner', () => {
    expect(reagirAEvenement({ type: 'rescanner' }, P, P).action).toBe('rescanner')
  })
  it('projet_modifie : seulement le projet ouvert', () => {
    expect(reagirAEvenement({ type: 'projet_modifie', chemin_projet: P }, P, P).action).toBe('relire_projet')
    expect(reagirAEvenement({ type: 'projet_modifie', chemin_projet: 'Autre' }, P, P).action).toBe('aucune')
  })
  it('cree / supprime sous le dossier affiché : relire le tiroir', () => {
    expect(reagirAEvenement({ type: 'cree', chemin: `${P}/a.mp4` }, P, P).action).toBe('relire_tiroir')
    expect(reagirAEvenement({ type: 'supprime', chemin: `${P}/sous/a.mp4` }, P, `${P}/sous`).action).toBe('relire_tiroir')
  })
  it('hors du projet ou hors du dossier affiché : rien', () => {
    expect(reagirAEvenement({ type: 'cree', chemin: 'Clients/Nova/Autre/a.mp4' }, P, P).action).toBe('aucune')
    expect(reagirAEvenement({ type: 'cree', chemin: `${P}-bis/a` }, P, P).action).toBe('aucune')
  })
  it('un sous-dossier qui change alors qu’on est ailleurs : on relit quand même s’il contient le dossier affiché', () => {
    expect(reagirAEvenement({ type: 'supprime', chemin: `${P}/sous` }, P, `${P}/sous/deep`).action).toBe('relire_tiroir')
    expect(reagirAEvenement({ type: 'cree', chemin: `${P}/ailleurs/x` }, P, `${P}/sous`).action).toBe('aucune')
  })
  it('supprime le projet ou un parent : disparu', () => {
    expect(reagirAEvenement({ type: 'supprime', chemin: P }, P, P).action).toBe('disparu')
    expect(reagirAEvenement({ type: 'supprime', chemin: 'Clients' }, P, P).action).toBe('disparu')
  })
  it('renomme le projet ou un parent : nouveau chemin', () => {
    expect(reagirAEvenement({ type: 'renomme', de: P, vers: 'Clients/Nova/Onboarding' }, P, P)).toEqual({
      action: 'deplace',
      nouveau: 'Clients/Nova/Onboarding',
    })
    expect(reagirAEvenement({ type: 'renomme', de: 'Clients', vers: 'Archives' }, P, P)).toEqual({
      action: 'deplace',
      nouveau: 'Archives/Nova/Formation',
    })
  })
  it('renomme un fichier du dossier affiché : relire le tiroir ; ailleurs : rien', () => {
    expect(reagirAEvenement({ type: 'renomme', de: `${P}/a`, vers: `${P}/b` }, P, P).action).toBe('relire_tiroir')
    expect(reagirAEvenement({ type: 'renomme', de: 'X/a', vers: 'X/b' }, P, P).action).toBe('aucune')
  })
  it('un projet à la racine (chemin vide) ne disparaît pas pour un événement quelconque', () => {
    expect(reagirAEvenement({ type: 'supprime', chemin: 'a' }, '', '').action).toBe('relire_tiroir')
  })
})

describe('format', () => {
  it('taille lisible', () => {
    expect(tailleLisible(null)).toBe('')
    expect(tailleLisible(800)).toBe('800 o')
    expect(tailleLisible(1536)).toBe('1,5 Ko')
    expect(tailleLisible(5 * 1024 * 1024)).toBe('5 Mo')
    expect(tailleLisible(120 * 1024)).toBe('120 Ko')
  })
  it('date relative', () => {
    const now = 1_000_000_000_000
    expect(dateRelative(null, now)).toBe('')
    expect(dateRelative(now - 5_000, now)).toBe('à l’instant')
    expect(dateRelative(now - 5 * 60_000, now)).toBe('il y a 5 min')
    expect(dateRelative(now - 3 * 3_600_000, now)).toBe('il y a 3 h')
    expect(dateRelative(now - 30 * 3_600_000, now)).toBe('hier')
    expect(dateRelative(now - 4 * 86_400_000, now)).toBe('il y a 4 j')
  })
})
