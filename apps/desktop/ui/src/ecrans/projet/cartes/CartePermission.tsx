import type { ChoixPermission, DemandePermission, GenreAction } from '../../../types'
import { Bouton } from '../../../composants/Bouton'
import { Carte, type EtatCarte } from './Carte'
import styles from './Carte.module.css'

const VERBES: Record<GenreAction, string> = {
  lire: 'lire',
  chercher: 'chercher',
  reflechir: 'réfléchir',
  modifier: 'écrire',
  deplacer: 'déplacer',
  supprimer: 'supprimer',
  executer: 'lancer une commande',
  recuperer: 'récupérer quelque chose sur Internet',
  autre: 'faire une action',
}

const LONGUEUR_MAX = 48

/** Raccourcit un chemin trop long en gardant la fin : `…/dossier/fichier.ext`. */
export function raccourcirChemin(chemin: string): string {
  if (chemin.length <= LONGUEUR_MAX) return chemin
  const segments = chemin.split(/[/\\]/).filter(Boolean)
  const fin = segments.slice(-2).join('/')
  return `…/${fin}`
}

type Props = {
  demande: DemandePermission
  etat: EtatCarte
  reponse?: ChoixPermission
  /** Pourquoi on demande, par exemple « C'est hors du projet ». */
  raison?: string
  onRepondre: (choix: ChoixPermission) => void
}

function resultat(demande: DemandePermission, reponse?: ChoixPermission): string {
  if (!reponse) return 'Répondu'
  if (reponse.type === 'autoriser') return 'Autorisé'
  if (reponse.type === 'refuser') return 'Refusé'
  if (reponse.type === 'annule') return 'Annulé'
  const genre = demande.options.find((o) => o.id === reponse.id)?.genre
  if (genre === 'autoriser_toujours') return 'Toujours autorisé'
  if (genre === 'refuser_toujours') return 'Toujours refusé'
  if (genre === 'refuser_une_fois') return 'Refusé'
  return 'Autorisé'
}

export function CartePermission({ demande, etat, reponse, raison, onRepondre }: Props) {
  const toujours = demande.options.find((o) => o.genre === 'autoriser_toujours')
  return (
    <Carte enTete="Agent · permission" etat={etat} etiquette={`Permission : ${demande.titre}`}>
      {etat === 'repondue' ? (
        <p className={styles.resume}>
          <strong>{resultat(demande, reponse)}</strong> · {demande.titre}
        </p>
      ) : (
        <>
          <p className={styles.titre}>L’agent veut {VERBES[demande.genre]}</p>
          <p className={styles.note}>{demande.titre}</p>
          {demande.chemins.length > 0 && (
            <ul className={styles.chemins} aria-label="Éléments concernés">
              {demande.chemins.map((c) => (
                <li key={c} className={styles.mono} title={c}>
                  {raccourcirChemin(c)}
                </li>
              ))}
            </ul>
          )}
          {raison && <p className={styles.raison}>{raison}</p>}
          {etat === 'expiree' ? (
            <p className={styles.resume}>Sans réponse</p>
          ) : (
            <div className={styles.actions}>
              <Bouton variante="principal" taille="petite" onClick={() => onRepondre({ type: 'autoriser' })}>
                Autoriser
              </Bouton>
              <Bouton taille="petite" onClick={() => onRepondre({ type: 'refuser' })}>
                Refuser
              </Bouton>
              {toujours && (
                <button type="button" className={styles.lien} onClick={() => onRepondre({ type: 'option', id: toujours.id })}>
                  Toujours autoriser
                </button>
              )}
            </div>
          )}
        </>
      )}
    </Carte>
  )
}
