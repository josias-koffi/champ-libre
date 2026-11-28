/** Le système de la personne, lu dans l'agent utilisateur du navigateur embarqué. */
export type Systeme = 'mac' | 'windows' | 'linux'

/**
 * Devine le système depuis la chaîne d'agent utilisateur (WKWebView, WebView2, WebKitGTK).
 * Sans indice, on suppose Linux : c'est le cas où l'on dessine les boutons de fenêtre soi-même.
 */
export function detecterSysteme(agent: string = typeof navigator === 'undefined' ? '' : navigator.userAgent): Systeme {
  if (/Macintosh|Mac OS X|Macintosh;/i.test(agent)) return 'mac'
  if (/Windows/i.test(agent)) return 'windows'
  return 'linux'
}

/** Vrai sous macOS, où les trois pastilles natives restent posées sur notre barre. */
export function estMac(agent?: string): boolean {
  return detecterSysteme(agent) === 'mac'
}
