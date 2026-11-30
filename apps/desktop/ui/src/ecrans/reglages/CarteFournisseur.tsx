import { useState, type FormEvent } from 'react'
import { invoke } from '@tauri-apps/api/core'
import { Bouton } from '../../composants/Bouton'
import type { VueFournisseur } from '../../types'
import { erreurCle, messageErreur } from './erreurs'
import styles from './Reglages.module.css'

type Props = { fournisseur: VueFournisseur; onChange: () => void }

/** Un fournisseur : description, modèles et prix, état de la clé. La clé saisie ne vit que dans ce composant. */
export function CarteFournisseur({ fournisseur: f, onChange }: Props) {
  const [ajout, setAjout] = useState(false)
  const [cle, setCle] = useState('')
  const [occupe, setOccupe] = useState(false)
  const [erreur, setErreur] = useState<string | null>(null)
  const [peutForcer, setPeutForcer] = useState(false)
  const [info, setInfo] = useState<string | null>(null)

  function fermer() {
    setAjout(false)
    setCle('')
    setErreur(null)
    setPeutForcer(false)
  }

  async function enregistrer(sansTest: boolean) {
    setOccupe(true)
    setErreur(null)
    setInfo(null)
    try {
      await invoke('cle_enregistrer', sansTest ? { fournisseur: f.id, cle, sansTest: true } : { fournisseur: f.id, cle })
      fermer()
      setInfo('Clé enregistrée dans le coffre de ton système.')
      onChange()
    } catch (e) {
      const ec = erreurCle(e)
      setErreur(ec?.message ?? messageErreur(e))
      setPeutForcer(ec?.peut_forcer ?? false)
    } finally {
      setOccupe(false)
    }
  }

  function envoyer(ev: FormEvent) {
    ev.preventDefault()
    if (cle.trim() !== '') void enregistrer(false)
  }

  async function tester() {
    setOccupe(true)
    setErreur(null)
    setInfo(null)
    try {
      await invoke('cle_tester', { fournisseur: f.id })
      setInfo('La clé fonctionne.')
    } catch (e) {
      setErreur(erreurCle(e)?.message ?? messageErreur(e))
    } finally {
      setOccupe(false)
    }
  }

  async function retirer() {
    setOccupe(true)
    setErreur(null)
    setInfo(null)
    try {
      await invoke('cle_retirer', { fournisseur: f.id })
      onChange()
    } catch (e) {
      setErreur(erreurCle(e)?.message ?? messageErreur(e))
    } finally {
      setOccupe(false)
    }
  }

  return (
    <li className={styles.carte} aria-label={f.nom}>
      <div className={styles.carteTete}>
        <h4 className={styles.nom}>{f.nom}</h4>
        {f.cle_presente && (
          <span className={styles.cleOk}>
            Clé ajoutée ✓{f.apercu_cle ? ` · ${f.apercu_cle}` : ''}
          </span>
        )}
      </div>
      <p className={styles.note}>{f.description}</p>
      <ul className={styles.modeles}>
        {f.modeles.map((m) => (
          <li key={m.id} className={styles.modele}>
            <span>{m.nom}</span>
            <span className={styles.prix}>{m.gratuit ? `gratuit${m.gratuit_jusqu_a ? ` · ${m.gratuit_jusqu_a}` : ''}` : m.prix}</span>
          </li>
        ))}
      </ul>
      {!ajout && (
        <div className={styles.actions}>
          {f.cle_presente ? (
            <>
              <Bouton taille="petite" disabled={occupe} onClick={() => void tester()} aria-label={`Tester la clé ${f.nom}`}>
                Tester
              </Bouton>
              <Bouton taille="petite" variante="discret" disabled={occupe} onClick={() => void retirer()} aria-label={`Retirer la clé ${f.nom}`}>
                Retirer
              </Bouton>
              <Bouton taille="petite" variante="discret" onClick={() => setAjout(true)} aria-label={`Remplacer la clé ${f.nom}`}>
                Remplacer
              </Bouton>
            </>
          ) : (
            <Bouton taille="petite" onClick={() => setAjout(true)} aria-label={`Ajouter une clé ${f.nom}`}>
              Ajouter une clé
            </Bouton>
          )}
        </div>
      )}
      {ajout && (
        <form className={styles.formulaire} onSubmit={envoyer}>
          <label className={styles.etiquetteChamp}>
            {f.libelle_cle}
            <input
              type="password"
              autoComplete="off"
              spellCheck={false}
              className={`${styles.champ} ${styles.champCle}`}
              value={cle}
              onChange={(e) => setCle(e.target.value)}
              autoFocus
            />
          </label>
          <p className={styles.note}>
            <a className={styles.lien} href={f.lien_cle} target="_blank" rel="noreferrer">
              Où trouver ma clé ?
            </a>
            {f.aide_cle ? ` ${f.aide_cle}` : ''}
          </p>
          <div className={styles.actions}>
            <Bouton type="submit" variante="principal" taille="petite" disabled={occupe || cle.trim() === ''}>
              {occupe ? 'Vérification…' : 'Tester et enregistrer'}
            </Bouton>
            {peutForcer && (
              <Bouton taille="petite" disabled={occupe} onClick={() => void enregistrer(true)}>
                Enregistrer quand même
              </Bouton>
            )}
            <Bouton taille="petite" variante="discret" onClick={fermer}>
              Annuler
            </Bouton>
          </div>
        </form>
      )}
      {erreur && (
        <p role="alert" className={styles.erreur}>
          {erreur}
        </p>
      )}
      {info && (
        <p role="status" className={styles.note}>
          {info}
        </p>
      )}
    </li>
  )
}
