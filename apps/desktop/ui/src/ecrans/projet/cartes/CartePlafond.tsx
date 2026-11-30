import { useId, useState } from 'react'
import { invoke } from '@tauri-apps/api/core'
import type { CartePlafond as DonneesPlafond, ReponsePlafond } from '../../../types'
import { Bouton } from '../../../composants/Bouton'
import { microDepuisSaisie, saisieDepuisMicro, texteMontant } from '../../../composants/montant'
import { Carte, type EtatCarte } from './Carte'
import { NOM_USAGE, prixAffiche } from './CarteCout'
import styles from './Carte.module.css'

type Props = {
  carte: DonneesPlafond
  /** Chemin du projet, pour relever le plafond du projet. */
  projet: string
  etat: EtatCarte
  reponse?: ReponsePlafond
  onRepondre: (reponse: ReponsePlafond) => void
}

const MICRO = 1_000_000

function message(e: unknown): string {
  if (typeof e === 'string') return e
  if (e && typeof e === 'object' && 'message' in e) return String((e as { message: unknown }).message)
  return String(e)
}

export function CartePlafond({ carte, projet, etat, reponse, onRepondre }: Props) {
  const id = useId()
  const { blocage } = carte
  const duProjet = blocage.type === 'projet_depasse'
  const necessaire = blocage.deja + blocage.devis
  // Suggestion : ce qu'il faut, arrondi au dollar supérieur.
  const [saisie, setSaisie] = useState(() => saisieDepuisMicro(Math.ceil(necessaire / MICRO) * MICRO))
  const [erreur, setErreur] = useState<string | null>(null)
  const [enCours, setEnCours] = useState(false)
  const etiquette = `Plafond atteint : ${NOM_USAGE[carte.usage]} · ${carte.texte}`
  const enTete = 'Plafond de dépense'
  const nomPlafond = duProjet ? 'du projet' : 'du mois'

  if (etat === 'repondue') {
    return (
      <Carte enTete={enTete} etat={etat} etiquette={etiquette}>
        <p className={styles.note}>{carte.message}</p>
        <p className={styles.resume}>
          {reponse?.releve ? <strong>Plafond relevé</strong> : <strong>Tu as préféré faire sans</strong>}
        </p>
      </Carte>
    )
  }

  async function relever() {
    const micro = microDepuisSaisie(saisie)
    if (micro === null || micro <= 0) {
      setErreur('Écris un montant en dollars, par exemple 30 ou 30,50.')
      return
    }
    if (micro < necessaire) {
      setErreur(`Il faut au moins ${texteMontant(necessaire)} pour cette génération.`)
      return
    }
    setErreur(null)
    setEnCours(true)
    try {
      if (duProjet) await invoke('projet_plafond_ecrire', { projet, montant: micro })
      else await invoke('plafond_mensuel_ecrire', { montant: micro })
      onRepondre({ releve: true })
    } catch (e) {
      setErreur(`Le plafond n'a pas changé : ${message(e)}`)
    } finally {
      setEnCours(false)
    }
  }

  return (
    <Carte enTete={enTete} etat={etat} etiquette={etiquette}>
      <p className={styles.titre}>{carte.message}</p>
      <p className={styles.resume}>
        {carte.nom_fournisseur} · {carte.nom_modele} · {NOM_USAGE[carte.usage].toLowerCase()} ·{' '}
        {prixAffiche(carte.devis)}
      </p>
      <p className={styles.detail}>{carte.detail}</p>
      <ul className={styles.apres} aria-label="Dépense et plafond">
        <li>
          Déjà dépensé {nomPlafond} : {texteMontant(blocage.deja)} · plafond {texteMontant(blocage.plafond)}
        </li>
      </ul>
      {etat === 'expiree' ? (
        <p className={styles.resume}>Sans réponse</p>
      ) : (
        <>
          <label className={styles.champ} htmlFor={`${id}-plafond`}>
            {duProjet ? 'Nouveau plafond du projet, en dollars' : 'Nouveau plafond du mois, en dollars'}
            <input
              id={`${id}-plafond`}
              className={`${styles.saisie} ${styles.saisieMontant}`}
              inputMode="decimal"
              value={saisie}
              aria-invalid={erreur ? true : undefined}
              aria-describedby={erreur ? `${id}-erreur` : undefined}
              onChange={(e) => setSaisie(e.target.value)}
            />
          </label>
          {erreur && (
            <p id={`${id}-erreur`} className={styles.erreurChamp} role="alert">
              {erreur}
            </p>
          )}
          <div className={styles.actions}>
            <Bouton variante="principal" taille="petite" disabled={enCours} onClick={() => void relever()}>
              Relever le plafond
            </Bouton>
            <Bouton variante="discret" taille="petite" disabled={enCours} onClick={() => onRepondre({ releve: false })}>
              Faire sans
            </Bouton>
          </div>
        </>
      )}
    </Carte>
  )
}
