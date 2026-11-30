import { useEffect, useLayoutEffect, useMemo, useRef, useState, type KeyboardEvent, type ReactNode } from 'react'
import type { EntreePlan, GenreAgent, ReponseCarte, StatutAgent } from '../../../types'
import { Bouton } from '../../../composants/Bouton'
import { Icone } from '../../../composants/Icone'
import {
  CarteChoix,
  CarteChoixVoix,
  CarteCleManquante,
  CarteCout,
  CarteCoutLot,
  CarteEcarts,
  CarteGeneration,
  LignePreparation,
  CartePlafond,
  CarteMarque,
  CartePermission,
  CartePlan,
  CarteRegle,
  CarteCampagne,
  CarteTemplate,
} from '../cartes'
import type { CibleDiscussion } from './cible'
import { PHRASES_FIN, regrouperActions, resumeActions, type GroupeActions, type Ligne, type LigneAction } from './fil'
import { Markdown } from './Markdown'
import { useDiscussion } from './useDiscussion'
import { useExemples } from '../sources/useExemples'
import { nomDe } from '../sources/avancement'
import type { JointeVue } from '../sources/jointes'
import type { EtatSource } from '../../../types/EtatSource'
import { formaterDuree } from '../cartes/Carte'
import styles from './Discussion.module.css'

const NOMS_AGENT: Record<GenreAgent, string> = {
  claude_code: 'Claude Code',
  codex: 'Codex',
  gemini: 'Gemini CLI',
}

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

/** « nom · 1:12:04 » ; le nom seul tant que la durée n'est pas connue. */
function libelleFichier(nom: string, duree: number | null | undefined): string {
  if (duree == null) return nom
  const s = Math.max(0, Math.round(duree))
  if (s < 3600) return `${nom} · ${formaterDuree(s)}`
  return `${nom} · ${Math.floor(s / 3600)}:${String(Math.floor((s % 3600) / 60)).padStart(2, '0')}:${String(s % 60).padStart(2, '0')}`
}

function LigneFil({
  ligne,
  sources,
  projet,
  onRepondre,
  onArreter,
}: {
  ligne: Ligne
  sources: EtatSource[]
  projet: string
  onRepondre: (id: string, reponse: ReponseCarte) => void
  onArreter: () => void
}) {
  switch (ligne.sorte) {
    case 'personne':
      return (
        <div className={styles.personne}>
          <span>{ligne.texte}</span>
          {ligne.fichiers.length > 0 && (
            <ul className={styles.puces} aria-label="Fichiers joints">
              {ligne.fichiers.map((f) => (
                <li key={f} className={styles.puce} title={f}>
                  <span className={styles.puceNom}>
                    {libelleFichier(nomDe(f), sources.find((s) => s.chemin === f)?.infos?.duree)}
                  </span>
                </li>
              ))}
            </ul>
          )}
        </div>
      )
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
    case 'generation':
      return <CarteGeneration generation={ligne} onArreter={onArreter} />
    case 'preparation':
      return <LignePreparation etape={ligne.etape} message={ligne.message} />
    case 'carte': {
      const { carte, etat, reponse } = ligne
      const c = carte.contenu
      if (c.type === 'cout') {
        return (
          <CarteCout
            carte={c.contenu}
            etat={etat}
            reponse={reponse?.type === 'cout' ? reponse.reponse : undefined}
            onRepondre={(r) => onRepondre(carte.id, { type: 'cout', reponse: r })}
          />
        )
      }
      if (c.type === 'cle_manquante') {
        return (
          <CarteCleManquante
            carte={c.contenu}
            etat={etat}
            reponse={reponse?.type === 'cle_manquante' ? reponse.reponse : undefined}
            onRepondre={(r) => onRepondre(carte.id, { type: 'cle_manquante', reponse: r })}
          />
        )
      }
      if (c.type === 'plafond') {
        return (
          <CartePlafond
            carte={c.contenu}
            projet={projet}
            etat={etat}
            reponse={reponse?.type === 'plafond' ? reponse.reponse : undefined}
            onRepondre={(r) => onRepondre(carte.id, { type: 'plafond', reponse: r })}
          />
        )
      }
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
      if (c.type === 'marque') {
        return (
          <CarteMarque
            proposition={c.contenu}
            etat={etat}
            reponse={reponse?.type === 'marque' ? reponse.reponse : undefined}
            onRepondre={(r) => onRepondre(carte.id, { type: 'marque', reponse: r })}
          />
        )
      }
      if (c.type === 'regle') {
        return (
          <CarteRegle
            demande={c.contenu}
            etat={etat}
            reponse={reponse?.type === 'regle' ? reponse.reponse : undefined}
            onRepondre={(r) => onRepondre(carte.id, { type: 'regle', reponse: r })}
          />
        )
      }
      if (c.type === 'campagne') {
        return (
          <CarteCampagne
            proposition={c.contenu}
            etat={etat}
            reponse={reponse?.type === 'campagne' ? reponse.reponse : undefined}
            onRepondre={(r) => onRepondre(carte.id, { type: 'campagne', reponse: r })}
          />
        )
      }
      if (c.type === 'template') {
        return (
          <CarteTemplate
            proposition={c.contenu}
            etat={etat}
            reponse={reponse?.type === 'template' ? reponse.reponse : undefined}
            onRepondre={(r) => onRepondre(carte.id, { type: 'template', reponse: r })}
          />
        )
      }
      if (c.type === 'cout_lot') {
        return (
          <CarteCoutLot
            carte={c.contenu}
            etat={etat}
            reponse={reponse?.type === 'cout_lot' ? reponse.reponse : undefined}
            onRepondre={(r) => onRepondre(carte.id, { type: 'cout_lot', reponse: r })}
          />
        )
      }
      if (c.type === 'choix_voix') {
        return (
          <CarteChoixVoix
            carte={c.contenu}
            etat={etat}
            reponse={reponse?.type === 'choix_voix' ? reponse.reponse : undefined}
            onRepondre={(r) => onRepondre(carte.id, { type: 'choix_voix', reponse: r })}
          />
        )
      }
      if (c.type === 'ecarts') {
        return (
          <CarteEcarts
            rapport={c.contenu}
            etat={etat}
            reponse={reponse?.type === 'ecarts' ? reponse.reponse : undefined}
            onRepondre={(r) => onRepondre(carte.id, { type: 'ecarts', reponse: r })}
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
  /** Avec qui parler ; s'il est donné, il l'emporte sur `projet` (ex. la session d'une marque). */
  cible?: CibleDiscussion
  /** Texte du champ de saisie quand rien n'est écrit ; sans lui, des exemples défilent. */
  placeholder?: string
  /** Texte déjà écrit dans le champ de saisie à l'ouverture (rien n'est envoyé sans la personne). */
  texteInitial?: string
  className?: string
  /** Ligne d'avancement des sources, au-dessus du champ de saisie. */
  barre?: ReactNode
  /** Ouvre le sélecteur de fichiers ; sans lui, pas de bouton « Ajouter une vidéo ». */
  onAjouter?: () => void
  /** Les fichiers choisis, en puces au-dessus du champ ; ils partent avec le message. */
  jointes?: JointeVue[]
  /** L'état des sources, pour la durée des fichiers dans les bulles. */
  sources?: EtatSource[]
  onRetirerJointe?: (id: string) => void
  /** Les puces parties avec le message. */
  onJointesEnvoyees?: (ids: string[]) => void
}

const AUCUNE: JointeVue[] = []
const AUCUNES_SOURCES: EtatSource[] = []

function Puce({ j, onRetirer }: { j: JointeVue; onRetirer: () => void }) {
  const marque = j.etat === 'copie' ? 'Copie en cours' : j.etat === 'erreur' ? 'Échec de la copie' : 'Prête'
  return (
    <li className={`${styles.puce} ${j.etat === 'erreur' ? styles.puceErreur : ''}`} title={j.message ?? j.chemin}>
      <span className={styles.puceNom}>{libelleFichier(j.nom, j.duree)}</span>
      <span
        role="img"
        aria-label={marque}
        className={`${styles.puceMarque} ${j.etat === 'copie' ? styles.puceCopie : ''}`}
      >
        {j.etat === 'copie' ? '◐' : j.etat === 'erreur' ? '✕' : '✓'}
      </span>
      <button
        type="button"
        className={styles.puceCroix}
        aria-label={j.etat === 'copie' ? `Annuler ${j.nom}` : `Retirer ${j.nom}`}
        onClick={onRetirer}
      >
        ×
      </button>
    </li>
  )
}

export function Discussion({
  projet,
  cible,
  placeholder: placeholderFixe,
  texteInitial,
  className,
  barre,
  onAjouter,
  jointes = AUCUNE,
  sources = AUCUNES_SOURCES,
  onRetirerJointe,
  onJointesEnvoyees,
}: PropsDiscussion) {
  const d = useDiscussion(projet, cible)
  // Une session de marque n'a pas de fichiers joints : pas de « + » ni de puces.
  const sansFichiers = cible?.genre === 'marque'
  const [brouillon, setBrouillon] = useState(texteInitial ?? '')
  // Les exemples ne défilent que dans une discussion vide, tant que rien n'est écrit.
  const exemple = useExemples(
    !placeholderFixe && d.pret && d.fil.length === 0 && brouillon === '',
    'Dis ce que tu veux…',
  )
  const placeholder = placeholderFixe ?? exemple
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

  const pretes = (sansFichiers ? AUCUNE : jointes).filter((j) => j.etat === 'prete')
  const enCopie = !sansFichiers && jointes.some((j) => j.etat === 'copie')
  const peutEnvoyer = (brouillon.trim() !== '' || pretes.length > 0) && !enCopie

  async function envoyer() {
    const texte = brouillon
    if (!peutEnvoyer || d.tour) return
    const fichiers = [...new Set(pretes.map((j) => j.chemin))]
    colle.current = true
    setBrouillon('')
    const ok = await d.envoyer(texte, fichiers)
    if (ok) onJointesEnvoyees?.(pretes.map((j) => j.id))
    else setBrouillon((actuel) => (actuel === '' ? texte : actuel))
  }

  function surTouche(e: KeyboardEvent<HTMLTextAreaElement>) {
    if (e.key === 'Enter' && !e.shiftKey && !e.nativeEvent.isComposing) {
      e.preventDefault()
      void envoyer()
    }
  }

  const indisponible = d.agent !== null && (d.agent.probleme !== null || d.agent.trouves.length === 0)
  const phraseIndisponible =
    d.agent?.probleme ?? 'Je ne trouve aucun agent sur cet ordinateur (Claude Code, Codex ou Gemini CLI).'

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
          <p className={styles.accueil}>
            {sansFichiers
              ? 'Dis à l’agent ce que tu veux changer dans cette marque.'
              : 'Dis à l’agent ce que tu veux faire de tes fichiers.'}
          </p>
        )}
        {elements.map((e) =>
          e.sorte === 'actions' ? (
            <Actions key={e.cle} groupe={e} />
          ) : (
            <LigneFil
              key={e.cle}
              ligne={e}
              sources={sources}
              projet={projet}
              onRepondre={(id, r) => void d.repondre(id, r)}
              onArreter={() => void d.arreter()}
            />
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
        <>
          {!sansFichiers && jointes.length > 0 && (
            <ul className={styles.jointes} aria-label="Fichiers à envoyer avec le message">
              {jointes.map((j) => (
                <Puce key={j.id} j={j} onRetirer={() => onRetirerJointe?.(j.id)} />
              ))}
            </ul>
          )}
          <div className={styles.saisie}>
            {onAjouter && !sansFichiers && (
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
              <Bouton variante="principal" disabled={!peutEnvoyer} onClick={() => void envoyer()}>
                Envoyer
              </Bouton>
            )}
          </div>
        </>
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
