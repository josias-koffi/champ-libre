import type { Marque, OrigineRegle, Regle } from '../../types'

export const COULEURS_MAX = 10

/** « #1F3D36 » ou « 1f3d36 » en `#1f3d36` ; `null` si ce n'est pas une couleur à six chiffres. */
export function normaliserHex(saisie: string): string | null {
  const t = saisie.trim().replace(/^#?/, '#').toLowerCase()
  return /^#[0-9a-f]{6}$/.test(t) ? t : null
}

/** L'origine d'une règle, en français. */
export function libelleOrigine(o: OrigineRegle): string {
  switch (o.genre) {
    case 'charte': {
      const doc = o.document ? ` dans ${o.document.split('/').pop()}` : ''
      const page = o.page ? `, page ${o.page}` : ''
      return `lue dans la charte${doc}${page}`
    }
    case 'appris':
      return `apprise dans « ${o.projet} »`
    case 'manuelle':
      return 'écrite à la main'
  }
}

/** Nouvelle règle écrite à la main, avec l'identifiant `r<max + 1>` comme le fait le cœur. */
export function nouvelleRegle(regles: Regle[], texte: string): Regle {
  const max = regles.reduce((m, r) => {
    const n = /^r(\d+)$/.exec(r.id)
    return n ? Math.max(m, Number(n[1])) : m
  }, 0)
  return {
    id: `r${max + 1}`,
    texte: texte.trim(),
    origine: { genre: 'manuelle' },
    active: true,
    ajoutee_le: new Date().toISOString(),
  }
}

/** Fiche prête à écrire : champs vides retirés, couleurs normalisées. */
export function nettoyer(m: Marque): Marque {
  const { logo, ton, voix, ...reste } = m
  const sortie: Marque = {
    ...reste,
    nom: m.nom.trim(),
    couleurs: m.couleurs.map((c) => ({ ...c, nom: c.nom.trim(), hex: normaliserHex(c.hex) ?? c.hex })),
  }
  if (logo?.trim()) sortie.logo = logo.trim()
  if (ton?.trim()) sortie.ton = ton.trim()
  if (voix && (voix.fournisseur.trim() || voix.nom.trim())) {
    sortie.voix = { fournisseur: voix.fournisseur.trim(), nom: voix.nom.trim() }
  }
  return sortie
}

export function messageErreur(e: unknown): string {
  return typeof e === 'string' ? e : e instanceof Error ? e.message : String(e)
}
