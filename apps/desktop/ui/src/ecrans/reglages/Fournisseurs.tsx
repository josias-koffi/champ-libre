import { useCallback, useEffect, useState } from 'react'
import { invoke } from '@tauri-apps/api/core'
import { listen } from '@tauri-apps/api/event'
import { Bouton } from '../../composants/Bouton'
import type { EtatGeneration, PayloadPreparationGeneration, VueBudget, VueFournisseurs } from '../../types'
import { BlocBudget } from './BlocBudget'
import { CarteFournisseur } from './CarteFournisseur'
import { messageErreur } from './erreurs'
import styles from './Reglages.module.css'

/** « Fournisseurs et clés » : budget, une rubrique par usage (voie gratuite d'abord), état des outils. */
export function Fournisseurs() {
  const [vue, setVue] = useState<VueFournisseurs | null>(null)
  const [budget, setBudget] = useState<VueBudget | null>(null)
  const [erreur, setErreur] = useState<string | null>(null)

  const lireVue = useCallback(async (commande: 'fournisseurs_lister' | 'fournisseurs_recharger') => {
    try {
      setVue(await invoke<VueFournisseurs>(commande))
      setErreur(null)
    } catch (e) {
      setErreur(messageErreur(e))
    }
  }, [])

  const lireBudget = useCallback(async () => {
    try {
      setBudget(await invoke<VueBudget>('budget_lire', {}))
    } catch (e) {
      setErreur(messageErreur(e))
    }
  }, [])

  useEffect(() => {
    void lireVue('fournisseurs_lister')
    void lireBudget()
  }, [lireVue, lireBudget])

  return (
    <div className={styles.contenu}>
      <h1 className={styles.titre}>Fournisseurs et clés</h1>
      <p className={styles.intro}>
        Chaque usage a sa voie gratuite. Ajoute une clé seulement pour ce que tu veux générer ; elle reste dans le coffre de ton
        système, jamais dans un fichier.
      </p>
      {erreur && (
        <p role="alert" className={styles.erreur}>
          {erreur}
        </p>
      )}
      {vue?.coffre_indisponible && (
        <p role="alert" className={styles.bandeau}>
          Le coffre de ton système n’est pas disponible, donc les clés ne peuvent pas être gardées. {vue.coffre_indisponible}
        </p>
      )}
      {budget && <BlocBudget budget={budget} onChange={() => void lireBudget()} />}
      <OutilsGeneration />
      {vue === null && !erreur && <p className={styles.note}>Lecture des fournisseurs…</p>}
      {vue?.usages.map((u) => (
        <section key={u.usage} className={styles.usage} aria-labelledby={`usage-${u.usage}`}>
          <h3 id={`usage-${u.usage}`} className={styles.usageTitre}>
            {u.titre}
          </h3>
          <ul style={{ listStyle: 'none', margin: 0, padding: 0, display: 'flex', flexDirection: 'column', gap: 'var(--espace-3)' }}>
            <li className={`${styles.carte} ${styles.carteGratuite}`} aria-label={`Voie gratuite : ${u.voie_gratuite.libelle}`}>
              <div className={styles.carteTete}>
                <h4 className={styles.nom}>{u.voie_gratuite.libelle}</h4>
                <span className={styles.pastille}>Gratuit</span>
              </div>
              <p className={styles.note}>{u.voie_gratuite.detail}</p>
            </li>
            {u.fournisseurs.map((f) => (
              <CarteFournisseur
                key={f.id}
                fournisseur={f}
                onChange={() => {
                  void lireVue('fournisseurs_lister')
                }}
              />
            ))}
          </ul>
        </section>
      ))}
      {vue && vue.avertissements.length > 0 && (
        <details className={styles.repli}>
          <summary>
            {vue.avertissements.length} fichier{vue.avertissements.length > 1 ? 's' : ''} de fournisseur ignoré
            {vue.avertissements.length > 1 ? 's' : ''}
          </summary>
          <ul>
            {vue.avertissements.map((a) => (
              <li key={a.fichier}>
                <strong>{a.fichier}</strong> : {a.erreur}
              </li>
            ))}
          </ul>
        </details>
      )}
      {vue && (
        <div className={styles.rangee}>
          {vue.dossier_fichiers && <p className={styles.note}>Tes fournisseurs à toi : {vue.dossier_fichiers}</p>}
          <Bouton taille="petite" onClick={() => void lireVue('fournisseurs_recharger')}>
            Recharger
          </Bouton>
        </div>
      )}
      <footer className={styles.pied}>
        <p className={styles.note}>Prix indicatifs, vérifiés chez chaque fournisseur.</p>
      </footer>
    </div>
  )
}

/** Les outils de génération (Node, pilote des fournisseurs) : prêts, ou à préparer maintenant. */
function OutilsGeneration() {
  const [etat, setEtat] = useState<EtatGeneration | null>(null)
  const [message, setMessage] = useState<string | null>(null)
  const [echec, setEchec] = useState(false)

  useEffect(() => {
    let actif = true
    invoke<EtatGeneration>('generation_etat')
      .then((e) => actif && setEtat(e))
      .catch(() => {})
    let desabonner: (() => void) | undefined
    listen<PayloadPreparationGeneration>('generation:preparation', (ev) => {
      const { etape, message: m } = ev.payload
      setMessage(m)
      setEchec(etape === 'echec')
      setEtat({ pret: etape === 'pret', en_preparation: etape === 'installation' })
    }).then((d) => {
      if (actif) desabonner = d
      else d()
    })
    return () => {
      actif = false
      desabonner?.()
    }
  }, [])

  async function preparer() {
    setEchec(false)
    setMessage(null)
    setEtat({ pret: false, en_preparation: true })
    try {
      await invoke('generation_preparer')
    } catch (e) {
      setEchec(true)
      setMessage(messageErreur(e))
      setEtat({ pret: false, en_preparation: false })
    }
  }

  if (!etat) return null
  return (
    <section className={styles.bloc} aria-label="Outils de génération">
      <div className={styles.rangee}>
        {etat.pret ? (
          <span>Outils de génération prêts</span>
        ) : etat.en_preparation ? (
          <span role="status">Préparation des outils de génération…</span>
        ) : (
          <>
            <span>Pas encore préparés</span>
            <Bouton taille="petite" onClick={() => void preparer()}>
              Préparer maintenant
            </Bouton>
          </>
        )}
      </div>
      {message && (
        <p role={echec ? 'alert' : 'status'} className={echec ? styles.erreur : styles.note}>
          {message}
        </p>
      )}
    </section>
  )
}
