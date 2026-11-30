import { useId, useState, type KeyboardEvent } from 'react'
import type { EtapePlan, PropositionPlan, RetoucheEtape, ReponsePlan } from '../../../types'
import { Bouton } from '../../../composants/Bouton'
import { Carte, formaterDuree, formaterTimecode, type EtatCarte } from './Carte'
import styles from './Carte.module.css'

type Props = {
  proposition: PropositionPlan
  etat: EtatCarte
  reponse?: ReponsePlan
  onRepondre: (reponse: ReponsePlan) => void
}

/** Vitesse de lecture à voix haute, pour estimer la durée d'une scène sans `duree_s`. */
const MOTS_PAR_SECONDE = 2.5

export function estimerDureeLecture(texte: string): number {
  const mots = texte.trim().split(/\s+/).filter(Boolean).length
  return Math.ceil(mots / MOTS_PAR_SECONDE)
}

type Textes = { voix_off: string; visuel: string }

function textesInitiaux(e: EtapePlan): Textes {
  return { voix_off: e.voix_off ?? '', visuel: e.visuel ?? '' }
}

function estUnScript(etapes: EtapePlan[]): boolean {
  return etapes.some((e) => e.voix_off || e.visuel)
}

export function CartePlan({ proposition, etat, reponse, onRepondre }: Props) {
  const id = useId()
  const [cochees, setCochees] = useState<boolean[]>(() => proposition.etapes.map((e) => e.cochee))
  const [remarqueOuverte, setRemarqueOuverte] = useState(false)
  const [remarque, setRemarque] = useState('')
  const [textes, setTextes] = useState<Textes[]>(() => proposition.etapes.map(textesInitiaux))
  const [enRetouche, setEnRetouche] = useState<boolean[]>(() => proposition.etapes.map(() => false))

  const script = estUnScript(proposition.etapes)
  const gardees = cochees.flatMap((c, i) => (c ? [i] : []))

  // Durée d'une scène : celle de l'agent, sinon une estimation d'après le texte dit.
  function dureeDe(i: number): { secondes: number | null; estimee: boolean } {
    const d = proposition.etapes[i].duree_s
    if (d !== null) return { secondes: d, estimee: false }
    const dit = textes[i].voix_off
    return dit.trim() ? { secondes: estimerDureeLecture(dit), estimee: true } : { secondes: null, estimee: false }
  }

  const aDesDurees = proposition.etapes.some((_, i) => dureeDe(i).secondes !== null)
  const total = gardees.reduce((somme, i) => somme + (dureeDe(i).secondes ?? 0), 0)
  const totalEstime = gardees.some((i) => dureeDe(i).estimee)

  function retouches(): RetoucheEtape[] {
    return gardees.flatMap((i) => {
      const origine = textesInitiaux(proposition.etapes[i])
      const actuel = textes[i]
      const r: RetoucheEtape = { indice: i }
      if (actuel.voix_off !== origine.voix_off) r.voix_off = actuel.voix_off.trim()
      if (actuel.visuel !== origine.visuel) r.visuel = actuel.visuel.trim()
      return r.voix_off !== undefined || r.visuel !== undefined ? [r] : []
    })
  }

  function modifier(i: number, champ: keyof Textes, valeur: string) {
    setTextes((prec) => prec.map((t, j) => (j === i ? { ...t, [champ]: valeur } : t)))
  }

  function basculerRetouche(i: number) {
    setEnRetouche((prec) => prec.map((v, j) => (j === i ? !v : v)))
  }

  const cible = proposition.cible_s ?? null
  const depasse = cible !== null && total > cible * 1.1

  function basculer(i: number) {
    setCochees((prec) => prec.map((c, j) => (j === i ? !c : c)))
  }

  function surEntree(e: KeyboardEvent<HTMLInputElement>, i: number) {
    if (e.key === 'Enter') {
      e.preventDefault()
      basculer(i)
    }
  }

  if (etat === 'repondue') {
    const gardeesRep = (reponse?.etapes_gardees ?? []).map((i) => proposition.etapes[i]?.libelle).filter(Boolean)
    return (
      <Carte enTete="Agent · plan à valider" etat={etat} etiquette={`Plan : ${proposition.titre}`}>
        {reponse?.validee ? (
          <p className={styles.resume}>
            <strong>Plan validé</strong> · {gardeesRep.length} {gardeesRep.length > 1 ? 'étapes gardées' : 'étape gardée'}
            {gardeesRep.length > 0 && ` : ${gardeesRep.join(', ')}`}
          </p>
        ) : (
          <p className={styles.resume}>
            <strong>Tu as demandé autre chose</strong>
            {reponse?.remarque ? ` · ${reponse.remarque}` : ''}
          </p>
        )}
      </Carte>
    )
  }

  const expiree = etat === 'expiree'
  return (
    <Carte enTete="Agent · plan à valider" etat={etat} etiquette={`Plan : ${proposition.titre}`}>
      <p className={styles.titre}>{proposition.titre}</p>
      {proposition.note && <p className={styles.note}>{proposition.note}</p>}
      <ul className={styles.liste} aria-label={script ? 'Scènes du script' : 'Étapes du plan'}>
        {proposition.etapes.map((e, i) => {
          const duree = dureeDe(i)
          return (
          <li key={i} className={script ? styles.scene : undefined}>
            <label className={styles.etape}>
              <input
                type="checkbox"
                className={styles.case}
                checked={cochees[i]}
                disabled={expiree}
                onChange={() => basculer(i)}
                onKeyDown={(ev) => surEntree(ev, i)}
              />
              <span className={styles.boite} aria-hidden="true">
                {cochees[i] ? '✓' : ''}
              </span>
              {script && <span className={styles.numeroScene}>Scène {i + 1}</span>}
              {e.debut_s != null && <span className={styles.timecode}>{formaterTimecode(e.debut_s)}</span>}
              <span className={styles.libelleEtape}>{e.libelle}</span>
              {duree.secondes !== null && (
                <span className={styles.duree} title={duree.estimee ? 'Estimée d’après le texte dit' : undefined}>
                  {duree.estimee ? '≈ ' : ''}
                  {formaterDuree(duree.secondes)}
                </span>
              )}
            </label>
            {script && (
              <div className={`${styles.script} ${cochees[i] ? '' : styles.scriptEcarte}`}>
                {enRetouche[i] && !expiree ? (
                  <>
                    <label className={styles.champ}>
                      Ce qu’on voit · scène {i + 1}
                      <input
                        className={styles.saisie}
                        value={textes[i].visuel}
                        onChange={(ev) => modifier(i, 'visuel', ev.target.value)}
                      />
                    </label>
                    <label className={styles.champ}>
                      Texte dit · scène {i + 1}
                      <textarea value={textes[i].voix_off} onChange={(ev) => modifier(i, 'voix_off', ev.target.value)} />
                    </label>
                  </>
                ) : (
                  <>
                    {textes[i].visuel && <p className={styles.visuelScene}>{textes[i].visuel}</p>}
                    {textes[i].voix_off && <p className={styles.voixOff}>{textes[i].voix_off}</p>}
                  </>
                )}
                {!expiree && (
                  <Bouton variante="discret" taille="petite" onClick={() => basculerRetouche(i)}>
                    {enRetouche[i] ? `Terminer la scène ${i + 1}` : `Retoucher la scène ${i + 1}`}
                  </Bouton>
                )}
              </div>
            )}
          </li>
          )
        })}
        {(aDesDurees || cible !== null) && (
          <li className={`${styles.total} ${depasse ? styles.totalDepasse : ''}`}>
            <span>Durée</span>
            <span>
              {totalEstime ? '≈ ' : ''}
              {formaterDuree(total)}
              {cible !== null && ` · cible ${formaterDuree(cible)}`}
            </span>
          </li>
        )}
      </ul>
      {expiree ? (
        <p className={styles.resume}>Sans réponse</p>
      ) : remarqueOuverte ? (
        <>
          <label className={styles.champ} htmlFor={`${id}-remarque`}>
            Dis-moi ce que tu veux à la place (facultatif)
            <textarea id={`${id}-remarque`} value={remarque} autoFocus onChange={(e) => setRemarque(e.target.value)} />
          </label>
          <div className={styles.actions}>
            <Bouton
              variante="principal"
              taille="petite"
              onClick={() =>
                onRepondre({ validee: false, etapes_gardees: [], remarque: remarque.trim() || null, retouches: [] })
              }
            >
              Envoyer
            </Bouton>
            <Bouton variante="discret" taille="petite" onClick={() => setRemarqueOuverte(false)}>
              Annuler
            </Bouton>
          </div>
        </>
      ) : (
        <div className={styles.actions}>
          <Bouton
            variante="principal"
            taille="petite"
            disabled={gardees.length === 0}
            onClick={() => onRepondre({ validee: true, etapes_gardees: gardees, remarque: null, retouches: retouches() })}
          >
            Valider
          </Bouton>
          <Bouton taille="petite" onClick={() => setRemarqueOuverte(true)}>
            Fais autrement
          </Bouton>
        </div>
      )}
    </Carte>
  )
}
