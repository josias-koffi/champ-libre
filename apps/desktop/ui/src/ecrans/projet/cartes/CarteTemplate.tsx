import { useId, useState } from 'react'
import type { Emplacement, GenreEmplacement, PropositionTemplate, ReponseTemplate } from '../../../types'
import { Bouton } from '../../../composants/Bouton'
import { Carte, type EtatCarte } from './Carte'
import styles from './Carte.module.css'

type Props = {
  proposition: PropositionTemplate
  etat: EtatCarte
  reponse?: ReponseTemplate
  onRepondre: (reponse: ReponseTemplate) => void
}

const GENRES: Record<GenreEmplacement, string> = { texte: 'texte', media: 'média', duree: 'durée' }

/** Remplace l'élément `i` d'une liste. */
function changer<T>(liste: T[], i: number, partie: Partial<T>): T[] {
  return liste.map((x, j) => (j === i ? { ...x, ...partie } : x))
}

/** Les identifiants vides ou en double : la fiche du template les refuse. */
function problemeId(liste: Emplacement[], i: number): string | null {
  const id = liste[i].id.trim()
  if (id === '') return "Donne un identifiant à l'emplacement."
  if (liste.some((e, j) => j < i && e.id.trim() === id)) return 'Cet identifiant est déjà pris.'
  return null
}

export function CarteTemplate({ proposition, etat, reponse, onRepondre }: Props) {
  const id = useId()
  const [fiche, setFiche] = useState<PropositionTemplate>(proposition)
  const etiquette = `Template : ${proposition.nom}`
  const enTete = 'Agent · un template pour la prochaine fois'

  if (etat === 'repondue') {
    return (
      <Carte enTete={enTete} etat={etat} etiquette={etiquette}>
        <p className={styles.resume}>
          {reponse?.enregistre ? (
            <>
              <strong>Template enregistré</strong> : {reponse.template?.nom ?? proposition.nom}
            </>
          ) : (
            <>
              <strong>Pas cette fois</strong>
              {reponse?.remarque ? ` · ${reponse.remarque}` : ''}
            </>
          )}
        </p>
      </Carte>
    )
  }

  const expiree = etat === 'expiree'
  const nomVide = fiche.nom.trim() === ''
  const emplacementsInvalides = fiche.emplacements.some(
    (e, i) => problemeId(fiche.emplacements, i) !== null || e.ou.trim() === '' || e.description.trim() === '',
  )
  const bloque = nomVide || emplacementsInvalides
  const majEmplacement = (i: number, p: Partial<Emplacement>) =>
    setFiche((f) => ({ ...f, emplacements: changer(f.emplacements, i, p) }))

  function enregistrer() {
    const notes = fiche.notes?.trim()
    const propre: PropositionTemplate = {
      ...fiche,
      nom: fiche.nom.trim(),
      description: fiche.description.trim(),
      emplacements: fiche.emplacements.map((e) => ({
        ...e,
        id: e.id.trim(),
        description: e.description.trim(),
        ou: e.ou.trim(),
        exemple: e.exemple?.trim() || undefined,
      })),
      notes: notes || undefined,
    }
    onRepondre({ enregistre: true, template: propre, dossier: null, remarque: null })
  }

  return (
    <Carte enTete={enTete} etat={etat} etiquette={etiquette}>
      <p className={styles.titre}>Je l'enregistre comme template ?</p>
      <p className={styles.note}>
        On pourra repartir de la même structure et de la même charte pour la prochaine vidéo.
      </p>
      <label className={styles.champ}>
        Nom du template
        <input
          className={styles.saisie}
          value={fiche.nom}
          disabled={expiree}
          aria-invalid={nomVide}
          onChange={(e) => setFiche((f) => ({ ...f, nom: e.target.value }))}
        />
      </label>
      <label className={styles.champ}>
        Description
        <textarea
          value={fiche.description}
          disabled={expiree}
          onChange={(e) => setFiche((f) => ({ ...f, description: e.target.value }))}
        />
      </label>

      <section className={styles.bloc} aria-label="Emplacements">
        <h5 className={styles.sousTitre}>Ce qui change d'une fois à l'autre</h5>
        {fiche.emplacements.length === 0 && <p className={styles.note}>Aucun emplacement.</p>}
        <ul className={styles.blocListe}>
          {fiche.emplacements.map((e, i) => {
            const probleme = problemeId(fiche.emplacements, i)
            return (
              <li key={i}>
                <div className={styles.ligneEdition}>
                  <input
                    className={styles.saisie}
                    aria-label={`Identifiant de l'emplacement ${i + 1}`}
                    aria-invalid={probleme !== null}
                    aria-describedby={probleme ? `${id}-id-${i}` : undefined}
                    value={e.id}
                    disabled={expiree}
                    spellCheck={false}
                    onChange={(ev) => majEmplacement(i, { id: ev.target.value })}
                  />
                  <select
                    className={styles.saisie}
                    aria-label={`Genre de l'emplacement ${i + 1}`}
                    value={e.genre}
                    disabled={expiree}
                    onChange={(ev) => majEmplacement(i, { genre: ev.target.value as GenreEmplacement })}
                  >
                    {Object.entries(GENRES).map(([valeur, libelle]) => (
                      <option key={valeur} value={valeur}>
                        {libelle}
                      </option>
                    ))}
                  </select>
                  <input
                    className={`${styles.saisie} ${styles.saisieLarge}`}
                    aria-label={`Description de l'emplacement ${i + 1}`}
                    aria-invalid={e.description.trim() === ''}
                    value={e.description}
                    disabled={expiree}
                    onChange={(ev) => majEmplacement(i, { description: ev.target.value })}
                  />
                  {!expiree && (
                    <button
                      type="button"
                      className={styles.retirer}
                      aria-label={`Retirer l'emplacement ${i + 1}`}
                      onClick={() => setFiche((f) => ({ ...f, emplacements: f.emplacements.filter((_, j) => j !== i) }))}
                    >
                      ×
                    </button>
                  )}
                </div>
                <div className={styles.ligneEdition}>
                  <input
                    className={`${styles.saisie} ${styles.saisieLarge} ${styles.mono}`}
                    aria-label={`Où est l'emplacement ${i + 1}`}
                    aria-invalid={e.ou.trim() === ''}
                    value={e.ou}
                    disabled={expiree}
                    spellCheck={false}
                    onChange={(ev) => majEmplacement(i, { ou: ev.target.value })}
                  />
                  <input
                    className={styles.saisie}
                    aria-label={`Exemple de l'emplacement ${i + 1}`}
                    placeholder="Exemple"
                    value={e.exemple ?? ''}
                    disabled={expiree}
                    onChange={(ev) => majEmplacement(i, { exemple: ev.target.value })}
                  />
                </div>
                {probleme && (
                  <p id={`${id}-id-${i}`} className={styles.erreurChamp} role="alert">
                    {probleme}
                  </p>
                )}
              </li>
            )
          })}
        </ul>
      </section>

      <label className={styles.champ}>
        Notes
        <textarea
          value={fiche.notes ?? ''}
          disabled={expiree}
          onChange={(e) => setFiche((f) => ({ ...f, notes: e.target.value }))}
        />
      </label>

      {expiree ? (
        <p className={styles.resume}>Sans réponse</p>
      ) : (
        <div className={styles.actions}>
          <Bouton variante="principal" taille="petite" disabled={bloque} onClick={enregistrer}>
            Oui, enregistre-le
          </Bouton>
          <Bouton
            taille="petite"
            onClick={() => onRepondre({ enregistre: false, template: null, dossier: null, remarque: null })}
          >
            Non, pas cette fois
          </Bouton>
        </div>
      )}
    </Carte>
  )
}
