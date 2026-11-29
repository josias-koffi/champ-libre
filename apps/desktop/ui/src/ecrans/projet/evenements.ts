import type { Evenement } from '../../types'

/** Ce que l'écran Projet doit faire d'un événement `arbre:change`. */
export type Reaction =
  | { action: 'aucune' }
  | { action: 'relire_tiroir' }
  | { action: 'relire_projet' }
  | { action: 'rescanner' }
  | { action: 'deplace'; nouveau: string }
  | { action: 'disparu' }

const AUCUNE: Reaction = { action: 'aucune' }

/** `chemin` est `base` ou se trouve dessous (`""` désigne la racine : tout est dessous). */
export function estSousOuEgal(chemin: string, base: string): boolean {
  return base === '' || chemin === base || chemin.startsWith(`${base}/`)
}

/** Colle deux chemins relatifs (`""` est la racine). */
export function joindre(base: string, suite: string): string {
  if (!base) return suite
  if (!suite) return base
  return `${base}/${suite}`
}

/**
 * Cet événement concerne-t-il le projet ouvert ?
 *
 * @param projet chemin relatif du projet
 * @param dossier chemin relatif du dossier affiché dans le tiroir (le projet ou l'un de ses sous-dossiers)
 */
export function reagirAEvenement(evt: Evenement, projet: string, dossier: string): Reaction {
  // Un chemin touche le tiroir s'il est sous le dossier affiché ou s'il le contient, tout en restant dans le projet.
  const touchePanneau = (p: string) =>
    p !== projet && estSousOuEgal(p, projet) && (estSousOuEgal(p, dossier) || estSousOuEgal(dossier, p))

  switch (evt.type) {
    case 'rescanner':
      return { action: 'rescanner' }
    case 'composition_modifiee':
      // Arrive par `apercu:recharger`, jamais par `arbre:change`.
      return AUCUNE
    case 'projet_modifie':
      return evt.chemin_projet === projet ? { action: 'relire_projet' } : AUCUNE
    case 'supprime':
      if (projet !== '' && estSousOuEgal(projet, evt.chemin)) return { action: 'disparu' }
      return touchePanneau(evt.chemin) ? { action: 'relire_tiroir' } : AUCUNE
    case 'cree':
      return touchePanneau(evt.chemin) ? { action: 'relire_tiroir' } : AUCUNE
    case 'renomme':
      if (projet !== '' && estSousOuEgal(projet, evt.de)) {
        return { action: 'deplace', nouveau: evt.vers + projet.slice(evt.de.length) }
      }
      return touchePanneau(evt.de) || touchePanneau(evt.vers) ? { action: 'relire_tiroir' } : AUCUNE
  }
}
