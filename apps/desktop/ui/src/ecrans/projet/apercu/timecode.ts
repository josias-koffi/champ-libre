/** Images par seconde du timecode affiché (les compositions HyperFrames sont rendues à 30 i/s). */
export const IMAGES_PAR_SECONDE = 30

const deux = (n: number) => String(n).padStart(2, '0')

/** `hh:mm:ss:ii`, comme la maquette : heures, minutes, secondes, images. */
export function timecode(secondes: number, fps = IMAGES_PAR_SECONDE): string {
  const s = Number.isFinite(secondes) && secondes > 0 ? secondes : 0
  const total = Math.floor(s)
  const images = Math.min(fps - 1, Math.floor((s - total) * fps))
  return `${deux(Math.floor(total / 3600))}:${deux(Math.floor(total / 60) % 60)}:${deux(total % 60)}:${deux(images)}`
}
