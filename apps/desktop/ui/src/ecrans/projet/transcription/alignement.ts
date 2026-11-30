/**
 * Alignement du texte corrigé sur les mots horodatés (lot L4, tâche L4.12).
 *
 * Fonctions pures : le texte change, les temps restent. Les sous-titres du `.srt` et les sous-titres
 * incrustés sont calculés plus tard à partir de la transcription ainsi corrigée.
 *
 * Règle :
 * 1. le nouveau texte est coupé en mots à chaque espace ou retour à la ligne ; la ponctuation fait partie du
 *    mot (« monde » et « monde. » sont deux mots différents) ;
 * 2. un diff de séquences (Myers, après retrait du début et de la fin communs) aligne les anciens mots sur
 *    les nouveaux, à l'égalité stricte du texte ;
 * 3. mot inchangé : il garde ses temps et sa confiance ;
 * 4. mots remplacés (un bloc d'anciens mots contre un bloc de nouveaux) : à nombre égal, chacun prend les
 *    temps de celui qu'il remplace ; sinon les nouveaux mots se partagent l'intervalle de tout le bloc
 *    remplacé, au prorata de leur nombre de caractères ;
 * 5. mots insérés seuls : s'il y a un silence d'au moins 0,2 s entre le mot d'avant et celui d'après, ils
 *    se le partagent ; sinon ils partagent le temps du mot qui précède (qui garde sa part au prorata, donc sa
 *    fin recule), ou du mot qui suit en début de texte ;
 * 6. mot supprimé : il disparaît, ses voisins gardent leurs temps.
 *
 * Les mots remplacés ou insérés n'ont pas de `proba` : la personne les a écrits, ils comptent pour 1.
 */
import type { Mot } from '../../../types/Mot'
import type { MotCorrige } from '../../../types/MotCorrige'

/** Silence minimal entre deux mots pour y loger des mots insérés. */
const SILENCE_MIN_S = 0.2
/** Nombre de modifications (insertions + suppressions) au-delà duquel on ne cherche plus de diff fin. */
const LIMITE_DIFF = 2000
/** Durée prêtée à un mot quand il n'y a aucun repère temporel. */
const DUREE_MOT_DEFAUT_S = 0.4

/** Coupe un texte en mots. */
export function motsDuTexte(texte: string): string[] {
  return texte.split(/\s+/).filter((m) => m !== '')
}

type Op = { t: '=' | '-' | '+'; i: number; j: number }

function myers(a: string[], b: string[]): Op[] | null {
  const n = a.length
  const m = b.length
  const max = Math.min(n + m, LIMITE_DIFF)
  const decalage = max + 2
  const v = new Int32Array(2 * max + 5)
  const trace: Int32Array[] = []
  for (let d = 0; d <= max; d++) {
    trace.push(v.slice(decalage - d, decalage + d + 1))
    for (let k = -d; k <= d; k += 2) {
      let x: number
      if (k === -d || (k !== d && v[decalage + k - 1] < v[decalage + k + 1])) x = v[decalage + k + 1]
      else x = v[decalage + k - 1] + 1
      let y = x - k
      while (x < n && y < m && a[x] === b[y]) {
        x++
        y++
      }
      v[decalage + k] = x
      if (x >= n && y >= m) return remonter(a, b, trace, d)
    }
  }
  return null
}

function remonter(a: string[], b: string[], trace: Int32Array[], dMax: number): Op[] {
  const ops: Op[] = []
  let x = a.length
  let y = b.length
  for (let d = dMax; d >= 0; d--) {
    if (d === 0) {
      while (x > 0 && y > 0) {
        x--
        y--
        ops.push({ t: '=', i: x, j: y })
      }
      break
    }
    const vd = trace[d]
    const k = x - y
    const kPrec = k === -d || (k !== d && vd[k - 1 + d] < vd[k + 1 + d]) ? k + 1 : k - 1
    const xPrec = vd[kPrec + d]
    const yPrec = xPrec - kPrec
    while (x > xPrec && y > yPrec) {
      x--
      y--
      ops.push({ t: '=', i: x, j: y })
    }
    if (x === xPrec) ops.push({ t: '+', i: x, j: yPrec })
    else ops.push({ t: '-', i: xPrec, j: y })
    x = xPrec
    y = yPrec
  }
  return ops.reverse()
}

/** Script d'édition entre deux suites de mots : égalités, suppressions et insertions, dans l'ordre. */
export function diffMots(a: string[], b: string[]): Op[] {
  let debut = 0
  while (debut < a.length && debut < b.length && a[debut] === b[debut]) debut++
  let fin = 0
  while (fin < a.length - debut && fin < b.length - debut && a[a.length - 1 - fin] === b[b.length - 1 - fin]) fin++
  const ma = a.slice(debut, a.length - fin)
  const mb = b.slice(debut, b.length - fin)
  const milieu: Op[] = myers(ma, mb) ??
    // Trop de différences : un seul bloc remplacé.
    [...ma.map((_, i): Op => ({ t: '-', i, j: 0 })), ...mb.map((_, j): Op => ({ t: '+', i: ma.length, j }))]
  const ops: Op[] = []
  for (let i = 0; i < debut; i++) ops.push({ t: '=', i, j: i })
  for (const o of milieu) ops.push({ t: o.t, i: o.i + debut, j: o.j + debut })
  for (let f = fin; f > 0; f--) ops.push({ t: '=', i: a.length - f, j: b.length - f })
  return ops
}

/** Répartit des mots sur [debut, fin] au prorata de leur longueur. Le dernier finit exactement à `fin`. */
export function repartir(textes: string[], debut: number, fin: number): MotCorrige[] {
  const poids = textes.map((t) => Math.max(1, t.length))
  const total = poids.reduce((s, p) => s + p, 0)
  const duree = Math.max(0, fin - debut)
  let cumul = 0
  return textes.map((texte, i) => {
    const d = debut + (duree * cumul) / total
    cumul += poids[i]
    const f = i === textes.length - 1 ? debut + duree : debut + (duree * cumul) / total
    return { texte, debut_s: d, fin_s: f }
  })
}

/**
 * Recalcule les mots horodatés d'une transcription à partir du texte corrigé.
 *
 * @param anciens mots d'origine (avec leurs temps)
 * @param texte texte complet corrigé (paragraphes recollés par des espaces)
 * @param dureeS durée de la source, utilisée seulement s'il n'y a plus aucun mot d'origine
 */
export function aligner(anciens: Mot[], texte: string, dureeS = 0): MotCorrige[] {
  const nouveaux = motsDuTexte(texte)
  const ops = diffMots(
    anciens.map((m) => m.texte.trim()),
    nouveaux,
  )
  const res: MotCorrige[] = []
  /** Début imposé au prochain mot gardé (partage avec des mots insérés en tête). */
  let debutImpose: number | null = null

  let supprimes: number[] = []
  let inseres: string[] = []

  function vider(suivant: number) {
    const ajoutes = inseres
    const retires = supprimes
    supprimes = []
    inseres = []
    if (ajoutes.length === 0) return
    if (retires.length > 0) {
      if (retires.length === ajoutes.length) {
        retires.forEach((r, n) => res.push({ texte: ajoutes[n], debut_s: anciens[r].debut_s, fin_s: anciens[r].fin_s }))
      } else {
        const debut = anciens[retires[0]].debut_s
        const fin = anciens[retires[retires.length - 1]].fin_s
        res.push(...repartir(ajoutes, debut, fin))
      }
      return
    }
    // Insertion pure.
    const prec = res[res.length - 1]
    const suiv = suivant < anciens.length ? anciens[suivant] : undefined
    if (prec && suiv && suiv.debut_s - prec.fin_s >= SILENCE_MIN_S) {
      res.push(...repartir(ajoutes, prec.fin_s, suiv.debut_s))
    } else if (prec) {
      res.pop()
      const parts = repartir([prec.texte, ...ajoutes], prec.debut_s, prec.fin_s)
      res.push({ ...prec, fin_s: parts[0].fin_s }, ...parts.slice(1))
    } else if (suiv) {
      const parts = repartir([...ajoutes, suiv.texte], suiv.debut_s, suiv.fin_s)
      res.push(...parts.slice(0, ajoutes.length))
      debutImpose = parts[ajoutes.length].debut_s
    } else {
      const fin = dureeS > 0 ? dureeS : ajoutes.length * DUREE_MOT_DEFAUT_S
      res.push(...repartir(ajoutes, 0, fin))
    }
  }

  for (const op of ops) {
    if (op.t === '-') supprimes.push(op.i)
    else if (op.t === '+') inseres.push(nouveaux[op.j])
    else {
      vider(op.i)
      const m = anciens[op.i]
      res.push({ texte: nouveaux[op.j], debut_s: debutImpose ?? m.debut_s, fin_s: m.fin_s, proba: m.proba })
      debutImpose = null
    }
  }
  vider(anciens.length)
  return res
}

// ---------------------------------------------------------------------------------------------------
// Paragraphes

export type Paragraphe = {
  /** Début du premier mot, en secondes. */
  debut_s: number
  /** Mots d'origine de ce paragraphe. */
  mots: Mot[]
  texte: string
}

const PARAGRAPHE_S = 15
const PARAGRAPHE_MAX_S = 30
const SILENCE_PARAGRAPHE_S = 2.5
const FIN_DE_PHRASE = /[.!?…]["»”)]*$/

/** Découpe les mots en paragraphes d'environ 15 s, de préférence à une fin de phrase ou après un silence. */
export function paragraphes(mots: Mot[]): Paragraphe[] {
  const sortie: Paragraphe[] = []
  let courant: Mot[] = []
  const fermer = () => {
    if (courant.length === 0) return
    sortie.push({
      debut_s: courant[0].debut_s,
      mots: courant,
      texte: courant.map((m) => m.texte.trim()).join(' '),
    })
    courant = []
  }
  for (const mot of mots) {
    const prec = courant[courant.length - 1]
    if (prec) {
      const duree = prec.fin_s - courant[0].debut_s
      const finPhrase = FIN_DE_PHRASE.test(prec.texte.trim())
      const silence = mot.debut_s - prec.fin_s >= SILENCE_PARAGRAPHE_S
      if ((duree >= PARAGRAPHE_S && finPhrase) || duree >= PARAGRAPHE_MAX_S || (silence && duree >= 5)) fermer()
    }
    courant.push(mot)
  }
  fermer()
  return sortie
}

/** `[mm:ss]` (les minutes ne sont pas plafonnées). */
export function timecode(s: number): string {
  const t = Math.max(0, Math.floor(s))
  return `[${String(Math.floor(t / 60)).padStart(2, '0')}:${String(t % 60).padStart(2, '0')}]`
}

/** Texte sans les différences d'espaces : sert à savoir si un paragraphe a changé. */
export function normaliser(texte: string): string {
  return motsDuTexte(texte).join(' ')
}
