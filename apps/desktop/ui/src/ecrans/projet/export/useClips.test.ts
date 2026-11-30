import { describe, expect, it } from 'vitest'
import { lirePieces } from './useClips'

describe('lirePieces', () => {
  it('lit la réponse actuelle', () => {
    expect(lirePieces({ clips: ['teaser'], image: true, carrousel: false })).toEqual({ clips: ['teaser'], image: true, carrousel: false })
  })

  it('accepte l’ancienne liste de clips', () => {
    expect(lirePieces(['a', 'b'])).toEqual({ clips: ['a', 'b'], image: false, carrousel: false })
  })

  it('ignore le reste', () => {
    for (const v of [null, undefined, 'x', 3, { image: true }, { ecarts: [] }]) {
      expect(lirePieces(v)).toEqual({ clips: [], image: false, carrousel: false })
    }
  })
})
