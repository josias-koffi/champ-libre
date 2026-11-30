import { useId, useState } from 'react'
import type { DemandeRegle, ReponseRegle } from '../../../types'
import { Bouton } from '../../../composants/Bouton'
import { Carte, type EtatCarte } from './Carte'
import styles from './Carte.module.css'

type Props = {
  demande: DemandeRegle
  etat: EtatCarte
  reponse?: ReponseRegle
  onRepondre: (reponse: ReponseRegle) => void
}

export function CarteRegle({ demande, etat, reponse, onRepondre }: Props) {
  const id = useId()
  const [texte, setTexte] = useState(demande.texte)
  const enTete = 'Agent · une règle pour la marque'
  const etiquette = `Règle : ${demande.texte}`

  if (etat === 'repondue') {
    return (
      <Carte enTete={enTete} etat={etat} etiquette={etiquette}>
        <p className={styles.resume}>
          {reponse?.retenue ? (
            <>
              <strong>Règle retenue</strong> : {reponse.texte ?? demande.texte}
            </>
          ) : (
            <>
              <strong>Pas retenue</strong> · juste ici
            </>
          )}
        </p>
      </Carte>
    )
  }

  const vide = texte.trim() === ''
  return (
    <Carte enTete={enTete} etat={etat} etiquette={etiquette}>
      <p className={styles.titre}>Je retiens ça pour la marque ?</p>
      <label className={styles.champ} htmlFor={`${id}-texte`}>
        La règle
        <textarea
          id={`${id}-texte`}
          className={styles.texteRegle}
          value={texte}
          disabled={etat === 'expiree'}
          onChange={(e) => setTexte(e.target.value)}
        />
      </label>
      {demande.raison && <p className={styles.raison}>{demande.raison}</p>}
      {etat === 'expiree' ? (
        <p className={styles.resume}>Sans réponse</p>
      ) : (
        <div className={styles.actions}>
          <Bouton
            variante="principal"
            taille="petite"
            disabled={vide}
            onClick={() => {
              const modifie = texte.trim() !== demande.texte.trim()
              onRepondre({ retenue: true, texte: modifie ? texte.trim() : null })
            }}
          >
            Oui, retiens-le
          </Bouton>
          <Bouton taille="petite" onClick={() => onRepondre({ retenue: false, texte: null })}>
            Non, juste ici
          </Bouton>
        </div>
      )}
    </Carte>
  )
}
