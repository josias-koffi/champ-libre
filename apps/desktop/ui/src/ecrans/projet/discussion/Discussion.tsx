import { useEffect, useLayoutEffect, useMemo, useRef, useState, type KeyboardEvent, type ReactNode } from 'react'
import type { EntreePlan, GenreAgent, ReponseCarte, StatutAgent } from '../../../types'
import { Bouton } from '../../../composants/Bouton'
import { Icone } from '../../../composants/Icone'
import { CarteChoix, CartePermission, CartePlan } from '../cartes'
import { PHRASES_FIN, regrouperActions, resumeActions, type GroupeActions, type Ligne, type LigneAction } from './fil'
import { Markdown } from './Markdown'
import { useDiscussion } from './useDiscussion'
import { useExemples } from '../sources/useExemples'
import styles from './Discussion.module.css'

const NOMS_AGENT: Record<GenreAgent, string> = { claude_code: 'Claude Code', codex: 'Codex', gemini: 'Gemini CLI' }

const STATUTS: Record<StatutAgent, { glyphe: string; libelle: string }> = {
  en_attente: { glyphe: '○', libelle: 'En attente' },
  en_cours: { glyphe: '◐', libelle: 'En cours' },
  fait: { glyphe: '✓', libelle: 'Fait' },
  echec: { glyphe: '✕', libelle: 'Échec' },
}

const SORTIE_MAX = 2000
const MARGE_BAS_PX = 48
const HAUTEUR_CHAMP_MAX = 140

function Statut({ statut }: { statut: StatutAgent }) {
  const s = STATUTS[statut]
  return (
    <span role="img" aria-label={s.libelle} className={`${styles.statut} ${styles[`statut_${statut}`]}`}>
      {s.glyphe}
    </span>
  )
}

function Plan({ entrees }: { entrees: EntreePlan[] }) {
  return (
    <ul className={styles.planAgent} aria-label="Étapes de l'agent">
      {entrees.map((e, i) => (
        <li key={i}>
          <Statut statut={e.statut} />
          <span>{e.texte}</span>
        </li>
      ))}
    </ul>
  )
}

function DetailAction({ ligne }: { ligne: LigneAction }) {
  switch (ligne.sorte) {
    case 'outil':
      return ligne.sortie ? (
        <details className={styles.outil}>
          <summary>
            <Statut statut={ligne.statut} />
            <span className={styles.titreOutil}>{ligne.titre}</span>
          </summary>
          <pre className={styles.sortie}>
            {ligne.sortie.length > SORTIE_MAX ? `${ligne.sortie.slice(0, SORTIE_MAX)}…` : ligne.sortie}
          </pre>
        </details>
      ) : (
        <div className={styles.outil}>
          <div className={styles.resumeOutil}>
            <Statut statut={ligne.statut} />
            <span className={styles.titreOutil}>{ligne.titre}</span>
          </div>
        </div>
      )
    case 'plan':
      return <Plan entrees={ligne.entrees} />
    case 'accorde_seul':
      return <p className={styles.discret}>Accordé seul : {ligne.titre}</p>
  }
}

function Actions({ groupe }: { groupe: GroupeActions }) {
  const [ouvert, setOuvert] = useState(false)
  const r = resumeActions(groupe.lignes)
  return (
    <div className={styles.actions}>
      <button
        type="button"
        className={`${styles.actionsBouton} ${r.echecs > 0 ? styles.actionsEchec : ''}`}
        aria-expanded={ouvert}
        onClick={() => setOuvert((o) => !o)}
      >
        <span>{r.texte}</span>
        <span aria-hidden="true" className={styles.chevron}>
          {ouvert ? '▾' : '▸'}
        </span>
      </button>
      {ouvert && (
        <div className={styles.actionsListe}>
          {groupe.lignes.map((l) => (
            <DetailAction key={l.cle} ligne={l} />
          ))}
        </div>
      )}
    </div>
  )
}

function LigneFil({
  ligne,
  onRepondre,
}: {
  ligne: Ligne
  onRepondre: (id: string, reponse: ReponseCarte) => void
}) {
  switch (ligne.sorte) {
    case 'personne':
      return <div className={styles.personne}>{ligne.texte}</div>
    case 'agent':
      return (
        <div className={styles.agent}>
          <div className={styles.texteAgent}>
            <Markdown texte={ligne.texte} />
          </div>
        </div>
      )
    case 'outil':
    case 'plan':
    case 'accorde_seul':
      return <DetailAction ligne={ligne} />
    case 'fin':
      return ligne.fin === 'termine' ? null : <p className={styles.discret}>{PHRASES_FIN[ligne.fin]}</p>
    case 'erreur':
      return (
        <p className={styles.erreur} role="alert">
          {ligne.message}
        </p>
      )
    case 'carte': {
      const { carte, etat, reponse } = ligne
      const c = carte.contenu
      if (c.type === 'permission') {
        return (
          <CartePermission
            demande={c.contenu}
            etat={etat}
            reponse={reponse?.type === 'permission' ? reponse.reponse : undefined}
            onRepondre={(r) => onRepondre(carte.id, { type: 'permission', reponse: r })}
          />
        )
      }
      if (c.type === 'plan') {
        return (
          <CartePlan
            proposition={c.contenu}
            etat={etat}
            reponse={reponse?.type === 'plan' ? reponse.reponse : undefined}
            onRepondre={(r) => onRepondre(carte.id, { type: 'plan', reponse: r })}
          />
        )
      }
      return (
        <CarteChoix
          demande={c.contenu}
          etat={etat}
          reponse={reponse?.type === 'choix' ? reponse.reponse : undefined}
          onRepondre={(r) => onRepondre(carte.id, { type: 'choix', reponse: r })}
        />
      )
    }
  }
}

/** Ce que les lecteurs d'écran entendent : le dernier message fini, jamais les morceaux en route. */
function annonceDe(fil: Ligne[], tour: boolean): string {
  if (tour) return ''
  const dernier = fil[fil.length - 1]
  if (!dernier) return ''
  if (dernier.sorte === 'agent') return `Agent : ${dernier.texte}`
  if (dernier.sorte === 'erreur') return dernier.message
  if (dernier.sorte === 'fin' && dernier.fin !== 'termine') return PHRASES_FIN[dernier.fin]
  return ''
}

type PropsDiscussion = {
  projet: string
  className?: string
  /** Ligne d'avancement des sources, au-dessus du champ de saisie. */
  barre?: ReactNode
  /** Ouvre le sélecteur de fichiers ; sans lui, pas de bouton « Ajouter une vidéo ». */
  onAjouter?: () => void
}

export function Discussion({ projet, className, barre, onAjouter }: PropsDiscussion) {
  const d = useDiscussion(projet)
  const [brouillon, setBrouillon] = useState('')
  // Les exemples ne défilent que dans une discussion vide, tant que rien n'est écrit.
  const placeholder = useExemples(d.pret && d.fil.length === 0 && brouillon === '', 'Dis ce que tu veux…')
  const filRef = useRef<HTMLDivElement>(null)
  const champRef = useRef<HTMLTextAreaElement>(null)
  const colle = useRef(true)

  const elements = useMemo(() => regrouperActions(d.fil), [d.fil])
  const annonce = useMemo(() => annonceDe(d.fil, d.tour), [d.fil, d.tour])

  // Reste collé en bas, sauf si la personne a remonté le fil.
  useLayoutEffect(() => {
    const el = filRef.current
    if (el && colle.current) el.scrollTop = el.scrollHeight
  })

  function surDefilement() {
    const el = filRef.current
    if (el) colle.current = el.scrollHeight - el.scrollTop - el.clientHeight < MARGE_BAS_PX
  }

  useEffect(() => {
    const el = champRef.current
    if (!el) return
    el.style.height = 'auto'
    el.style.height = `${Math.min(el.scrollHeight, HAUTEUR_CHAMP_MAX)}px`
  }, [brouillon])

  async function envoyer() {
    const texte = brouillon
    if (!texte.trim() || d.tour) return
    colle.current = true
    setBrouillon('')
    const ok = await d.envoyer(texte)
    if (!ok) setBrouillon((actuel) => (actuel === '' ? texte : actuel))
  }

  function surTouche(e: KeyboardEvent<HTMLTextAreaElement>) {
    if (e.key === 'Enter' && !e.shiftKey && !e.nativeEvent.isComposing) {
      e.preventDefault()
      void envoyer()
    }
  }

  const indisponible = d.agent !== null && (d.agent.probleme !== null || d.agent.trouves.length === 0)
  const phraseIndisponible =
    d.agent?.probleme ?? "Je ne trouve aucun agent sur cet ordinateur (Claude Code, Codex ou Gemini CLI)."

  return (
    <section aria-label="Discussion" className={`${className ?? ''} ${styles.discussion}`}>
      {d.installation && (
        <p
          className={d.installation.etat === 'echec' ? styles.erreur : styles.bandeau}
          role={d.installation.etat === 'echec' ? 'alert' : 'status'}
        >
          {d.installation.etat === 'en_cours' ? 'Je prépare l’agent… (une seule fois)' : d.installation.message}
        </p>
      )}

      <div
        ref={filRef}
        className={styles.fil}
        role="region"
        aria-label="Fil de la discussion"
        tabIndex={0}
        onScroll={surDefilement}
      >
        {d.pret && d.fil.length === 0 && (
          <p className={styles.accueil}>Dis à l’agent ce que tu veux faire de tes fichiers.</p>
        )}
        {elements.map((e) =>
          e.sorte === 'actions' ? (
            <Actions key={e.cle} groupe={e} />
          ) : (
            <LigneFil key={e.cle} ligne={e} onRepondre={(id, r) => void d.repondre(id, r)} />
          ),
        )}
        {d.tour && <p className={styles.travail}>L’agent travaille…</p>}
      </div>
      <div className={styles.cache} aria-live="polite" aria-atomic="true">
        {annonce}
      </div>

      {d.alerte && (
        <p className={styles.erreur} role="alert">
          {d.alerte}
        </p>
      )}

      {barre}

      {indisponible ? (
        <div className={styles.indisponible}>
          <p role="status">{phraseIndisponible}</p>
          <Bouton taille="petite" onClick={() => void d.redetecter()}>
            Chercher à nouveau
          </Bouton>
        </div>
      ) : (
        <div className={styles.saisie}>
          {onAjouter && (
            <button
              type="button"
              className={styles.ajouter}
              aria-label="Ajouter une vidéo"
              title="Ajouter une vidéo"
              onClick={onAjouter}
            >
              <Icone nom="plus" taille={16} />
            </button>
          )}
          <textarea
            ref={champRef}
            rows={1}
            className={styles.champ}
            aria-label="Message à l'agent"
            placeholder={placeholder}
            value={brouillon}
            onChange={(e) => setBrouillon(e.target.value)}
            onKeyDown={surTouche}
          />
          {d.tour ? (
            <Bouton variante="fantome" onClick={() => void d.arreter()}>
              Arrêter
            </Bouton>
          ) : (
            <Bouton variante="principal" disabled={!brouillon.trim()} onClick={() => void envoyer()}>
              Envoyer
            </Bouton>
          )}
        </div>
      )}

      {d.agent && d.agent.trouves.length > 1 && !indisponible && (
        <label className={styles.choixAgent}>
          Agent
          <select
            value={d.agent.choisi ?? ''}
            disabled={d.tour}
            onChange={(e) => void d.choisir(e.target.value as GenreAgent)}
          >
            {d.agent.trouves.map((a) => (
              <option key={a.genre} value={a.genre}>
                {NOMS_AGENT[a.genre]}
              </option>
            ))}
          </select>
        </label>
      )}
    </section>
  )
}
