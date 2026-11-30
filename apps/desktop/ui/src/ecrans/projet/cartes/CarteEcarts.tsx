import type { RapportControle, ReponseEcarts } from '../../../types'
import { Bouton } from '../../../composants/Bouton'
import { Carte, type EtatCarte } from './Carte'
import { ListeEcarts, phraseEcarts } from './ListeEcarts'
import styles from './Carte.module.css'

type Props = {
  rapport: RapportControle
  etat: EtatCarte
  reponse?: ReponseEcarts
  onRepondre: (reponse: ReponseEcarts) => void
}

export function CarteEcarts({ rapport, etat, reponse, onRepondre }: Props) {
  const n = rapport.ecarts.length
  const enTete = 'Agent · contrôle de la charte'
  const etiquette = 'Écarts à la charte avant le rendu'

  if (etat === 'repondue') {
    return (
      <Carte enTete={enTete} etat={etat} etiquette={etiquette}>
        <p className={styles.resume}>
          {reponse?.rendre_quand_meme ? (
            <strong>
              Rendu lancé malgré {phraseEcarts(n)}
            </strong>
          ) : (
            <strong>Tu corriges d’abord</strong>
          )}
        </p>
      </Carte>
    )
  }

  return (
    <Carte enTete={enTete} etat={etat} etiquette={etiquette}>
      <p className={styles.titre}>Écarts à la charte avant le rendu</p>
      <p className={styles.note}>
        {phraseEcarts(n)} dans {rapport.fichiers_controles.length}{' '}
        {rapport.fichiers_controles.length > 1 ? 'fichiers contrôlés' : 'fichier contrôlé'}.
      </p>
      <ListeEcarts ecarts={rapport.ecarts} />
      {etat === 'expiree' ? (
        <p className={styles.resume}>Sans réponse</p>
      ) : (
        <div className={styles.actions}>
          <Bouton variante="principal" taille="petite" onClick={() => onRepondre({ rendre_quand_meme: false })}>
            Corriger d’abord
          </Bouton>
          <Bouton taille="petite" onClick={() => onRepondre({ rendre_quand_meme: true })}>
            Rendre quand même
          </Bouton>
        </div>
      )}
    </Carte>
  )
}
