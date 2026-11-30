/**
 * Montants en micro-dollars (1 $ = 1 000 000), comme `Montant` côté Rust.
 */

/** « 0,64 $ », « 12,30 $ », « 0,004 $ » sous un centime : identique à `Montant::texte` du cœur. */
export function texteMontant(micro: number): string {
  const m = Math.max(0, Math.round(micro))
  if (m > 0 && m < 10_000) {
    const milliemes = Math.max(1, Math.floor((m + 500) / 1_000))
    return `0,${String(milliemes).padStart(3, '0')} $`
  }
  const centimes = Math.floor((m + 5_000) / 10_000)
  return `${Math.floor(centimes / 100)},${String(centimes % 100).padStart(2, '0')} $`
}

/**
 * Ce que la personne tape (« 30 », « 30,50 », « 30.5 $ ») en micro-dollars ; `null` si ce n'est pas un montant.
 * Sans calcul flottant : les décimales sont lues telles quelles (six au plus).
 */
export function microDepuisSaisie(saisie: string): number | null {
  const net = saisie.replace(/[\s$]/g, '')
  const m = /^(\d+)(?:[.,](\d{1,6}))?$/.exec(net)
  if (!m) return null
  const entier = Number(m[1])
  const decimales = Number((m[2] ?? '').padEnd(6, '0'))
  const micro = entier * 1_000_000 + decimales
  return Number.isSafeInteger(micro) ? micro : null
}

/** Un montant pour un champ de saisie : « 30 » ou « 30,5 » (virgule, sans symbole). */
export function saisieDepuisMicro(micro: number): string {
  const m = Math.max(0, Math.round(micro))
  const entier = Math.floor(m / 1_000_000)
  const reste = String(m % 1_000_000)
    .padStart(6, '0')
    .replace(/0+$/, '')
  return reste ? `${entier},${reste}` : String(entier)
}
