import { useId, useState, type KeyboardEvent } from 'react'
import type { PropositionPlan, ReponsePlan } from '../../../types'
import { Bouton } from '../../../composants/Bouton'
import { Carte, formaterDuree, formaterTimecode, type EtatCarte } from './Carte'
import styles from './Carte.module.css'

type Props = {
  proposition: PropositionPlan
  etat: EtatCarte
  reponse?: ReponsePlan
  onRepondre: (reponse: ReponsePlan) => void
}

export function CartePlan({ proposition, etat, reponse, onRepondre }: Props) {
  const id = useId()
  const [cochees, setCochees] = useState<boolean[]>(() => proposition.etapes.map((e) => e.cochee))
  const [remarqueOuverte, setRemarqueOuverte] = useState(false)
  const [remarque, setRemarque] = useState('')

  const gardees = cochees.flatMap((c, i) => (c ? [i] : []))
  const aDesDurees = proposition.etapes.some((e) => e.duree_s !== null)
  const total = gardees.reduce((somme, i) => somme + (proposition.etapes[i].duree_s ?? 0), 0)

  const cible = proposition.cible_s ?? null
  const depasse = cible !== null && total > cible * 1.1

  function basculer(i: number) {
    setCochees((prec) => prec.map((c, j) => (j === i ? !c : c)))
  }

  function surEntree(e: KeyboardEvent<HTMLInputElement>, i: number) {
    if (e.key === 'Enter') {
      e.preventDefault()
      basculer(i)
    }
  }

  if (etat === 'repondue') {
    const gardeesRep = (reponse?.etapes_gardees ?? []).map((i) => proposition.etapes[i]?.libelle).filter(Boolean)
    return (
      <Carte enTete="Agent · plan à valider" etat={etat} etiquette={`Plan : ${proposition.titre}`}>
        {reponse?.validee ? (
          <p className={styles.resume}>
            <strong>Plan validé</strong> · {gardeesRep.length} {gardeesRep.length > 1 ? 'étapes gardées' : 'étape gardée'}
            {gardeesRep.length > 0 && ` : ${gardeesRep.join(', ')}`}
          </p>
        ) : (
          <p className={styles.resume}>
            <strong>Tu as demandé autre chose</strong>
            {reponse?.remarque ? ` · ${reponse.remarque}` : ''}
          </p>
        )}
      </Carte>
    )
  }

  const expiree = etat === 'expiree'
  return (
    <Carte enTete="Agent · plan à valider" etat={etat} etiquette={`Plan : ${proposition.titre}`}>
      <p className={styles.titre}>{proposition.titre}</p>
      {proposition.note && <p className={styles.note}>{proposition.note}</p>}
      <ul className={styles.liste} aria-label="Étapes du plan">
        {proposition.etapes.map((e, i) => (
          <li key={i}>
            <label className={styles.etape}>
              <input
                type="checkbox"
                className={styles.case}
                checked={cochees[i]}
                disabled={expiree}
                onChange={() => basculer(i)}
                onKeyDown={(ev) => surEntree(ev, i)}
              />
              <span className={styles.boite} aria-hidden="true">
                {cochees[i] ? '✓' : ''}
              </span>
              {e.debut_s != null && <span className={styles.timecode}>{formaterTimecode(e.debut_s)}</span>}
              <span className={styles.libelleEtape}>{e.libelle}</span>
              {e.duree_s !== null && <span className={styles.duree}>{formaterDuree(e.duree_s)}</span>}
            </label>
          </li>
        ))}
        {(aDesDurees || cible !== null) && (
          <li className={`${styles.total} ${depasse ? styles.totalDepasse : ''}`}>
            <span>Durée</span>
            <span>
              {formaterDuree(total)}
              {cible !== null && ` · cible ${formaterDuree(cible)}`}
            </span>
          </li>
        )}
      </ul>
      {expiree ? (
        <p className={styles.resume}>Sans réponse</p>
      ) : remarqueOuverte ? (
        <>
          <label className={styles.champ} htmlFor={`${id}-remarque`}>
            Dis-moi ce que tu veux à la place (facultatif)
            <textarea id={`${id}-remarque`} value={remarque} autoFocus onChange={(e) => setRemarque(e.target.value)} />
          </label>
          <div className={styles.actions}>
            <Bouton
              variante="principal"
              taille="petite"
              onClick={() => onRepondre({ validee: false, etapes_gardees: [], remarque: remarque.trim() || null })}
            >
              Envoyer
            </Bouton>
            <Bouton variante="discret" taille="petite" onClick={() => setRemarqueOuverte(false)}>
              Annuler
            </Bouton>
          </div>
        </>
      ) : (
        <div className={styles.actions}>
          <Bouton
            variante="principal"
            taille="petite"
            disabled={gardees.length === 0}
            onClick={() => onRepondre({ validee: true, etapes_gardees: gardees, remarque: null })}
          >
            Valider
          </Bouton>
          <Bouton taille="petite" onClick={() => setRemarqueOuverte(true)}>
            Fais autrement
          </Bouton>
        </div>
      )}
    </Carte>
  )
}
