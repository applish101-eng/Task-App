import { useMemo, useState, type CSSProperties } from 'react'
import { ChevronLeft, ChevronRight, Plus } from 'lucide-react'
import {
  adMonthGrid,
  bsMonthGrid,
  bsMonthsEn,
  bsMonthsNe,
  todayAdIso,
  todayBsDate,
  toNepaliDigits,
  weekdaysNe,
  type BsDate,
} from '../lib/calendar'
import type { CalEvent, Task } from '../lib/store'

interface Props {
  events: CalEvent[]
  tasks: Task[]
  onAddEvent: (dateIso: string, title: string) => void
}

export default function CalendarView({ events, tasks, onAddEvent }: Props) {
  const [system, setSystem] = useState<'BS' | 'AD'>('BS')
  const todayBs = todayBsDate()
  const [bsCursor, setBsCursor] = useState<BsDate>({ year: todayBs.year, month: todayBs.month, day: 1 })
  const now = new Date()
  const [adCursor, setAdCursor] = useState({ year: now.getFullYear(), month: now.getMonth() + 1 })
  const [selected, setSelected] = useState<string>(todayAdIso())
  const [newTitle, setNewTitle] = useState('')

  const marks = useMemo(() => {
    const map = new Map<string, string[]>()
    for (const e of events) map.set(e.date, [...(map.get(e.date) ?? []), e.title])
    for (const t of tasks) if (t.dueDate && t.status !== 'done') map.set(t.dueDate, [...(map.get(t.dueDate) ?? []), `Task: ${t.title}`])
    return map
  }, [events, tasks])

  const moveBs = (delta: number) => {
    let { year, month } = bsCursor
    month += delta
    if (month < 1) { month = 12; year-- }
    if (month > 12) { month = 1; year++ }
    setBsCursor({ year, month, day: 1 })
  }
  const moveAd = (delta: number) => {
    let { year, month } = adCursor
    month += delta
    if (month < 1) { month = 12; year-- }
    if (month > 12) { month = 1; year++ }
    setAdCursor({ year, month })
  }

  const cellStyle = (isToday: boolean, outside: boolean): CSSProperties => ({
    minHeight: 76,
    padding: 6,
    borderRight: '1px solid var(--border)',
    borderBottom: '1px solid var(--border)',
    background: isToday ? 'var(--accent-soft)' : 'var(--surface)',
    opacity: outside ? 0.45 : 1,
    cursor: 'pointer',
    textAlign: 'left',
    width: '100%',
  })

  return (
    <div>
      <div style={{ display: 'flex', alignItems: 'center', gap: 10, flexWrap: 'wrap', marginBottom: 12 }}>
        <div style={{ display: 'flex', border: '1px solid var(--border)', borderRadius: 8, overflow: 'hidden' }}>
          {(['BS', 'AD'] as const).map((s) => (
            <button
              key={s}
              onClick={() => setSystem(s)}
              style={{
                padding: '6px 14px', border: 'none', cursor: 'pointer',
                background: system === s ? 'var(--accent)' : 'var(--surface)',
                color: system === s ? 'var(--accent-contrast)' : 'var(--text)',
                fontWeight: 600,
              }}
            >
              {s === 'BS' ? 'नेपाली (BS)' : 'Gregorian (AD)'}
            </button>
          ))}
        </div>
        <button className="btn-ghost" onClick={() => (system === 'BS' ? moveBs(-1) : moveAd(-1))} aria-label="Previous month"><ChevronLeft size={16} /></button>
        <h2 style={{ margin: 0, fontSize: 19 }}>
          {system === 'BS'
            ? <span className="font-ne">{toNepaliDigits(String(bsCursor.year))} {bsMonthsNe[bsCursor.month - 1]} <span style={{ color: 'var(--text-secondary)', fontSize: 14 }}>· {bsMonthsEn[bsCursor.month - 1]} {bsCursor.year}</span></span>
            : `${new Date(adCursor.year, adCursor.month - 1).toLocaleDateString('en-GB', { month: 'long' })} ${adCursor.year}`}
        </h2>
        <button className="btn-ghost" onClick={() => (system === 'BS' ? moveBs(1) : moveAd(1))} aria-label="Next month"><ChevronRight size={16} /></button>
        <button className="btn-ghost" onClick={() => { setBsCursor({ year: todayBs.year, month: todayBs.month, day: 1 }); setAdCursor({ year: now.getFullYear(), month: now.getMonth() + 1 }); setSelected(todayAdIso()) }}>Today</button>
      </div>

      <div className="card" style={{ overflow: 'hidden' }}>
        <div style={{ display: 'grid', gridTemplateColumns: 'repeat(7, 1fr)', background: 'var(--bg-secondary)' }}>
          {weekdaysNe.map((w, i) => (
            <div key={w} className="font-ne" style={{ padding: '6px 8px', fontSize: 12.5, color: 'var(--text-secondary)', borderBottom: '1px solid var(--border)' }}>
              {w} <span style={{ opacity: 0.7 }}>{['Sun', 'Mon', 'Tue', 'Wed', 'Thu', 'Fri', 'Sat'][i]}</span>
            </div>
          ))}
        </div>
        {system === 'BS'
          ? bsMonthGrid(bsCursor.year, bsCursor.month).map((week, wi) => (
              <div key={wi} style={{ display: 'grid', gridTemplateColumns: 'repeat(7, 1fr)' }}>
                {week.map((d, di) => (
                  <button key={di} style={cellStyle(d.today, d.outside)} onClick={() => setSelected(d.ad)}>
                    <div className="font-ne" style={{ fontWeight: d.today ? 700 : 550, fontSize: 15 }}>{toNepaliDigits(String(d.day))}</div>
                    <div style={{ fontSize: 11, color: 'var(--text-secondary)' }}>{d.ad.slice(8)} {new Date(d.ad + 'T00:00:00').toLocaleDateString('en-GB', { month: 'short' })}</div>
                    {(marks.get(d.ad) ?? []).slice(0, 2).map((m, i) => (
                      <div key={i} style={{ fontSize: 11, background: 'var(--accent-soft)', borderRadius: 4, padding: '1px 4px', marginTop: 2, whiteSpace: 'nowrap', overflow: 'hidden', textOverflow: 'ellipsis' }}>{m}</div>
                    ))}
                  </button>
                ))}
              </div>
            ))
          : adMonthGrid(adCursor.year, adCursor.month).map((week, wi) => (
              <div key={wi} style={{ display: 'grid', gridTemplateColumns: 'repeat(7, 1fr)' }}>
                {week.map((d, di) => (
                  <button key={di} style={cellStyle(d.today, d.outside)} onClick={() => setSelected(d.adIso)}>
                    <div style={{ fontWeight: d.today ? 700 : 550, fontSize: 15 }}>{d.day}</div>
                    <div className="font-ne" style={{ fontSize: 11, color: 'var(--text-secondary)' }}>{toNepaliDigits(String(d.bs.day))} {bsMonthsNe[d.bs.month - 1]}</div>
                    {(marks.get(d.adIso) ?? []).slice(0, 2).map((m, i) => (
                      <div key={i} style={{ fontSize: 11, background: 'var(--accent-soft)', borderRadius: 4, padding: '1px 4px', marginTop: 2, whiteSpace: 'nowrap', overflow: 'hidden', textOverflow: 'ellipsis' }}>{m}</div>
                    ))}
                  </button>
                ))}
              </div>
            ))}
      </div>

      <div className="card" style={{ marginTop: 12, padding: 14 }}>
        <div style={{ fontWeight: 600, marginBottom: 6 }}>
          {selected} · <span className="font-ne"><SelectedBs iso={selected} /></span>
        </div>
        {(marks.get(selected) ?? []).length === 0
          ? <p style={{ color: 'var(--text-secondary)', margin: '4px 0 10px' }}>Nothing scheduled on this day.</p>
          : (marks.get(selected) ?? []).map((m, i) => <div key={i} style={{ padding: '3px 0' }}>• {m}</div>)}
        <div style={{ display: 'flex', gap: 8, marginTop: 8 }}>
          <input className="input" placeholder="Add an event on this day…" value={newTitle} onChange={(e) => setNewTitle(e.target.value)}
            onKeyDown={(e) => { if (e.key === 'Enter' && newTitle.trim()) { onAddEvent(selected, newTitle.trim()); setNewTitle('') } }} />
          <button className="btn-accent" onClick={() => { if (newTitle.trim()) { onAddEvent(selected, newTitle.trim()); setNewTitle('') } }}><Plus size={15} /> Add</button>
        </div>
        <p style={{ fontSize: 12.5, color: 'var(--text-secondary)', marginTop: 8 }}>
          Supported range BS 1975–2100 (AD 1918–2044). Nepal holidays layer ships empty until a verified
          government source dataset is added — no festival dates are invented.
        </p>
      </div>
    </div>
  )
}

import { adIsoToBs } from '../lib/calendar'
function SelectedBs({ iso }: { iso: string }) {
  try {
    const bs = adIsoToBs(iso)
    return <>{toNepaliDigits(`${bs.year} ${bsMonthsNe[bs.month - 1]} ${bs.day}`)}</>
  } catch {
    return <>outside supported range</>
  }
}
