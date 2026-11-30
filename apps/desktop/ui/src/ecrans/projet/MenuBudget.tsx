import { useEffect, useId, useRef, useState, type FormEvent } from 'react'
import { invoke } from '@tauri-apps/api/core'
import { Bouton } from '../../composants/Bouton'
import type { LigneCout, StatutCout, VueBudget } from '../../types'
import { montantDepuisSaisie, saisieDepuisMontant, texteMontant } from '../reglages/montant'
import styles from './MenuBudget.module.css'

const STATUTS: Record<StatutCout, string> = { reussie: 'réussie', echouee: 'échouée', annulee: 'annulée' }
const DERNIERES = 10

type Props = {
  /** Chemin relatif du projet. */
  projet: string
  onOuvrirReglages?: () => void
}

function message(e: unknown): string {
  if (typeof e === 'string') return e
  if (e && typeof e === 'object' && 'message' in e) return String((e as { message: unknown }).message)
  return String(e)
}

function dateCourte(iso: string): string {
  const d = new Date(iso)
  if (Number.isNaN(d.getTime())) return iso
  return d.toLocaleString('fr-FR', { day: '2-digit', month: '2-digit', hour: '2-digit', minute: '2-digit' })
}

/** Menu « Budget » de l'en-tête du projet : dépense et plafond du projet, du mois, et les dernières générations. */
export function MenuBudget({ projet, onOuvrirReglages }: Props) {
  const [ouvert, setOuvert] = useState(false)
  const [budget, setBudget] = useState<VueBudget | null>(null)
  const [couts, setCouts] = useState<LigneCout[]>([])
  const [erreur, setErreur] = useState<string | null>(null)
  const [edition, setEdition] = useState(false)
  const [saisie, setSaisie] = useState('')
  const id = useId()
  const racine = useRef<HTMLDivElement>(null)
  const bouton = useRef<HTMLButtonElement>(null)

  async function lire() {
    try {
      const [b, c] = await Promise.all([
        invoke<VueBudget>('budget_lire', { projet }),
        invoke<LigneCout[]>('couts_lire', { projet }),
      ])
      setBudget(b)
      setCouts(c)
      setErreur(null)
    } catch (e) {
      setErreur(message(e))
    }
  }

  useEffect(() => {
    if (ouvert) void lire()
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [ouvert, projet])

  useEffect(() => {
    if (!ouvert) return
    const surClic = (e: MouseEvent) => {
      if (!racine.current?.contains(e.target as Node)) setOuvert(false)
    }
    document.addEventListener('mousedown', surClic)
    return () => document.removeEventListener('mousedown', surClic)
  }, [ouvert])

  async function ecrire(montant: number | null) {
    try {
      await invoke('projet_plafond_ecrire', { projet, montant })
      setEdition(false)
      await lire()
    } catch (e) {
      setErreur(message(e))
    }
  }

  function valider(ev: FormEvent) {
    ev.preventDefault()
    const m = montantDepuisSaisie(saisie)
    if (m === null) {
      setErreur('Écris un montant en dollars, par exemple 10.')
      return
    }
    void ecrire(m)
  }

  const plafondProjet = budget?.projet?.plafond ?? null
  const dernieres = couts.slice(-DERNIERES).reverse()

  return (
    <div
      ref={racine}
      className={styles.racine}
      onKeyDown={(e) => {
        if (e.key === 'Escape' && ouvert) {
          e.stopPropagation()
          setOuvert(false)
          bouton.current?.focus()
        }
      }}
    >
      <button
        ref={bouton}
        type="button"
        className={styles.bouton}
        aria-haspopup="dialog"
        aria-expanded={ouvert}
        aria-controls={ouvert ? `${id}-budget` : undefined}
        onClick={() => setOuvert((o) => !o)}
      >
        Budget
        <span aria-hidden="true" className={styles.chevron}>
          {'▾'}
        </span>
      </button>
      {ouvert && (
        <div id={`${id}-budget`} role="dialog" aria-label="Budget du projet" className={styles.panneau}>
          {erreur && (
            <p role="alert" className={styles.erreur}>
              {erreur}
            </p>
          )}
          {budget && (
            <>
              <div className={styles.ligne}>
                <span className={styles.doux}>Ce projet</span>
                <span className={styles.valeur}>{texteMontant(budget.projet?.depense ?? 0)}</span>
                <span className={styles.doux}>
                  {plafondProjet !== null ? `/ ${texteMontant(plafondProjet)} plafond` : '· pas de plafond'}
                </span>
                {!edition && (
                  <button
                    type="button"
                    className={styles.lien}
                    onClick={() => {
                      setSaisie(plafondProjet !== null ? saisieDepuisMontant(plafondProjet) : '')
                      setErreur(null)
                      setEdition(true)
                    }}
                  >
                    {plafondProjet !== null ? 'modifier' : 'fixer un plafond'}
                  </button>
                )}
              </div>
              {edition && (
                <form className={styles.actions} onSubmit={valider}>
                  <label className={styles.etiquette}>
                    Plafond du projet (en dollars)
                    <input className={styles.champ} inputMode="decimal" value={saisie} onChange={(e) => setSaisie(e.target.value)} autoFocus />
                  </label>
                  <Bouton type="submit" variante="principal" taille="petite">
                    Enregistrer
                  </Bouton>
                  <Bouton taille="petite" onClick={() => void ecrire(null)}>
                    Aucun plafond
                  </Bouton>
                  <Bouton taille="petite" variante="discret" onClick={() => setEdition(false)}>
                    Annuler
                  </Bouton>
                </form>
              )}
              <div className={styles.ligne}>
                <span className={styles.doux}>Ce mois-ci, tous projets</span>
                <span className={styles.valeur}>{texteMontant(budget.depense_mois)}</span>
                <span className={styles.doux}>
                  {budget.plafond_mensuel !== null ? `/ ${texteMontant(budget.plafond_mensuel)} plafond mensuel` : '· pas de plafond mensuel'}
                </span>
              </div>
              {onOuvrirReglages && (
                <button
                  type="button"
                  className={styles.lien}
                  style={{ alignSelf: 'flex-start' }}
                  onClick={() => {
                    setOuvert(false)
                    onOuvrirReglages()
                  }}
                >
                  Réglages des fournisseurs
                </button>
              )}
              <h3 className={styles.titre}>Dernières générations</h3>
              {dernieres.length === 0 ? (
                <p className={styles.note}>Rien n’a encore été généré dans ce projet.</p>
              ) : (
                <ul className={styles.liste}>
                  {dernieres.map((c, i) => (
                    <li key={`${c.date}-${i}`} className={styles.cout}>
                      <div className={styles.coutTete}>
                        <span>
                          {c.fournisseur} · {c.modele}
                        </span>
                        <span className={styles.valeur}>{texteMontant(c.reel ?? c.devis)}</span>
                      </div>
                      <span className={styles.note}>
                        {dateCourte(c.date)} · {STATUTS[c.statut]}
                        {c.fichier ? ` · ${c.fichier}` : ''}
                      </span>
                    </li>
                  ))}
                </ul>
              )}
            </>
          )}
        </div>
      )}
    </div>
  )
}
