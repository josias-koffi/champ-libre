import type { Montant } from '../../types'

/** Version locale : à remplacer par `composants/montant.ts` quand il existe. Micro-dollars -> « 4,12 $ ». */
export function texteMontant(m: Montant): string {
  if (m > 0 && m < 10_000) return '< 0,01 $'
  const dollars = m / 1_000_000
  return `${dollars.toLocaleString('fr-FR', { minimumFractionDigits: 2, maximumFractionDigits: 2 })} $`
}

/** « 30 », « 12,5 » -> micro-dollars ; `null` si la saisie n'est pas un montant positif ou nul. */
export function montantDepuisSaisie(saisie: string): Montant | null {
  const t = saisie.trim().replace(/\s/g, '').replace(',', '.').replace(/\$$/, '')
  if (!/^\d+(\.\d+)?$/.test(t)) return null
  return Math.round(parseFloat(t) * 1_000_000)
}

/** Montant -> texte de saisie en dollars (« 30 », « 12,5 »). */
export function saisieDepuisMontant(m: Montant): string {
  return String(m / 1_000_000).replace('.', ',')
}
