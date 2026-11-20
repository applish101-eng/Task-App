import { describe, it, expect } from 'vitest'
import { adIsoToBs, bsToAdIsoString, daysInMonthBs } from './calendar'

describe('BS/AD conversion — golden dates from independent sources', () => {
  it('matches nepdate crate docs: 2024-07-30 = 2081-04-15', () => {
    expect(adIsoToBs('2024-07-30')).toEqual({ year: 2081, month: 4, day: 15 })
    expect(bsToAdIsoString({ year: 2081, month: 4, day: 15 })).toBe('2024-07-30')
  })
  it('matches adtobs crate docs: 2023-11-29 = 2080-08-13', () => {
    expect(adIsoToBs('2023-11-29')).toEqual({ year: 2080, month: 8, day: 13 })
  })
  it('matches range edges: 1918-04-13 = 1975-01-01, 2044-04-12 = 2100-12-30', () => {
    expect(adIsoToBs('1918-04-13')).toEqual({ year: 1975, month: 1, day: 1 })
    expect(adIsoToBs('2044-04-12')).toEqual({ year: 2100, month: 12, day: 30 })
  })
  it('round-trips a full BS year (2083, 365 days)', () => {
    let count = 0
    for (let m = 1; m <= 12; m++) {
      for (let d = 1; d <= daysInMonthBs(2083, m); d++) {
        const ad = bsToAdIsoString({ year: 2083, month: m, day: d })
        expect(adIsoToBs(ad)).toEqual({ year: 2083, month: m, day: d })
        count++
      }
    }
    expect(count).toBe(365)
  })
  it('rejects out-of-range AD dates instead of guessing', () => {
    expect(() => adIsoToBs('1918-04-12')).toThrow()
    expect(() => adIsoToBs('2044-04-13')).toThrow()
  })
})
