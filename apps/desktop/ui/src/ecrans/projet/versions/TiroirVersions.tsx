import { useId, useState } from 'react'
import type { Format, Version } from '../../../types'
import { Icone } from '../../../composants/Icone'
import { dateVersion } from './dateVersion'
import styles from './TiroirVersions.module.css'

export type Essai = { fichier: string; cree_le: string; format: Format }

export type TiroirVersionsProps = {
  versions: Version[]
  essais: Essai[]
  /** Version dont `scenes/` vient, si connue. */
  versionCourante?: number | null
  /** Chemin du mp4 en cours de lecture. */
  enLecture?: string | null
  /** Chemin relatif au projet, ex. « rendus/v2/16x9.mp4 ». */
  onLire: (chemin: string) => void
  /** L'appelant fait l'appel au cœur. */
  onRevenir: (numero: number) => Promise<void>
  onOuvrirDossier: (chemin: string) => void
}

const MAX_ESSAIS = 10

/** Une image produite par le rendu (`image.png`, `carrousel/01.png`) : elle ne se lit pas dans le lecteur vidéo. */
function estImage(fichier: string): boolean {
  return fichier.toLowerCase().endsWith('.png')
}

function messageErreur(e: unknown): string {
  if (e instanceof Error) return e.message
  return typeof e === 'string' ? e : 'Le retour a échoué.'
}

function PuceFormat({
  format,
  chemin,
  enLecture,
  onLire,
}: {
  format: Format
  chemin: string
  enLecture: boolean
  onLire: (c: string) => void
}) {
  return (
    <button
      type="button"
      className={styles.puce}
      aria-pressed={enLecture}
      aria-label={`Lire en ${format}`}
      onClick={() => onLire(chemin)}
    >
      {format}
    </button>
  )
}

export function TiroirVersions({
  versions,
  essais,
  versionCourante = null,
  enLecture = null,
  onLire,
  onRevenir,
  onOuvrirDossier,
}: TiroirVersionsProps) {
  const [confirmation, setConfirmation] = useState<number | null>(null)
  const [occupe, setOccupe] = useState<number | null>(null)
  const [erreur, setErreur] = useState<{ numero: number; message: string } | null>(null)
  const [resultat, setResultat] = useState('')
  const [essaisOuverts, setEssaisOuverts] = useState(false)
  const idEssais = useId()
  const maintenant = new Date()

  const triees = [...versions].sort((a, b) => b.numero - a.numero)
  const essaisRecents = [...essais]
    .sort((a, b) => new Date(b.cree_le).getTime() - new Date(a.cree_le).getTime())
    .slice(0, MAX_ESSAIS)

  async function revenir(numero: number) {
    setOccupe(numero)
    setErreur(null)
    setResultat('')
    try {
      await onRevenir(numero)
      setConfirmation(null)
      setResultat(`Retour à la v${numero} fait. L’ancienne composition est gardée comme nouvelle version.`)
    } catch (e) {
      setErreur({ numero, message: messageErreur(e) })
    } finally {
      setOccupe(null)
    }
  }

  return (
    <div className={styles.tiroir}>
      <p className={styles.resultat} role="status" aria-live="polite">
        {resultat}
      </p>

      {triees.length === 0 ? (
        <p className={styles.vide}>Aucune version pour l’instant. Le premier rendu complet créera la v1.</p>
      ) : (
        <ul className={styles.liste} aria-label="Versions">
          {triees.map((v) => {
            const dossier = `rendus/v${v.numero}`
            const enConfirmation = confirmation === v.numero
            const enCours = occupe === v.numero
            return (
              <li key={v.numero} className={styles.version} aria-label={`Version ${v.numero}`}>
                <div className={styles.tete}>
                  <span className={styles.numero}>v{v.numero}</span>
                  {versionCourante === v.numero && <span className={styles.courante}>en cours</span>}
                  {v.origine === 'sauvegarde' && <span className={styles.sauvegarde}>sauvegarde</span>}
                  <time className={styles.date} dateTime={v.cree_le}>
                    {dateVersion(v.cree_le, maintenant)}
                  </time>
                  <button
                    type="button"
                    className={styles.icone}
                    aria-label={`Ouvrir le dossier de la v${v.numero}`}
                    title="Ouvrir le dossier"
                    onClick={() => onOuvrirDossier(dossier)}
                  >
                    <Icone nom="dossier" taille={16} />
                  </button>
                </div>
                {v.note && <p className={styles.note}>{v.note}</p>}
                {v.fichiers.some((f) => !estImage(f.fichier)) && (
                  <div className={styles.puces} role="group" aria-label={`Vidéos de la v${v.numero}`}>
                    {v.fichiers.filter((f) => !estImage(f.fichier)).map((f) => {
                      const chemin = `${dossier}/${f.fichier}`
                      return (
                        <PuceFormat
                          key={chemin}
                          format={f.format}
                          chemin={chemin}
                          enLecture={enLecture === chemin}
                          onLire={onLire}
                        />
                      )
                    })}
                  </div>
                )}
                {v.fichiers.some((f) => estImage(f.fichier)) && (
                  <ul className={styles.annexes} aria-label={`Images de la v${v.numero}`}>
                    {v.fichiers
                      .filter((f) => estImage(f.fichier))
                      .map((f) => (
                        <li key={f.fichier}>{f.fichier}</li>
                      ))}
                  </ul>
                )}
                {(v.annexes?.length ?? 0) > 0 && (
                  <ul className={styles.annexes} aria-label={`Autres fichiers de la v${v.numero}`}>
                    {v.annexes?.map((a) => (
                      <li key={a}>{a}</li>
                    ))}
                  </ul>
                )}
                {(v.avertissements?.length ?? 0) > 0 && (
                  <ul className={styles.avertissements} aria-label={`À savoir sur la v${v.numero}`}>
                    {v.avertissements?.map((a) => (
                      <li key={a}>{a}</li>
                    ))}
                  </ul>
                )}
                {enConfirmation ? (
                  <div className={styles.confirmation} role="group" aria-label={`Confirmer le retour à la v${v.numero}`}>
                    <p>La composition actuelle sera gardée comme une nouvelle version, rien n’est perdu.</p>
                    <div className={styles.actions}>
                      <button
                        type="button"
                        className={styles.primaire}
                        disabled={enCours}
                        aria-busy={enCours}
                        onClick={() => void revenir(v.numero)}
                      >
                        {enCours ? 'Retour en cours…' : `Revenir à la v${v.numero}`}
                      </button>
                      <button
                        type="button"
                        className={styles.lien}
                        disabled={enCours}
                        onClick={() => {
                          setConfirmation(null)
                          setErreur(null)
                        }}
                      >
                        Annuler
                      </button>
                    </div>
                  </div>
                ) : (
                  <button
                    type="button"
                    className={styles.lien}
                    onClick={() => {
                      setConfirmation(v.numero)
                      setErreur(null)
                      setResultat('')
                    }}
                  >
                    Revenir à cette version
                  </button>
                )}
                {erreur?.numero === v.numero && (
                  <p role="alert" className={styles.erreur}>
                    {erreur.message}
                  </p>
                )}
              </li>
            )
          })}
        </ul>
      )}

      {essaisRecents.length > 0 && (
        <section className={styles.essais}>
          <button
            type="button"
            className={styles.bascule}
            aria-expanded={essaisOuverts}
            aria-controls={idEssais}
            onClick={() => setEssaisOuverts((o) => !o)}
          >
            <span aria-hidden="true">{essaisOuverts ? '▾' : '▸'}</span> Essais ({essaisRecents.length})
          </button>
          {essaisOuverts && (
            <ul id={idEssais} className={styles.liste} aria-label="Essais">
              {essaisRecents.map((e) => (
                <li key={e.fichier} className={styles.essai}>
                  <PuceFormat format={e.format} chemin={e.fichier} enLecture={enLecture === e.fichier} onLire={onLire} />
                  <time className={styles.date} dateTime={e.cree_le}>
                    {dateVersion(e.cree_le, maintenant)}
                  </time>
                </li>
              ))}
            </ul>
          )}
        </section>
      )}
    </div>
  )
}
