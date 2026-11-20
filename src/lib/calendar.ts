// Calendar facade for the frontend.
// In the Tauri build, conversion is also available from Rust
// (commands `ad_to_bs` / `bs_to_ad` in src-tauri) using the identical
// verified dataset. In browser dev mode this module uses
// @inicrea/bikram-sambat-core, the package the Rust dataset was
// generated from — both are tested against the same golden dates.
import {
  adToBs,
  bsToAdIso,
  daysInBsMonth,
  getBsMonthCalendar,
  formatBs,
  toNepaliDigits,
  todayBs,
  BS_MONTHS_EN,
  BS_MONTHS_NE,
  WEEKDAYS_NE,
  WEEKDAYS_EN,
} from '@inicrea/bikram-sambat-core'

export interface BsDate {
  year: number
  month: number // 1..12
  day: number
}

export const bsMonthsEn = BS_MONTHS_EN
export const bsMonthsNe = BS_MONTHS_NE
export const weekdaysNe = WEEKDAYS_NE
export const weekdaysEn = WEEKDAYS_EN
export { toNepaliDigits }

export function adIsoToBs(iso: string): BsDate {
  return adToBs(iso) as BsDate
}

export function bsToAdIsoString(d: BsDate): string {
  return bsToAdIso(d)
}

export function todayBsDate(): BsDate {
  return todayBs() as BsDate
}

export function todayAdIso(): string {
  const now = new Date()
  const m = String(now.getMonth() + 1).padStart(2, '0')
  const day = String(now.getDate()).padStart(2, '0')
  return `${now.getFullYear()}-${m}-${day}`
}

export function daysInMonthBs(year: number, month: number): number {
  return daysInBsMonth(year, month)
}

export interface BsCalDay {
  day: number
  ad: string
  weekday: number // 0 = Sunday
  outside: boolean
  today: boolean
}

/** Month grid for a BS month, weeks starting Sunday. Includes leading/trailing days. */
export function bsMonthGrid(year: number, month: number): BsCalDay[][] {
  const cal = getBsMonthCalendar(year, month) as unknown as {
    days: Array<{ day: number; ad: string; weekday: number; outside: boolean; today: boolean }>
  }
  const flat: BsCalDay[] = cal.days.map((d) => ({
    day: d.day,
    ad: d.ad,
    weekday: d.weekday,
    outside: d.outside,
    today: d.today,
  }))
  const weeks: BsCalDay[][] = []
  for (let i = 0; i < flat.length; i += 7) weeks.push(flat.slice(i, i + 7))
  return weeks
}

/** Month grid for an AD month, weeks starting Sunday. Each cell carries its BS date. */
export function adMonthGrid(year: number, month: number): Array<Array<{ adIso: string; day: number; bs: BsDate; outside: boolean; today: boolean }>> {
  const first = new Date(Date.UTC(year, month - 1, 1))
  const startOffset = first.getUTCDay() // Sunday = 0
  const start = new Date(Date.UTC(year, month - 1, 1 - startOffset))
  const todayIso = todayAdIso()
  const weeks: Array<Array<{ adIso: string; day: number; bs: BsDate; outside: boolean; today: boolean }>> = []
  for (let w = 0; w < 6; w++) {
    const week: Array<{ adIso: string; day: number; bs: BsDate; outside: boolean; today: boolean }> = []
    for (let d = 0; d < 7; d++) {
      const cur = new Date(start.getTime() + (w * 7 + d) * 86_400_000)
      const iso = cur.toISOString().slice(0, 10)
      week.push({
        adIso: iso,
        day: cur.getUTCDate(),
        bs: adIsoToBs(iso),
        outside: cur.getUTCMonth() !== month - 1,
        today: iso === todayIso,
      })
    }
    weeks.push(week)
  }
  return weeks
}

export function formatBsLongNe(d: BsDate): string {
  return formatBs(d, 'YYYY MMMM DD', { locale: 'ne' } as never)
}

export function formatAdLong(iso: string): string {
  const d = new Date(iso + 'T00:00:00')
  return d.toLocaleDateString('en-GB', { day: 'numeric', month: 'long', year: 'numeric', weekday: 'long' })
}
