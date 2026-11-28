import { analyserBlocs, analyserEnLigne } from './analyseMarkdown'
import styles from './Discussion.module.css'

function EnLigne({ texte }: { texte: string }) {
  return (
    <>
      {analyserEnLigne(texte).map((m, i) =>
        m.type === 'gras' ? (
          <strong key={i}>{m.texte}</strong>
        ) : m.type === 'code' ? (
          <code key={i} className={styles.codeLigne}>
            {m.texte}
          </code>
        ) : (
          <span key={i}>{m.texte}</span>
        ),
      )}
    </>
  )
}

/** Rend du Markdown simple sans `dangerouslySetInnerHTML` : tout passe par des éléments React. */
export function Markdown({ texte }: { texte: string }) {
  return (
    <>
      {analyserBlocs(texte).map((b, i) => {
        if (b.type === 'paragraphe') {
          return (
            <p key={i} className={styles.paragraphe}>
              <EnLigne texte={b.texte} />
            </p>
          )
        }
        if (b.type === 'code') {
          return (
            <pre key={i} className={styles.bloc}>
              {b.texte}
            </pre>
          )
        }
        const Liste = b.ordonnee ? 'ol' : 'ul'
        return (
          <Liste key={i} className={styles.liste}>
            {b.elements.map((e, j) => (
              <li key={j}>
                <EnLigne texte={e} />
              </li>
            ))}
          </Liste>
        )
      })}
    </>
  )
}
