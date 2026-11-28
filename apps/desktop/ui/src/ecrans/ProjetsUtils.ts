import type { Noeud } from '../types'

/** Un nœud de l'arbre avec sa place : son parent et sa profondeur (la racine est à -1). */
export type Fiche = { noeud: Noeud; parent: string | null; niveau: number }

export function joindre(parent: string, nom: string): string {
  return parent ? `${parent}/${nom}` : nom
}

export function parentDe(chemin: string): string {
  const i = chemin.lastIndexOf('/')
  return i < 0 ? '' : chemin.slice(0, i)
}

/** `chemin` est `dossier` lui-même ou se trouve dessous (un dossier non vide uniquement). */
export function estDans(chemin: string, dossier: string): boolean {
  return chemin === dossier || (dossier !== '' && chemin.startsWith(`${dossier}/`))
}

/** Le chemin retenu après le renommage ou le déplacement de `de` en `vers`. */
export function suivre(chemin: string, de: string, vers: string): string {
  if (chemin === de) return vers
  if (chemin.startsWith(`${de}/`)) return vers + chemin.slice(de.length)
  return chemin
}

export function suivreCles<T>(table: Record<string, T>, de: string, vers: string): Record<string, T> {
  const sortie: Record<string, T> = {}
  for (const [cle, valeur] of Object.entries(table)) sortie[suivre(cle, de, vers)] = valeur
  return sortie
}

export function indexer(racine: Noeud): Map<string, Fiche> {
  const index = new Map<string, Fiche>()
  const visiter = (noeud: Noeud, parent: string | null, niveau: number) => {
    index.set(noeud.chemin_relatif, { noeud, parent, niveau })
    for (const e of noeud.enfants) visiter(e, noeud.chemin_relatif, niveau + 1)
  }
  visiter(racine, null, -1)
  return index
}

/** Les lignes de l'arbre à l'écran : les enfants des dossiers dépliés, la racine exclue. */
export function lignesVisibles(racine: Noeud, ouverts: Record<string, boolean>): Fiche[] {
  const lignes: Fiche[] = []
  const visiter = (noeud: Noeud, niveau: number) => {
    for (const e of noeud.enfants) {
      lignes.push({ noeud: e, parent: noeud.chemin_relatif, niveau })
      if (e.genre === 'dossier' && ouverts[e.chemin_relatif]) visiter(e, niveau + 1)
    }
  }
  visiter(racine, 0)
  return lignes
}

export type Morceau = { texte: string; marque: boolean }

/** Coupe un extrait « un [mot] trouvé » en morceaux, sans jamais interpréter de HTML. */
export function decouper(extrait: string): Morceau[] {
  const morceaux: Morceau[] = []
  extrait.split(/\[([^\]]*)\]/).forEach((texte, i) => {
    if (texte) morceaux.push({ texte, marque: i % 2 === 1 })
  })
  return morceaux
}

export function pluriel(n: number, un: string, plusieurs: string): string {
  return `${n} ${n > 1 ? plusieurs : un}`
}

export function dateRelative(ms: number, maintenant: number = Date.now()): string {
  const jours = Math.floor((maintenant - ms) / 86_400_000)
  if (jours <= 0) return 'aujourd’hui'
  if (jours === 1) return 'hier'
  if (jours < 7) return `il y a ${jours} j`
  if (jours < 30) return `il y a ${Math.floor(jours / 7)} sem`
  return new Date(ms).toLocaleDateString('fr-FR')
}

export const TEINTES = ['chaud', 'froid', 'sombre', 'sarcelle', 'doux'] as const

/** Une teinte de vignette stable pour un nom de projet. */
export function teinte(nom: string): (typeof TEINTES)[number] {
  let h = 0
  for (const c of nom) h = (h * 31 + c.codePointAt(0)!) >>> 0
  return TEINTES[h % TEINTES.length]
}
