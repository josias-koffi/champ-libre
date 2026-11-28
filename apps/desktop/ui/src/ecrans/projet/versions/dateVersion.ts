const heure = (d: Date) => d.toLocaleTimeString('fr-FR', { hour: '2-digit', minute: '2-digit' })

function memeJour(a: Date, b: Date): boolean {
  return a.getFullYear() === b.getFullYear() && a.getMonth() === b.getMonth() && a.getDate() === b.getDate()
}

/**
 * Date lisible d'une version : « à l’instant », « il y a 5 min », « aujourd’hui à 09:30 »,
 * « hier à 14:02 », sinon « 12 nov. à 14:02 » (avec l'année si ce n'est pas la même).
 */
export function dateVersion(iso: string, maintenant: Date = new Date()): string {
  const d = new Date(iso)
  if (Number.isNaN(d.getTime())) return ''
  const s = Math.max(0, Math.round((maintenant.getTime() - d.getTime()) / 1000))
  if (s < 60) return 'à l’instant'
  if (s < 3600) return `il y a ${Math.floor(s / 60)} min`
  if (memeJour(d, maintenant)) return `aujourd’hui à ${heure(d)}`
  const veille = new Date(maintenant)
  veille.setDate(veille.getDate() - 1)
  if (memeJour(d, veille)) return `hier à ${heure(d)}`
  const jour = d.toLocaleDateString('fr-FR', {
    day: 'numeric',
    month: 'short',
    ...(d.getFullYear() === maintenant.getFullYear() ? {} : { year: 'numeric' }),
  })
  return `${jour} à ${heure(d)}`
}
