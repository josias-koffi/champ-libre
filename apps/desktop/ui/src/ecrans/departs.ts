import type { NomIcone } from '../composants/Icone'
import type { Depart } from '../types'

export type PointDeDepart = {
  depart: Depart
  icone: NomIcone
  titre: string
  sousTitre: string
  /** Nom proposé au nouveau projet (la personne le change si elle veut). */
  nom: string
  /** Invite de la discussion à l'ouverture : une suggestion, jamais un parcours imposé. */
  invite: string
}

/** Les quatre façons de commencer, dans l'ordre de l'écran Projets. */
export const POINTS_DE_DEPART: PointDeDepart[] = [
  {
    depart: 'video',
    icone: 'video',
    titre: 'Partir d’une vidéo',
    sousTitre: 'Résumer, sous-titrer, découper…',
    nom: 'Ma vidéo',
    invite: 'Dépose ta vidéo avec + ou dis ce que tu veux en faire',
  },
  {
    depart: 'texte',
    icone: 'texte',
    titre: 'Partir d’une idée ou d’un texte',
    sousTitre: 'Un brief, un article, une phrase',
    nom: 'Mon idée',
    invite: 'Colle ton brief, ton article ou une phrase…',
  },
  {
    depart: 'campagne',
    icone: 'campagne',
    titre: 'Faire une campagne',
    sousTitre: 'Vidéo, formats réseaux, carrousel, image',
    nom: 'Ma campagne',
    invite: 'Décris ta campagne : le message, le public, les réseaux…',
  },
  {
    depart: 'template',
    icone: 'templates',
    titre: 'Partir d’un template',
    sousTitre: 'Même structure, nouveau contenu',
    nom: 'Nouveau projet',
    invite: 'Donne le nouveau contenu : textes, images, vidéos…',
  },
]

export const INVITE_TEMPLATE = POINTS_DE_DEPART[3].invite
