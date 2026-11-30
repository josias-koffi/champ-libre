import { useState } from 'react'
import type { CarteChoixVoix as DonneesVoix, ReponseChoixVoix } from '../../../types'
import { Bouton } from '../../../composants/Bouton'
import { Ecoute } from '../../marques/Ecoute'
import { Carte, type EtatCarte } from './Carte'
import styles from './Carte.module.css'

type Props = {
  carte: DonneesVoix
  etat: EtatCarte
  reponse?: ReponseChoixVoix
  onRepondre: (reponse: ReponseChoixVoix) => void
  /** Ouvre Réglages › Fournisseurs et clés (clé manquante pour une écoute). */
  onOuvrirReglages?: () => void
}

const ENTETE = 'Agent · choix de la voix'
const CLASSES = { rangee: styles.actions, note: styles.detail, erreur: styles.erreurChamp }

/** « Choisis une voix » : on écoute cinq secondes de chaque (payant : prix montré, accord demandé), puis on choisit. */
export function CarteChoixVoix({ carte, etat, reponse, onRepondre, onOuvrirReglages }: Props) {
  const [choix, setChoix] = useState<number | null>(carte.preselection)

  if (etat === 'repondue') {
    const v = reponse?.choix != null ? carte.voix[reponse.choix] : undefined
    return (
      <Carte enTete={ENTETE} etat={etat} etiquette="Choix de la voix">
        <p className={styles.resume}>
          {v ? (
            <>
              <strong>Voix choisie : {v.voix}</strong> · {v.nom_fournisseur}
            </>
          ) : (
            <strong>Tu as demandé d’autres voix</strong>
          )}
        </p>
      </Carte>
    )
  }

  const expiree = etat === 'expiree'
  return (
    <Carte enTete={ENTETE} etat={etat} etiquette="Choix de la voix">
      <p className={styles.titre}>Choisis une voix</p>
      {carte.texte_essai && <p className={styles.note}>Essai : « {carte.texte_essai} »</p>}
      <ul className={styles.liste} aria-label="Voix proposées">
        {carte.voix.map((v, i) => (
          <li key={`${v.fournisseur}|${v.voix}|${v.modele ?? ''}`} className={styles.ligneVoix}>
            <label className={styles.etape}>
              <input
                type="radio"
                name="voix"
                className={styles.case}
                checked={choix === i}
                disabled={expiree}
                onChange={() => setChoix(i)}
                aria-label={`${v.voix} · ${v.nom_fournisseur}`}
              />
              <span className={styles.boite} aria-hidden="true">
                {choix === i ? '✓' : ''}
              </span>
              <span className={styles.libelleEtape}>
                <strong>{v.voix}</strong> · {v.nom_fournisseur}
                {v.nom_modele && ` · ${v.nom_modele}`}
                {v.marque && <span className={styles.detail}> · voix de la marque</span>}
              </span>
            </label>
            {v.pourquoi && <p className={styles.voixPourquoi}>{v.pourquoi}</p>}
            {!expiree &&
              (v.connu ? (
                <Ecoute
                  fournisseur={v.fournisseur}
                  nomFournisseur={v.nom_fournisseur}
                  modele={v.modele ?? undefined}
                  voix={v.voix}
                  texte={carte.texte_essai}
                  onOuvrirReglages={onOuvrirReglages}
                  classes={CLASSES}
                />
              ) : (
                <p className={styles.detail}>Fournisseur inconnu de l’app : pas d’écoute possible.</p>
              ))}
          </li>
        ))}
      </ul>
      {expiree ? (
        <p className={styles.resume}>Sans réponse</p>
      ) : (
        <div className={styles.actions}>
          <Bouton
            variante="principal"
            taille="petite"
            disabled={choix === null}
            onClick={() => choix !== null && onRepondre({ choix, autres: false })}
          >
            Choisir cette voix
          </Bouton>
          <Bouton variante="discret" taille="petite" onClick={() => onRepondre({ choix: null, autres: true })}>
            Aucune, propose d’autres voix
          </Bouton>
        </div>
      )}
    </Carte>
  )
}
