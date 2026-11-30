import type { ChangeEvent } from 'react'
import type { Format } from '../../../types'
import { ligneAu, type SousTitresApercu } from './useSousTitres'
import { Icone } from '../../../composants/Icone'
import type { ApercuProjet } from './useApercu'
import { timecode } from './timecode'
import styles from './Apercu.module.css'

/** Ce que montre l'image : la composition, une vidéo, ou une explication quand il n'y a rien à voir. */
export function CadreApercu({
  apercu,
  format,
  sousTitres,
}: {
  apercu: ApercuProjet
  format: Format
  sousTitres?: SousTitresApercu
}) {
  const { media, src, etat } = apercu
  if (media) {
    return (
      <video
        className={styles.cadre}
        aria-label={`Vidéo lue : ${media.chemin}`}
        autoPlay
        playsInline
        {...apercu.videoProps}
      />
    )
  }
  if (src) {
    return (
      <>
        <iframe
          ref={apercu.iframeRef}
          className={styles.cadre}
          src={src}
          title={`Aperçu de la composition en ${format}`}
          allow="autoplay"
        />
        {sousTitres?.actif && <SurimpressionSousTitres lignes={ligneAu(sousTitres.sousTitres, etat.temps)} />}
        {etat.erreur && (
          <p role="alert" className={styles.alerte}>
            {etat.erreur}
          </p>
        )}
      </>
    )
  }
  return null
}

/** Les sous-titres par-dessus l'image, à la taille du cadre ; ce n'est qu'un aperçu, rien n'est gravé. */
function SurimpressionSousTitres({ lignes }: { lignes: string[] | null }) {
  return (
    <div className={styles.surimpression} data-testid="sous-titres-apercu">
      {lignes && (
        <p className={styles.sousTitre}>
          {lignes.map((l, i) => (
            <span key={i} className={styles.ligneSousTitre}>
              {l}
            </span>
          ))}
        </p>
      )}
    </div>
  )
}

/** Message au centre de l'image quand l'aperçu ne peut pas montrer de composition. */
export function EtatVideApercu({ apercu, format }: { apercu: ApercuProjet; format: Format }) {
  const { info, erreur, media, src } = apercu
  if (media || src) return null
  let texte: string | null = null
  if (erreur) texte = erreur
  else if (info?.pret) texte = `Pas encore de composition en ${format}. Demande-la à l’agent.`
  if (!texte) return null
  return (
    <p className={styles.vide} role={erreur ? 'alert' : 'status'}>
      {texte}
    </p>
  )
}

/** Lecture, timecode et barre de position. */
export function BarreLecture({ apercu, sousTitres }: { apercu: ApercuProjet; sousTitres?: SousTitresApercu }) {
  const { etat, media, src } = apercu
  const actif = Boolean(media || src)
  const duree = etat.duree ?? 0
  const peutAller = actif && etat.pret && duree > 0

  function surPosition(e: ChangeEvent<HTMLInputElement>) {
    apercu.aller(Number(e.target.value))
  }

  return (
    <div className={styles.lecture}>
      <button
        type="button"
        className={styles.lire}
        disabled={!actif || !etat.pret}
        aria-label={etat.enLecture ? 'Pause' : 'Lire'}
        aria-keyshortcuts="Space"
        title={etat.enLecture ? 'Pause (Espace)' : 'Lire (Espace)'}
        onClick={apercu.basculer}
      >
        <Icone nom={etat.enLecture ? 'pause' : 'lecture'} taille={16} />
      </button>
      <span className={styles.timecode}>
        {timecode(etat.temps)}
      </span>
      <input
        type="range"
        className={styles.position}
        aria-label="Position dans la vidéo"
        min={0}
        max={duree > 0 ? duree : 1}
        step={0.01}
        value={Math.min(etat.temps, duree > 0 ? duree : 1)}
        disabled={!peutAller}
        aria-valuetext={`${timecode(etat.temps)} sur ${timecode(duree)}`}
        onChange={surPosition}
      />
      {sousTitres?.disponible && (
        <button
          type="button"
          className={styles.optionSousTitres}
          aria-pressed={sousTitres.actif}
          disabled={!apercu.src}
          title={apercu.src ? 'Montrer les sous-titres sur l’image' : 'Pas de composition pour ce format'}
          onClick={sousTitres.basculer}
        >
          <span aria-hidden="true" className={styles.marqueCC}>
            CC
          </span>
          Sous-titres
        </button>
      )}
    </div>
  )
}
