import { describe, expect, it } from 'vitest'
import { microDepuisSaisie, saisieDepuisMicro, texteMontant } from './montant'

describe('texteMontant (comme Montant::texte du cœur)', () => {
  it('formate en français', () => {
    expect(texteMontant(0)).toBe('0,00 $')
    expect(texteMontant(640_000)).toBe('0,64 $')
    expect(texteMontant(12_300_000)).toBe('12,30 $')
    expect(texteMontant(4_756_000)).toBe('4,76 $')
    expect(texteMontant(30_000_000)).toBe('30,00 $')
  })
  it('montre trois décimales sous un centime', () => {
    expect(texteMontant(4_000)).toBe('0,004 $')
    expect(texteMontant(1)).toBe('0,001 $')
    expect(texteMontant(9_999)).toBe('0,010 $')
    expect(texteMontant(10_000)).toBe('0,01 $')
  })
})

describe('microDepuisSaisie', () => {
  it('lit des dollars entiers ou décimaux', () => {
    expect(microDepuisSaisie('30')).toBe(30_000_000)
    expect(microDepuisSaisie('30,50')).toBe(30_500_000)
    expect(microDepuisSaisie(' 30.5 $ ')).toBe(30_500_000)
    expect(microDepuisSaisie('0,64')).toBe(640_000)
  })
  it('refuse le reste', () => {
    for (const v of ['', 'abc', '-3', '1,2,3', '1,1234567', '1e3']) expect(microDepuisSaisie(v)).toBeNull()
  })
  it('refait le chemin inverse', () => {
    expect(saisieDepuisMicro(30_000_000)).toBe('30')
    expect(saisieDepuisMicro(30_500_000)).toBe('30,5')
    expect(microDepuisSaisie(saisieDepuisMicro(640_000))).toBe(640_000)
  })
})
