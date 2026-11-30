import { useId, useState } from 'react'
import { invoke } from '@tauri-apps/api/core'
import type { CarteCleManquante as DonneesCle, ErreurCle, OptionCle, ReponseCleManquante } from '../../../types'
import { Bouton } from '../../../composants/Bouton'
import { texteMontant } from '../../../composants/montant'
import { Carte, type EtatCarte } from './Carte'
import { NOM_USAGE, prixAffiche } from './CarteCout'
import styles from './Carte.module.css'

type Props = {
  carte: DonneesCle
  etat: EtatCarte
  reponse?: ReponseCleManquante
  onRepondre: (reponse: ReponseCleManquante) => void
}

/** L'erreur d'une commande de clé, sous la forme `ErreurCle` ou en simple texte. */
function lireErreur(e: unknown): { message: string; peutForcer: boolean } {
  if (e && typeof e === 'object' && 'message' in e) {
    const { message, peut_forcer } = e as Partial<ErreurCle>
    return { message: String(message), peutForcer: peut_forcer === true }
  }
  return { message: String(e), peutForcer: false }
}

const ARTICLE = {
  video: 'une vidéo',
  image: 'une image',
  voix: 'une voix',
} as const

function ouvrirLien(url: string) {
  invoke('plugin:opener|open_url', { url }).catch(() => {
    window.open(url, '_blank', 'noopener,noreferrer')
  })
}

export function CarteCleManquante({ carte, etat, reponse, onRepondre }: Props) {
  const id = useId()
  const [choisie, setChoisie] = useState<OptionCle | null>(null)
  // La clé ne vit que dans ce champ : jamais dans une réponse, un journal ou le fil.
  const [cle, setCle] = useState('')
  const [test, setTest] = useState(false)
  const [erreur, setErreur] = useState<{
    message: string
    peutForcer: boolean
  } | null>(null)
  const [valide, setValide] = useState(false)
  const etiquette = `Clé manquante : ${NOM_USAGE[carte.usage]} · ${carte.texte}`
  const enTete = `Agent · ${NOM_USAGE[carte.usage].toLowerCase()} à générer`

  if (etat === 'repondue') {
    const f =
      reponse?.fournisseur != null ? carte.options.find((o) => o.fournisseur === reponse.fournisseur) : undefined
    return (
      <Carte enTete={enTete} etat={etat} etiquette={etiquette}>
        <p className={styles.note}>{carte.texte}</p>
        <p className={styles.resume}>
          {reponse?.fournisseur != null ? (
            <>
              <strong>Clé valide, enregistrée</strong> · {f?.nom ?? reponse.fournisseur}
            </>
          ) : (
            <strong>Tu as préféré faire sans</strong>
          )}
        </p>
      </Carte>
    )
  }

  async function enregistrer(sansTest: boolean) {
    if (!choisie || cle.trim() === '') return
    const fournisseur = choisie.fournisseur
    const envoyee = cle
    setErreur(null)
    setTest(true)
    try {
      await invoke('cle_enregistrer', { fournisseur, cle: envoyee, sansTest })
      setCle('')
      setValide(true)
      onRepondre({ fournisseur })
    } catch (e) {
      // La clé reste dans le champ pour être corrigée ou forcée.
      setErreur(lireErreur(e))
    } finally {
      setTest(false)
    }
  }

  return (
    <Carte enTete={enTete} etat={etat} etiquette={etiquette}>
      {choisie === null ? (
        <>
          <p id={`${id}-q`} className={styles.titre}>
            Il faut générer {ARTICLE[carte.usage]}. Tu n’as pas encore de fournisseur{' '}
            {NOM_USAGE[carte.usage].toLowerCase()}.
          </p>
          <p className={styles.note}>{carte.texte}</p>
          {etat === 'expiree' ? (
            <p className={styles.resume}>Sans réponse</p>
          ) : (
            <div role="group" aria-labelledby={`${id}-q`} className={styles.options}>
              {carte.options.map((o) => (
                <button key={o.fournisseur} type="button" className={styles.option} onClick={() => setChoisie(o)}>
                  <span className={styles.optionTexte}>
                    <span className={styles.optionLibelle}>Ajouter une clé {o.nom}</span>
                    <span className={styles.optionDetail}>
                      {o.nom_modele} · ce plan coûterait {prixAffiche(o.devis)}
                    </span>
                  </span>
                  <span className={styles.fleche} aria-hidden="true">
                    →
                  </span>
                </button>
              ))}
              <button type="button" className={styles.option} onClick={() => onRepondre({ fournisseur: null })}>
                <span className={styles.optionTexte}>
                  <span className={styles.optionLibelle}>Faire sans</span>
                  <span className={styles.optionDetail}>Gratuit</span>
                </span>
                <span className={styles.fleche} aria-hidden="true">
                  →
                </span>
              </button>
            </div>
          )}
        </>
      ) : (
        <>
          <label className={styles.champ} htmlFor={`${id}-cle`}>
            Ta clé {choisie.nom}
            <input
              id={`${id}-cle`}
              className={styles.saisie}
              type="password"
              autoComplete="off"
              autoCorrect="off"
              autoCapitalize="off"
              spellCheck={false}
              autoFocus
              value={cle}
              disabled={test || valide}
              aria-invalid={erreur ? true : undefined}
              aria-describedby={`${id}-info${erreur ? ` ${id}-erreur` : ''}`}
              onChange={(e) => {
                setCle(e.target.value)
                setErreur(null)
              }}
            />
          </label>
          <p id={`${id}-info`} className={styles.detail}>
            Rangée dans le coffre de ton système.
            {choisie.aide ? ` ${choisie.aide}` : ''} Ce plan coûterait {texteMontant(choisie.devis)} avec{' '}
            {choisie.nom_modele}.
          </p>
          <p className={styles.detail}>
            <a
              className={styles.lienExterne}
              href={choisie.lien}
              target="_blank"
              rel="noopener noreferrer"
              onClick={(e) => {
                e.preventDefault()
                ouvrirLien(choisie.lien)
              }}
            >
              Où trouver ma clé ?
            </a>
          </p>
          {erreur && (
            <p id={`${id}-erreur`} className={styles.erreurChamp} role="alert">
              {erreur.message}
            </p>
          )}
          {valide && (
            <p className={styles.resume} role="status">
              <strong>Clé valide, enregistrée</strong>
            </p>
          )}
          <div className={styles.actions}>
            <Bouton
              variante="principal"
              taille="petite"
              disabled={test || valide || cle.trim() === ''}
              onClick={() => void enregistrer(false)}
            >
              {test ? 'Test en cours…' : 'Tester et enregistrer'}
            </Bouton>
            {erreur?.peutForcer && (
              <Bouton variante="fantome" taille="petite" disabled={test} onClick={() => void enregistrer(true)}>
                Enregistrer quand même
              </Bouton>
            )}
            <Bouton
              variante="discret"
              taille="petite"
              disabled={test || valide}
              onClick={() => {
                setChoisie(null)
                setCle('')
                setErreur(null)
              }}
            >
              Retour
            </Bouton>
          </div>
        </>
      )}
    </Carte>
  )
}
