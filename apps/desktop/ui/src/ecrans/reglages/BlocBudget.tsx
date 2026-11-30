import { useState, type FormEvent } from 'react'
import { invoke } from '@tauri-apps/api/core'
import { Bouton } from '../../composants/Bouton'
import type { VueBudget } from '../../types'
import { messageErreur } from './erreurs'
import { montantDepuisSaisie, saisieDepuisMontant, texteMontant } from './montant'
import styles from './Reglages.module.css'

type Props = { budget: VueBudget; onChange: () => void }

/** « Ce mois-ci 4,12 $ / 30 $ plafond mensuel · modifier ». Le plafond suggéré se propose, il ne s'impose pas. */
export function BlocBudget({ budget, onChange }: Props) {
  const [edition, setEdition] = useState(false)
  const [saisie, setSaisie] = useState('')
  const [erreur, setErreur] = useState<string | null>(null)

  function ouvrir() {
    setSaisie(saisieDepuisMontant(budget.plafond_mensuel ?? budget.plafond_suggere))
    setErreur(null)
    setEdition(true)
  }

  async function ecrire(montant: number | null) {
    try {
      await invoke('plafond_mensuel_ecrire', { montant })
      setEdition(false)
      onChange()
    } catch (e) {
      setErreur(messageErreur(e))
    }
  }

  function valider(ev: FormEvent) {
    ev.preventDefault()
    const m = montantDepuisSaisie(saisie)
    if (m === null) {
      setErreur('Écris un montant en dollars, par exemple 30.')
      return
    }
    void ecrire(m)
  }

  const plafond = budget.plafond_mensuel
  return (
    <section className={styles.bloc} aria-label="Budget du mois">
      <div className={styles.rangee}>
        <span className={styles.doux}>Ce mois-ci</span>
        <span className={styles.grand}>{texteMontant(budget.depense_mois)}</span>
        {plafond !== null ? (
          <span className={styles.doux}>/ {texteMontant(plafond)} plafond mensuel</span>
        ) : (
          <span className={styles.doux}>· pas de plafond</span>
        )}
        {!edition && (
          <button type="button" className={styles.lien} onClick={ouvrir}>
            {plafond !== null ? 'modifier' : 'fixer un plafond'}
          </button>
        )}
      </div>
      {!edition && plafond === null && (
        <p className={styles.note}>Tu peux en fixer un : {texteMontant(budget.plafond_suggere)} par mois, par exemple. À toi de voir.</p>
      )}
      {edition && (
        <form className={styles.rangee} onSubmit={valider}>
          <label className={styles.etiquetteChamp}>
            Plafond mensuel (en dollars)
            <input
              className={`${styles.champ} ${styles.champCourt}`}
              inputMode="decimal"
              value={saisie}
              onChange={(e) => setSaisie(e.target.value)}
              autoFocus
            />
          </label>
          <Bouton type="submit" variante="principal" taille="petite">
            Enregistrer
          </Bouton>
          <Bouton taille="petite" onClick={() => void ecrire(null)}>
            Pas de plafond
          </Bouton>
          <Bouton taille="petite" variante="discret" onClick={() => setEdition(false)}>
            Annuler
          </Bouton>
        </form>
      )}
      {erreur && (
        <p role="alert" className={styles.erreur}>
          {erreur}
        </p>
      )}
    </section>
  )
}
