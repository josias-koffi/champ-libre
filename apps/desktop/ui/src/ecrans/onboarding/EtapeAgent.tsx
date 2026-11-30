import { useCallback, useEffect, useState, type FormEvent } from 'react'
import { invoke } from '@tauri-apps/api/core'
import { Bouton } from '../../composants/Bouton'
import type { EtatAgent, GenreAgent } from '../../types'
import { Cadre, ouvrirAdresse } from './Cadre'
import styles from './Onboarding.module.css'

type Props = {
  onRetour: () => void
  onSuivant: () => void
  /** « Passer cette étape » : on choisira l'agent plus tard, dans les réglages. */
  onPasser: () => void
  /** « Explorer le projet d'exemple, sans agent » (`exemple_ouvrir`, puis ouverture du projet). */
  onExemple: () => Promise<void>
}

const AGENTS: { genre: GenreAgent; nom: string; guide: string }[] = [
  { genre: 'claude_code', nom: 'Claude Code', guide: 'https://docs.anthropic.com/en/docs/claude-code/setup' },
  { genre: 'codex', nom: 'Codex', guide: 'https://github.com/openai/codex#installing-and-running-codex-cli' },
  { genre: 'gemini', nom: 'Gemini CLI', guide: 'https://github.com/google-gemini/gemini-cli#quick-install' },
]

const message = (e: unknown) => (e instanceof Error ? e.message : String(e))

/** Étape 2 : l'agent qui monte les vidéos, parmi ceux de l'ordinateur. */
export function EtapeAgent({ onRetour, onSuivant, onPasser, onExemple }: Props) {
  const [etat, setEtat] = useState<EtatAgent | null>(null)
  const [selection, setSelection] = useState<GenreAgent | null>(null)
  const [erreur, setErreur] = useState<string | null>(null)
  const [enCours, setEnCours] = useState(false)
  const [cleOuverte, setCleOuverte] = useState(false)
  const [clePresente, setClePresente] = useState(false)
  const [saisie, setSaisie] = useState('')

  const appliquer = useCallback((e: EtatAgent) => {
    setEtat(e)
    setSelection((s) => s ?? e.choisi ?? 'claude_code')
  }, [])

  useEffect(() => {
    let actif = true
    invoke<EtatAgent>('agent_etat')
      .then((e) => actif && appliquer(e))
      .catch((e: unknown) => actif && setErreur(message(e)))
    invoke<boolean>('agent_cle_presente')
      .then((p) => actif && setClePresente(p))
      .catch(() => {})
    return () => {
      actif = false
    }
  }, [appliquer])

  const trouve = (g: GenreAgent) => etat?.trouves.find((a) => a.genre === g)
  const actuel = AGENTS.find((a) => a.genre === selection) ?? AGENTS[0]
  const actuelTrouve = trouve(actuel.genre)

  async function continuer() {
    setEnCours(true)
    setErreur(null)
    try {
      await invoke<EtatAgent>('agent_choisir', { genre: actuel.genre })
      onSuivant()
    } catch (e) {
      setErreur(message(e))
      setEnCours(false)
    }
  }

  async function relancer() {
    setEnCours(true)
    setErreur(null)
    try {
      appliquer(await invoke<EtatAgent>('agent_redetecter'))
    } catch (e) {
      setErreur(message(e))
    }
    setEnCours(false)
  }

  async function exemple() {
    setEnCours(true)
    setErreur(null)
    try {
      await onExemple()
    } catch (e) {
      setErreur(message(e))
      setEnCours(false)
    }
  }

  async function ouvrirGuide() {
    try {
      await ouvrirAdresse(actuel.guide)
    } catch (e) {
      setErreur(`Impossible d’ouvrir le guide : ${message(e)}. Adresse : ${actuel.guide}`)
    }
  }

  async function rangerCle(e: FormEvent) {
    e.preventDefault()
    setErreur(null)
    try {
      await invoke('agent_cle_enregistrer', { cle: saisie })
      setSaisie('')
      setClePresente(true)
    } catch (err) {
      setErreur(message(err))
    }
  }

  async function retirerCle() {
    setErreur(null)
    try {
      await invoke('agent_cle_retirer')
      setClePresente(false)
    } catch (err) {
      setErreur(message(err))
    }
  }

  return (
    <Cadre
      etape={2}
      titre="Ton agent"
      phrase="C’est lui qui monte tes vidéos. Champ Libre utilise ton propre abonnement, sur ton ordinateur."
      largeur={640}
      onRetour={onRetour}
    >
      <div role="radiogroup" aria-label="Choisir un agent" className={styles.agents}>
        {AGENTS.map((a) => {
          const t = trouve(a.genre)
          const choisi = a.genre === actuel.genre
          const avecCle = a.genre === 'claude_code' && clePresente
          return (
            <button
              key={a.genre}
              type="button"
              role="radio"
              aria-checked={choisi}
              className={`${styles.agent} ${choisi ? styles.agentChoisi : ''}`}
              onClick={() => setSelection(a.genre)}
            >
              <span className={styles.rond}>
                <span className={styles.point} />
              </span>
              <span className={styles.agentTexte}>
                <span className={styles.agentNom}>{a.nom}</span>
                <span className={styles.agentDesc}>
                  {!etat
                    ? 'Recherche en cours…'
                    : t
                      ? `Trouvé sur cet ordinateur${t.version ? ` · ${t.version}` : ''}${avecCle ? ' · clé API rangée' : ''}`
                      : 'Pas encore installé'}
                </span>
              </span>
              {etat && (
                <span className={`${styles.statut} ${t ? styles.statutPret : ''}`}>{t ? 'Prêt' : 'À installer'}</span>
              )}
            </button>
          )
        })}
      </div>

      {etat && !actuelTrouve && (
        <p className={styles.note}>
          {actuel.nom} n’est pas encore installé. Il s’installe en deux minutes, puis Champ Libre le trouve tout seul.{' '}
          <button type="button" className={styles.lien} onClick={() => void ouvrirGuide()}>
            Voir le guide d’installation
          </button>
        </p>
      )}
      {etat?.probleme && actuelTrouve && <p className={styles.note}>{etat.probleme}</p>}

      {cleOuverte && (
        <form className={styles.cle} onSubmit={(e) => void rangerCle(e)}>
          <label className={styles.etiquette}>
            Clé API de Claude Code
            <span className={styles.cleLigne}>
              <input
                className={styles.champ}
                type="password"
                autoComplete="off"
                spellCheck={false}
                placeholder={clePresente ? '•••• (une clé est rangée)' : 'sk-ant-…'}
                value={saisie}
                onChange={(e) => setSaisie(e.target.value)}
              />
              <Bouton variante="principal" type="submit" disabled={saisie.trim() === ''}>
                Ranger la clé
              </Bouton>
            </span>
          </label>
          <p className={styles.phrase}>
            Elle va dans le coffre de ton ordinateur, jamais dans un fichier. Claude Code la reçoit au lancement ; tu
            n’as plus besoin de te connecter.
          </p>
          {clePresente && (
            <button type="button" className={styles.lien} onClick={() => void retirerCle()}>
              Retirer la clé rangée
            </button>
          )}
        </form>
      )}

      {erreur && (
        <p role="alert" className={styles.erreur}>
          {erreur}
        </p>
      )}

      <div className={styles.bas}>
        <div className={styles.liens}>
          <button type="button" className={styles.lien} onClick={() => setCleOuverte((o) => !o)}>
            Utiliser une clé API à la place
          </button>
          <button type="button" className={styles.lien} onClick={() => void exemple()} disabled={enCours}>
            Explorer le projet d’exemple, sans agent
          </button>
          <button type="button" className={styles.lien} onClick={onPasser} disabled={enCours}>
            Passer cette étape
          </button>
        </div>
        {actuelTrouve ? (
          <Bouton variante="principal" className={styles.grosBouton} onClick={() => void continuer()} disabled={enCours}>
            Continuer avec {actuel.nom}
          </Bouton>
        ) : (
          <Bouton variante="principal" className={styles.grosBouton} onClick={() => void relancer()} disabled={enCours || !etat}>
            Relancer la recherche
          </Bouton>
        )}
      </div>
    </Cadre>
  )
}
