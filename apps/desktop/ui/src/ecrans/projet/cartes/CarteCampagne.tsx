import { useId, useState, type KeyboardEvent } from 'react'
import type { GenrePiece, PieceCampagne, PropositionCampagne, ReponseCampagne } from '../../../types'
import { Bouton } from '../../../composants/Bouton'
import { Carte, formaterDuree, type EtatCarte } from './Carte'
import styles from './Carte.module.css'

type Props = {
  proposition: PropositionCampagne
  etat: EtatCarte
  reponse?: ReponseCampagne
  onRepondre: (reponse: ReponseCampagne) => void
}

const GROUPES: { genre: GenrePiece; titre: string }[] = [
  { genre: 'video', titre: 'Vidéo' },
  { genre: 'format', titre: 'Formats réseaux' },
  { genre: 'carrousel', titre: 'Carrousel' },
  { genre: 'image', titre: 'Image' },
]

/** « 4 pièces », « 1 pièce ». */
export function motPieces(n: number): string {
  return `${n} ${n > 1 ? 'pièces' : 'pièce'}`
}

/** Les détails d'une pièce : format, durée, nombre de diapositives. */
function infosDe(p: PieceCampagne): string {
  const infos: string[] = []
  if (p.format) infos.push(p.format)
  if (p.duree_s != null) infos.push(formaterDuree(p.duree_s))
  if (p.diapositives != null) infos.push(`${p.diapositives} ${p.diapositives > 1 ? 'diapositives' : 'diapositive'}`)
  return infos.join(' · ')
}

export function CarteCampagne({ proposition, etat, reponse, onRepondre }: Props) {
  const id = useId()
  const total = proposition.pieces.length
  const [cochees, setCochees] = useState<boolean[]>(() => proposition.pieces.map(() => true))
  const [remarqueOuverte, setRemarqueOuverte] = useState(false)
  const [remarque, setRemarque] = useState('')
  const etiquette = `Campagne : ${proposition.titre}`
  const enTete = 'Agent · campagne à valider'

  if (etat === 'repondue') {
    const gardees = reponse?.gardees.length ?? 0
    return (
      <Carte enTete={enTete} etat={etat} etiquette={etiquette}>
        <p className={styles.resume}>
          {reponse?.validee ? (
            <>
              <strong>Campagne validée</strong> : {gardees} {gardees > 1 ? 'pièces' : 'pièce'} sur {total}
            </>
          ) : (
            <>
              <strong>Tu as demandé autre chose</strong>
              {reponse?.remarque ? ` · ${reponse.remarque}` : ''}
            </>
          )}
        </p>
      </Carte>
    )
  }

  const expiree = etat === 'expiree'
  const gardees = cochees.flatMap((c, i) => (c ? [i] : []))

  function basculer(i: number) {
    setCochees((prec) => prec.map((c, j) => (j === i ? !c : c)))
  }

  function surEntree(e: KeyboardEvent<HTMLInputElement>, i: number) {
    if (e.key === 'Enter') {
      e.preventDefault()
      basculer(i)
    }
  }

  return (
    <Carte enTete={enTete} etat={etat} etiquette={etiquette}>
      <p className={styles.titre}>{proposition.titre}</p>
      <p className={styles.note}>{proposition.brief}</p>
      {proposition.note && <p className={styles.note}>{proposition.note}</p>}
      {GROUPES.map(({ genre, titre }) => {
        const indices = proposition.pieces.flatMap((p, i) => (p.genre === genre ? [i] : []))
        if (indices.length === 0) return null
        return (
          <div key={genre} className={styles.piece}>
            <h5 className={styles.groupeCampagne}>{titre}</h5>
            <ul className={styles.liste} aria-label={titre}>
              {indices.map((i) => {
                const p = proposition.pieces[i]
                const infos = infosDe(p)
                return (
                  <li key={i} className={styles.piece}>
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
                      <span className={styles.libelleEtape}>{p.libelle}</span>
                      {infos && <span className={styles.duree}>{infos}</span>}
                    </label>
                    {p.detail && <p className={styles.infosPiece}>{p.detail}</p>}
                  </li>
                )
              })}
            </ul>
          </div>
        )
      })}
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
              onClick={() => onRepondre({ validee: false, gardees: [], remarque: remarque.trim() || null })}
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
            onClick={() =>
              onRepondre({ validee: true, gardees: proposition.pieces.map((_, i) => i), remarque: null })
            }
          >
            Tout valider
          </Bouton>
          <Bouton
            taille="petite"
            disabled={gardees.length === 0}
            onClick={() => onRepondre({ validee: true, gardees, remarque: null })}
          >
            Valider la sélection
          </Bouton>
          <Bouton variante="discret" taille="petite" onClick={() => setRemarqueOuverte(true)}>
            Pas comme ça
          </Bouton>
        </div>
      )}
    </Carte>
  )
}
