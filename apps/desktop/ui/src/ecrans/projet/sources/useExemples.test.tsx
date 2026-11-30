import { afterEach, describe, expect, it, vi } from 'vitest'
import { act, renderHook } from '@testing-library/react'
import { EXEMPLES, PAUSE_EXEMPLES_MS, useExemples } from './useExemples'

afterEach(() => {
  vi.useRealTimers()
  vi.unstubAllGlobals()
})

function mouvement(reduit: boolean) {
  vi.stubGlobal('matchMedia', (q: string) => ({ matches: reduit && q.includes('reduce'), media: q }))
}

describe('useExemples', () => {
  it('fait défiler les exemples toutes les 4 secondes', () => {
    vi.useFakeTimers()
    mouvement(false)
    const { result } = renderHook(() => useExemples(true, 'Dis ce que tu veux…'))
    expect(result.current).toBe(EXEMPLES[0])
    act(() => void vi.advanceTimersByTime(PAUSE_EXEMPLES_MS))
    expect(result.current).toBe(EXEMPLES[1])
  })

  it('s’arrête dès qu’on écrit', () => {
    vi.useFakeTimers()
    mouvement(false)
    const { result, rerender } = renderHook(({ actif }) => useExemples(actif, 'Dis ce que tu veux…'), { initialProps: { actif: true } })
    rerender({ actif: false })
    expect(result.current).toBe('Dis ce que tu veux…')
    act(() => void vi.advanceTimersByTime(PAUSE_EXEMPLES_MS * 3))
    expect(result.current).toBe('Dis ce que tu veux…')
  })

  it('reste immobile si le mouvement est réduit', () => {
    vi.useFakeTimers()
    mouvement(true)
    const { result } = renderHook(() => useExemples(true, 'Dis ce que tu veux…'))
    act(() => void vi.advanceTimersByTime(PAUSE_EXEMPLES_MS * 2))
    expect(result.current).toBe('Dis ce que tu veux…')
  })
})
