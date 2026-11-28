import { useId, useState } from 'react'
import type { DemandeChoix, ReponseChoix } from '../../../types'
import { Bouton } from '../../../composants/Bouton'
import { Carte, type EtatCarte } from './Carte'
import styles from './Carte.module.css'

type Props = {
  demande: DemandeChoix
  etat: EtatCarte
  reponse?: ReponseChoix
  onRepondre: (reponse: ReponseChoix) => void
}

export function CarteChoix({ demande, etat, reponse, onRepondre }: Props) {
  const id = useId()
  const [autreOuvert, setAutreOuvert] = useState(false)
  const [texte, setTexte] = useState('')
  const etiquette = `Question : ${demande.question}`

  if (etat === 'repondue') {
    const option = reponse?.choix != null ? demande.options[reponse.choix] : undefined
    return (
      <Carte enTete="Agent · une question" etat={etat} etiquette={etiquette}>
        <p className={styles.note}>{demande.question}</p>
        <p className={styles.resume}>
          {option ? (
            <>
              <strong>{option.libelle}</strong>
              {option.detail ? ` · ${option.detail}` : ''}
            </>
          ) : (
            <>
              <strong>Autre chose</strong>
              {reponse?.autre ? ` · ${reponse.autre}` : ''}
            </>
          )}
        </p>
      </Carte>
    )
  }

  return (
    <Carte enTete="Agent · une question" etat={etat} etiquette={etiquette}>
      <p id={`${id}-q`} className={styles.titre}>
        {demande.question}
      </p>
      {etat === 'expiree' ? (
        <p className={styles.resume}>Sans réponse</p>
      ) : (
        <div role="group" aria-labelledby={`${id}-q`} className={styles.options}>
          {demande.options.map((o, i) => (
            <button key={i} type="button" className={styles.option} onClick={() => onRepondre({ choix: i, autre: null })}>
              <span className={styles.optionTexte}>
                <span className={styles.optionLibelle}>{o.libelle}</span>
                {o.detail && <span className={styles.optionDetail}>{o.detail}</span>}
              </span>
              <span className={styles.fleche} aria-hidden="true">
                →
              </span>
            </button>
          ))}
          {demande.autre_chose &&
            (autreOuvert ? (
              <>
                <label className={styles.champ} htmlFor={`${id}-autre`}>
                  Dis-moi ce que tu veux
                  <textarea id={`${id}-autre`} value={texte} autoFocus onChange={(e) => setTexte(e.target.value)} />
                </label>
                <div className={styles.actions}>
                  <Bouton
                    variante="principal"
                    taille="petite"
                    disabled={texte.trim() === ''}
                    onClick={() => onRepondre({ choix: null, autre: texte.trim() })}
                  >
                    Envoyer
                  </Bouton>
                  <Bouton variante="discret" taille="petite" onClick={() => setAutreOuvert(false)}>
                    Annuler
                  </Bouton>
                </div>
              </>
            ) : (
              <button type="button" className={styles.option} onClick={() => setAutreOuvert(true)}>
                <span className={styles.optionTexte}>
                  <span className={styles.optionLibelle}>Autre chose…</span>
                </span>
                <span className={styles.fleche} aria-hidden="true">
                  →
                </span>
              </button>
            ))}
        </div>
      )}
    </Carte>
  )
}
