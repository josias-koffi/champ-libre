import type { ErreurCle } from '../../types'

export function messageErreur(e: unknown): string {
  if (typeof e === 'string') return e
  if (e && typeof e === 'object' && 'message' in e) return String((e as { message: unknown }).message)
  return String(e)
}

/** Une erreur de commande de clé (objet `ErreurCle`), ou `null` pour toute autre erreur. */
export function erreurCle(e: unknown): ErreurCle | null {
  if (e && typeof e === 'object' && 'genre' in e && 'message' in e) return e as ErreurCle
  return null
}
