import { describe, expect, it } from 'vitest'
import type { Carte, EntreeDiscussion } from '../../../types'
import {
  ajouterCarte,
  appliquerEvenement,
  avecCartesEnAttente,
  depuisHistorique,
  regrouperActions,
  reponduCarte,
  resumeActions,
  retirerCarte,
  terminerTour,
  type Fil,
} from './fil'
import { analyserBlocs, analyserEnLigne } from './analyseMarkdown'

const CARTE: Carte = {
  id: 'c1',
  contenu: { type: 'plan', contenu: { titre: 'Plan', note: null, etapes: [{ libelle: 'A', duree_s: null, cochee: true }] } },
}

describe('réduction du fil', () => {
  it('regroupe les morceaux de texte en un seul message', () => {
    let fil: Fil = []
    fil = appliquerEvenement(fil, { type: 'texte', morceau: 'Bon' })
    fil = appliquerEvenement(fil, { type: 'texte', morceau: 'jour' })
    expect(fil).toHaveLength(1)
    expect(fil[0]).toMatchObject({ sorte: 'agent', texte: 'Bonjour' })
  })

  it('ouvre un nouveau message après un outil, et ignore les pensées', () => {
    let fil: Fil = []
    fil = appliquerEvenement(fil, { type: 'texte', morceau: 'Avant' })
    fil = appliquerEvenement(fil, { type: 'pensee', morceau: 'hmm' })
    fil = appliquerEvenement(fil, { type: 'outil', id: 'o1', titre: 'Lire', genre: 'lire', statut: 'en_cours', chemins: [] })
    fil = appliquerEvenement(fil, { type: 'texte', morceau: 'Après' })
    expect(fil.map((l) => l.sorte)).toEqual(['agent', 'outil', 'agent'])
  })

  it('crée un outil puis le met à jour', () => {
    let fil: Fil = []
    fil = appliquerEvenement(fil, { type: 'outil', id: 'o1', titre: 'Lire', genre: 'lire', statut: 'en_cours', chemins: [] })
    fil = appliquerEvenement(fil, { type: 'outil_maj', id: 'o1', statut: 'fait', titre: null, chemins: null, sortie: 'ok' })
    expect(fil).toHaveLength(1)
    expect(fil[0]).toMatchObject({ sorte: 'outil', statut: 'fait', titre: 'Lire', sortie: 'ok' })
    expect(appliquerEvenement(fil, { type: 'outil_maj', id: 'inconnu', statut: 'fait', titre: null, chemins: null, sortie: null })).toBe(fil)
  })

  it('insère puis retire une carte (expirée), sans toucher une carte répondue', () => {
    let fil = ajouterCarte([], CARTE)
    expect(ajouterCarte(fil, CARTE)).toHaveLength(1)
    expect(retirerCarte(fil, 'c1')[0]).toMatchObject({ etat: 'expiree' })
    fil = reponduCarte(fil, 'c1', { type: 'plan', reponse: { validee: true, etapes_gardees: [0], remarque: null, retouches: [] } })
    expect(retirerCarte(fil, 'c1')[0]).toMatchObject({ etat: 'repondue' })
  })

  it('termine le tour : cartes expirées, ligne pour annule/refus, rien pour termine', () => {
    const fil = ajouterCarte([], CARTE)
    expect(terminerTour(fil, 'termine')).toHaveLength(1)
    const fin = terminerTour(fil, 'annule')
    expect(fin[0]).toMatchObject({ etat: 'expiree' })
    expect(fin[1]).toMatchObject({ sorte: 'fin', fin: 'annule' })
  })

  it("reconstruit l'historique : carte sans réponse expirée, remise en attente par le statut", () => {
    const entrees: EntreeDiscussion[] = [
      { quand: 'x', contenu: { type: 'personne', texte: 'Salut' } },
      { quand: 'x', contenu: { type: 'agent', texte: 'Coucou' } },
      { quand: 'x', contenu: { type: 'carte', carte: CARTE, reponse: null } },
    ]
    const fil = depuisHistorique(entrees)
    expect(fil.map((l) => l.sorte)).toEqual(['personne', 'agent', 'carte'])
    expect(fil[2]).toMatchObject({ etat: 'expiree' })
    expect(avecCartesEnAttente(fil, [CARTE])[2]).toMatchObject({ etat: 'en_attente' })
    const autre: Carte = { ...CARTE, id: 'c2' }
    expect(avecCartesEnAttente(fil, [autre])).toHaveLength(4)
  })
})

describe('Markdown simple', () => {
  it('sépare paragraphes, listes et code', () => {
    const blocs = analyserBlocs('Intro\n\n- un\n- deux\n\n1. a\n2. b\n\n```\nx = 1\n```')
    expect(blocs.map((b) => b.type)).toEqual(['paragraphe', 'liste', 'liste', 'code'])
    expect(blocs[1]).toMatchObject({ ordonnee: false, elements: ['un', 'deux'] })
    expect(blocs[3]).toMatchObject({ texte: 'x = 1' })
  })

  it('repère le gras et le code en ligne, laisse le reste tel quel', () => {
    expect(analyserEnLigne('un **gras** et `code` <b>x</b>')).toEqual([
      { type: 'texte', texte: 'un ' },
      { type: 'gras', texte: 'gras' },
      { type: 'texte', texte: ' et ' },
      { type: 'code', texte: 'code' },
      { type: 'texte', texte: ' <b>x</b>' },
    ])
    expect(analyserEnLigne('**pas fini')).toEqual([{ type: 'texte', texte: '**pas fini' }])
  })
})

describe('regroupement des actions', () => {
  const outil = (id: string, statut: 'en_cours' | 'fait' | 'echec' = 'fait') => ({
    type: 'outil' as const,
    id,
    titre: `Outil ${id}`,
    genre: 'lire' as const,
    statut,
    chemins: [],
  })

  it('regroupe une suite continue, que le texte ou une carte coupe', () => {
    let fil: Fil = []
    fil = appliquerEvenement(fil, outil('a'))
    fil = appliquerEvenement(fil, outil('b'))
    fil = appliquerEvenement(fil, { type: 'plan', entrees: [{ texte: 'x', statut: 'fait' }] })
    fil = appliquerEvenement(fil, { type: 'texte', morceau: 'Voilà' })
    fil = appliquerEvenement(fil, outil('c'))
    fil = ajouterCarte(fil, CARTE)
    fil = appliquerEvenement(fil, outil('d'))
    const els = regrouperActions(fil)
    expect(els.map((e) => e.sorte)).toEqual(['actions', 'agent', 'actions', 'carte', 'actions'])
    expect(els[0].sorte === 'actions' && els[0].lignes).toHaveLength(3)
  })

  it('compte, signale ce qui tourne et les échecs', () => {
    let fil: Fil = []
    fil = appliquerEvenement(fil, outil('a'))
    fil = appliquerEvenement(fil, outil('b', 'echec'))
    fil = appliquerEvenement(fil, outil('c', 'en_cours'))
    fil = appliquerEvenement(fil, outil('d'))
    const g = regrouperActions(fil)[0]
    if (g.sorte !== 'actions') throw new Error('groupe attendu')
    expect(resumeActions(g.lignes)).toEqual({ texte: '4 actions · 1 échec · en cours…', enCours: true, echecs: 1 })
    expect(resumeActions(g.lignes.slice(0, 1)).texte).toBe('1 action')
  })
})

describe('cartes des marques dans le fil', () => {
  it('garde la réponse à une règle ou à des écarts', () => {
    const regle: Carte = { id: 'r1', contenu: { type: 'regle', contenu: { texte: 'Jamais de rouge' } } }
    const ecarts: Carte = { id: 'e1', contenu: { type: 'ecarts', contenu: { ecarts: [], fichiers_controles: [] } } }
    let fil: Fil = ajouterCarte(ajouterCarte([], regle), ecarts)
    fil = reponduCarte(fil, 'r1', { type: 'regle', reponse: { retenue: true, texte: null } })
    fil = reponduCarte(fil, 'e1', { type: 'ecarts', reponse: { rendre_quand_meme: false } })
    expect(fil).toMatchObject([
      { sorte: 'carte', etat: 'repondue', reponse: { type: 'regle' } },
      { sorte: 'carte', etat: 'repondue', reponse: { type: 'ecarts' } },
    ])
  })
})
