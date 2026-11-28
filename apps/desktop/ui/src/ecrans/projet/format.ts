/** « 1,5 Mo », « 12 Ko », « 800 o ». */
export function tailleLisible(octets: number | null): string {
  if (octets === null) return ''
  const nombre = (n: number) => (n >= 10 ? Math.round(n) : Math.round(n * 10) / 10).toString().replace('.', ',')
  if (octets < 1024) return `${octets} o`
  if (octets < 1024 * 1024) return `${nombre(octets / 1024)} Ko`
  if (octets < 1024 ** 3) return `${nombre(octets / 1024 ** 2)} Mo`
  return `${nombre(octets / 1024 ** 3)} Go`
}

/** Date simple : « à l’instant », « il y a 5 min », « hier », sinon la date. */
export function dateRelative(ms: number | null, maintenant: number = Date.now()): string {
  if (ms === null) return ''
  const s = Math.max(0, Math.round((maintenant - ms) / 1000))
  if (s < 60) return 'à l’instant'
  const min = Math.floor(s / 60)
  if (min < 60) return `il y a ${min} min`
  const h = Math.floor(min / 60)
  if (h < 24) return `il y a ${h} h`
  const j = Math.floor(h / 24)
  if (j === 1) return 'hier'
  if (j < 7) return `il y a ${j} j`
  return new Date(ms).toLocaleDateString('fr-FR', { day: 'numeric', month: 'short', year: 'numeric' })
}

/** Les deux derniers segments d'un chemin absolu (Windows ou Unix). */
export function deuxDerniers(chemin: string): string[] {
  return chemin.split(/[\\/]+/).filter(Boolean).slice(-2)
}
