/**
 * Avec qui la discussion parle : l'agent d'un projet, ou l'agent qui travaille dans le dossier d'une marque
 * (import de charte). Les événements de l'agent portent la clé de la session (`cleDeSession`).
 */
export type CibleDiscussion =
  /** `chemin` : chemin relatif du projet, comme les autres commandes de projet. */
  | { genre: 'projet'; chemin: string }
  /** `dossier` : nom du dossier de la marque (ex. `atelier-lumen`), sans `marques/`. */
  | { genre: 'marque'; dossier: string }

/** Clé de la session : le champ `projet` des événements `agent:*`. */
export function cleDeSession(cible: CibleDiscussion): string {
  return cible.genre === 'projet' ? cible.chemin : `marques/${cible.dossier}`
}
