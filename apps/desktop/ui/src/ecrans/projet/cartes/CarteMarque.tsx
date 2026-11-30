import { useId, useState } from 'react'
import type { Couleur, Police, PropositionMarque, RegleLue, ReponseMarque, RoleCouleur, UsagePolice } from '../../../types'
import { Bouton } from '../../../composants/Bouton'
import { PastilleCouleur, hexValide } from '../../../composants/PastilleCouleur'
import { Carte, type EtatCarte } from './Carte'
import styles from './Carte.module.css'

type Props = {
  proposition: PropositionMarque
  etat: EtatCarte
  reponse?: ReponseMarque
  onRepondre: (reponse: ReponseMarque) => void
}

export const ROLES: Record<RoleCouleur, string> = {
  fond: 'fond',
  texte: 'texte',
  accent: 'accent',
  second: 'secondaire',
  autre: 'autre',
}

export const USAGES: Record<UsagePolice, string> = { titres: 'titres', texte: 'texte', autre: 'autre' }

/** « charte, page 3 » ; « charte » seule si la page est inconnue ; rien sans document. */
function origine(r: RegleLue): string | null {
  if (r.page != null) return `charte, page ${r.page}`
  return r.document ? 'charte' : null
}

/** Remplace l'élément `i` d'une liste. */
function changer<T>(liste: T[], i: number, partie: Partial<T>): T[] {
  return liste.map((x, j) => (j === i ? { ...x, ...partie } : x))
}

function retirer<T>(liste: T[], i: number): T[] {
  return liste.filter((_, j) => j !== i)
}

export function CarteMarque({ proposition, etat, reponse, onRepondre }: Props) {
  const id = useId()
  const [fiche, setFiche] = useState<PropositionMarque>(proposition)
  const [remarqueOuverte, setRemarqueOuverte] = useState(false)
  const [remarque, setRemarque] = useState('')
  const etiquette = `Fiche de la marque : ${proposition.nom}`
  const enTete = 'Agent · fiche de la marque à valider'

  if (etat === 'repondue') {
    return (
      <Carte enTete={enTete} etat={etat} etiquette={etiquette}>
        {reponse?.validee ? (
          <p className={styles.resume}>
            <strong>Fiche validée</strong> · {reponse.fiche?.nom ?? proposition.nom}
          </p>
        ) : (
          <p className={styles.resume}>
            <strong>Pas comme ça</strong>
            {reponse?.remarque ? ` · ${reponse.remarque}` : ''}
          </p>
        )}
      </Carte>
    )
  }

  const expiree = etat === 'expiree'
  const hexInvalide = fiche.couleurs.some((c) => !hexValide(c.hex))
  const nomVide = fiche.nom.trim() === ''
  const bloque = hexInvalide || nomVide

  const majCouleur = (i: number, p: Partial<Couleur>) => setFiche((f) => ({ ...f, couleurs: changer(f.couleurs, i, p) }))
  const majPolice = (i: number, p: Partial<Police>) => setFiche((f) => ({ ...f, polices: changer(f.polices, i, p) }))

  function valider() {
    const propre: PropositionMarque = {
      ...fiche,
      nom: fiche.nom.trim(),
      couleurs: fiche.couleurs.map((c) => ({ ...c, nom: c.nom.trim(), hex: c.hex.trim().toLowerCase() })),
    }
    onRepondre({ validee: true, fiche: propre, remarque: null })
  }

  return (
    <Carte enTete={enTete} etat={etat} etiquette={etiquette}>
      <label className={styles.champ}>
        Nom de la marque
        <input
          className={styles.saisie}
          value={fiche.nom}
          disabled={expiree}
          aria-invalid={nomVide}
          onChange={(e) => setFiche((f) => ({ ...f, nom: e.target.value }))}
        />
      </label>
      {proposition.note && <p className={styles.note}>{proposition.note}</p>}

      <section className={styles.bloc} aria-label="Couleurs">
        <h5 className={styles.sousTitre}>Couleurs</h5>
        {fiche.couleurs.length === 0 && <p className={styles.note}>Aucune couleur.</p>}
        <ul className={styles.blocListe}>
          {fiche.couleurs.map((c, i) => {
            const invalide = !hexValide(c.hex)
            return (
              <li key={i}>
                <div className={styles.ligneEdition}>
                  <PastilleCouleur hex={c.hex} />
                  <input
                    className={`${styles.saisie} ${styles.saisieLarge}`}
                    aria-label={`Nom de la couleur ${i + 1}`}
                    value={c.nom}
                    disabled={expiree}
                    onChange={(e) => majCouleur(i, { nom: e.target.value })}
                  />
                  <input
                    className={`${styles.saisie} ${styles.saisieHex}`}
                    aria-label={`Hex de la couleur ${i + 1}`}
                    aria-invalid={invalide}
                    aria-describedby={invalide ? `${id}-hex-${i}` : undefined}
                    value={c.hex}
                    disabled={expiree}
                    spellCheck={false}
                    onChange={(e) => majCouleur(i, { hex: e.target.value })}
                  />
                  <select
                    className={styles.saisie}
                    aria-label={`Rôle de la couleur ${i + 1}`}
                    value={c.role}
                    disabled={expiree}
                    onChange={(e) => majCouleur(i, { role: e.target.value as RoleCouleur })}
                  >
                    {Object.entries(ROLES).map(([valeur, libelle]) => (
                      <option key={valeur} value={valeur}>
                        {libelle}
                      </option>
                    ))}
                  </select>
                  {!expiree && (
                    <button
                      type="button"
                      className={styles.retirer}
                      aria-label={`Retirer la couleur ${i + 1}`}
                      onClick={() => setFiche((f) => ({ ...f, couleurs: retirer(f.couleurs, i) }))}
                    >
                      ×
                    </button>
                  )}
                </div>
                {invalide && (
                  <p id={`${id}-hex-${i}`} className={styles.erreurChamp} role="alert">
                    Écris le hex comme #rrggbb (par exemple #e9a23b).
                  </p>
                )}
              </li>
            )
          })}
        </ul>
      </section>

      <section className={styles.bloc} aria-label="Polices">
        <h5 className={styles.sousTitre}>Polices</h5>
        {fiche.polices.length === 0 && <p className={styles.note}>Aucune police.</p>}
        <ul className={styles.blocListe}>
          {fiche.polices.map((p, i) => (
            <li key={i} className={styles.ligneEdition}>
              <input
                className={`${styles.saisie} ${styles.saisieLarge}`}
                aria-label={`Famille de la police ${i + 1}`}
                value={p.famille}
                disabled={expiree}
                onChange={(e) => majPolice(i, { famille: e.target.value })}
              />
              <select
                className={styles.saisie}
                aria-label={`Usage de la police ${i + 1}`}
                value={p.usage}
                disabled={expiree}
                onChange={(e) => majPolice(i, { usage: e.target.value as UsagePolice })}
              >
                {Object.entries(USAGES).map(([valeur, libelle]) => (
                  <option key={valeur} value={valeur}>
                    {libelle}
                  </option>
                ))}
              </select>
            </li>
          ))}
        </ul>
      </section>

      {fiche.logo && (
        <p className={styles.note}>
          Logo : <span className={styles.mono}>{fiche.logo}</span>
        </p>
      )}

      <label className={styles.champ}>
        Ton
        <input
          className={styles.saisie}
          value={fiche.ton ?? ''}
          disabled={expiree}
          onChange={(e) => setFiche((f) => ({ ...f, ton: e.target.value || undefined }))}
        />
      </label>

      {fiche.voix && (
        <p className={styles.note}>
          Voix : {fiche.voix.nom} · {fiche.voix.fournisseur}
        </p>
      )}

      <section className={styles.bloc} aria-label="Règles">
        <h5 className={styles.sousTitre}>Règles de la charte</h5>
        {fiche.regles.length === 0 && <p className={styles.note}>Aucune règle.</p>}
        <ul className={styles.blocListe}>
          {fiche.regles.map((r, i) => {
            const o = origine(r)
            return (
              <li key={i} className={styles.regle}>
                <span className={styles.regleTexte}>
                  <span>{r.texte}</span>
                  {o && <span className={styles.origine}>{o}</span>}
                </span>
                {!expiree && (
                  <button
                    type="button"
                    className={styles.retirer}
                    aria-label={`Retirer la règle ${i + 1}`}
                    onClick={() => setFiche((f) => ({ ...f, regles: retirer(f.regles, i) }))}
                  >
                    ×
                  </button>
                )}
              </li>
            )
          })}
        </ul>
      </section>

      {expiree ? (
        <p className={styles.resume}>Sans réponse</p>
      ) : remarqueOuverte ? (
        <>
          <label className={styles.champ} htmlFor={`${id}-remarque`}>
            Dis-moi ce qui ne va pas (facultatif)
            <textarea id={`${id}-remarque`} value={remarque} autoFocus onChange={(e) => setRemarque(e.target.value)} />
          </label>
          <div className={styles.actions}>
            <Bouton
              variante="principal"
              taille="petite"
              onClick={() => onRepondre({ validee: false, fiche: null, remarque: remarque.trim() || null })}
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
          <Bouton variante="principal" taille="petite" disabled={bloque} onClick={valider}>
            Valider la fiche
          </Bouton>
          <Bouton taille="petite" onClick={() => setRemarqueOuverte(true)}>
            Pas comme ça
          </Bouton>
        </div>
      )}
    </Carte>
  )
}
