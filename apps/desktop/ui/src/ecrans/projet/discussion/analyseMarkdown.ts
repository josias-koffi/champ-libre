/** Markdown minimal : paragraphes, listes à puces ou numérotées, blocs de code, gras et `code` en ligne. */
export type Bloc =
  | { type: 'paragraphe'; texte: string }
  | { type: 'liste'; ordonnee: boolean; elements: string[] }
  | { type: 'code'; texte: string }

export type Morceau = { type: 'texte' | 'gras' | 'code'; texte: string }

const PUCE = /^\s*[-*•]\s+(.*)$/
const NUMERO = /^\s*\d+[.)]\s+(.*)$/

export function analyserBlocs(source: string): Bloc[] {
  const blocs: Bloc[] = []
  const lignes = source.replace(/\r\n/g, '\n').split('\n')
  let i = 0
  while (i < lignes.length) {
    const l = lignes[i]
    if (l.trim() === '') {
      i++
      continue
    }
    if (l.trim().startsWith('```')) {
      const code: string[] = []
      i++
      while (i < lignes.length && !lignes[i].trim().startsWith('```')) code.push(lignes[i++])
      i++ // la clôture (absente tant que le bloc arrive encore)
      blocs.push({ type: 'code', texte: code.join('\n') })
      continue
    }
    const puce = PUCE.exec(l)
    const numero = puce ? null : NUMERO.exec(l)
    if (puce || numero) {
      const motif = puce ? PUCE : NUMERO
      const elements: string[] = []
      let m: RegExpExecArray | null
      while (i < lignes.length && (m = motif.exec(lignes[i]))) {
        elements.push(m[1])
        i++
      }
      blocs.push({ type: 'liste', ordonnee: !puce, elements })
      continue
    }
    const para: string[] = []
    while (
      i < lignes.length &&
      lignes[i].trim() !== '' &&
      !lignes[i].trim().startsWith('```') &&
      !PUCE.test(lignes[i]) &&
      !NUMERO.test(lignes[i])
    ) {
      para.push(lignes[i++])
    }
    blocs.push({ type: 'paragraphe', texte: para.join('\n') })
  }
  return blocs
}

export function analyserEnLigne(texte: string): Morceau[] {
  const morceaux: Morceau[] = []
  for (const part of texte.split(/(\*\*[^*\n]+\*\*|`[^`\n]+`)/)) {
    if (!part) continue
    if (part.startsWith('**') && part.endsWith('**') && part.length > 4) {
      morceaux.push({ type: 'gras', texte: part.slice(2, -2) })
    } else if (part.startsWith('`') && part.endsWith('`') && part.length > 2) {
      morceaux.push({ type: 'code', texte: part.slice(1, -1) })
    } else {
      morceaux.push({ type: 'texte', texte: part })
    }
  }
  return morceaux
}
