import { useEffect, useMemo, useRef, useState, type ReactNode } from 'react'
import {
  CalendarDays, CheckSquare, FileText, Home, Inbox, KanbanSquare, Moon, Plus,
  RefreshCw, Search, Settings as SettingsIcon, Star, Sun, Zap,
} from 'lucide-react'
import CalendarView from './components/CalendarView'
import {
  emptyBlock, isTauri, loadData, saveData, uid,
  type AppData, type Block, type Page, type Task, type TaskStatus,
} from './lib/store'
import { adIsoToBs, bsMonthsNe, formatAdLong, todayAdIso, todayBsDate, toNepaliDigits } from './lib/calendar'

type View = 'home' | 'inbox' | 'notes' | 'calendar' | 'tasks' | 'boards' | 'search' | 'favorites' | 'sync' | 'settings'
type Theme = 'light' | 'dark' | 'system'

const NAV: Array<{ id: View; label: string; icon: ReactNode }> = [
  { id: 'home', label: 'Home', icon: <Home size={17} /> },
  { id: 'inbox', label: 'Inbox', icon: <Inbox size={17} /> },
  { id: 'notes', label: 'Notes', icon: <FileText size={17} /> },
  { id: 'calendar', label: 'Calendar', icon: <CalendarDays size={17} /> },
  { id: 'tasks', label: 'Tasks', icon: <CheckSquare size={17} /> },
  { id: 'boards', label: 'Boards', icon: <KanbanSquare size={17} /> },
  { id: 'search', label: 'Search', icon: <Search size={17} /> },
  { id: 'favorites', label: 'Favorites', icon: <Star size={17} /> },
  { id: 'sync', label: 'Sync', icon: <RefreshCw size={17} /> },
  { id: 'settings', label: 'Settings', icon: <SettingsIcon size={17} /> },
]

export default function App() {
  const [data, setData] = useState<AppData>(() => loadData())
  const [view, setView] = useState<View>('home')
  const [pageId, setPageId] = useState<string | null>(null)
  const [saveState, setSaveState] = useState<'saved' | 'saving' | 'error'>('saved')
  const [theme, setTheme] = useState<Theme>(() => (localStorage.getItem('sutra.theme') as Theme) || 'system')
  const [capture, setCapture] = useState('')
  const [palette, setPalette] = useState(false)
  const [paletteQuery, setPaletteQuery] = useState('')
  const saveTimer = useRef<number | undefined>(undefined)

  // Persist with debounce. "Saved" is shown ONLY after the write succeeds.
  const persist = (next: AppData) => {
    setData(next)
    setSaveState('saving')
    window.clearTimeout(saveTimer.current)
    saveTimer.current = window.setTimeout(() => {
      try {
        saveData(next)
        setSaveState('saved')
      } catch {
        setSaveState('error')
      }
    }, 400)
  }
  const mutate = (fn: (d: AppData) => AppData) => {
    const next = fn(structuredClone(data))
    next.journal += 1 // every mutation is one journal/op entry, as in the SQLite op log
    persist(next)
  }

  useEffect(() => {
    const apply = () => {
      const dark = theme === 'dark' || (theme === 'system' && window.matchMedia('(prefers-color-scheme: dark)').matches)
      document.documentElement.dataset.theme = dark ? 'dark' : 'light'
    }
    apply()
    localStorage.setItem('sutra.theme', theme)
  }, [theme])

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      const mod = e.ctrlKey || e.metaKey
      if (mod && e.key.toLowerCase() === 'k') { e.preventDefault(); setPalette((p) => !p) }
      else if (mod && e.shiftKey && e.key.toLowerCase() === 'n') { e.preventDefault(); document.getElementById('quick-capture')?.focus() }
      else if (mod && e.key.toLowerCase() === 'n') { e.preventDefault(); addPage() }
      else if (e.key === 'Escape') setPalette(false)
    }
    window.addEventListener('keydown', onKey)
    return () => window.removeEventListener('keydown', onKey)
  })

  const today = todayAdIso()
  const todayBs = todayBsDate()
  const todaysTasks = data.tasks.filter((t) => t.dueDate === today && t.status !== 'done')
  const overdue = data.tasks.filter((t) => t.dueDate && t.dueDate < today && t.status !== 'done')
  const upcomingEvents = data.events.filter((e) => e.date >= today).sort((a, b) => a.date.localeCompare(b.date)).slice(0, 5)
  const recentPages = [...data.pages].sort((a, b) => b.updatedAt - a.updatedAt).slice(0, 5)
  const currentPage = data.pages.find((p) => p.id === pageId) ?? null

  function addPage(parentId: string | null = null) {
    const page: Page = {
      id: uid(), parentId, title: '', favorite: false,
      blocks: [emptyBlock()], createdAt: Date.now(), updatedAt: Date.now(),
    }
    mutate((d) => ({ ...d, pages: [...d.pages, page] }))
    setPageId(page.id)
    setView('notes')
  }

  function updatePage(page: Page) {
    mutate((d) => ({ ...d, pages: d.pages.map((p) => (p.id === page.id ? { ...page, updatedAt: Date.now() } : p)) }))
  }

  function addTask(title: string, status: TaskStatus = 'inbox', dueDate: string | null = null) {
    const task: Task = { id: uid(), title, status, priority: 'none', dueDate, project: null, createdAt: Date.now(), updatedAt: Date.now() }
    mutate((d) => ({ ...d, tasks: [...d.tasks, task] }))
  }

  const searchResults = useMemo(() => {
    const q = paletteQuery.trim().toLowerCase()
    if (!q) return []
    return [
      ...data.pages.filter((p) => p.title.toLowerCase().includes(q) || p.blocks.some((b) => b.text.toLowerCase().includes(q))).map((p) => ({ kind: 'Page', label: p.title || 'Untitled', go: () => { setPageId(p.id); setView('notes') } })),
      ...data.tasks.filter((t) => t.title.toLowerCase().includes(q)).map((t) => ({ kind: 'Task', label: t.title, go: () => setView('tasks') })),
      ...data.events.filter((e) => e.title.toLowerCase().includes(q)).map((e) => ({ kind: 'Event', label: `${e.title} — ${e.date}`, go: () => setView('calendar') })),
    ]
  }, [paletteQuery, data])

  return (
    <div style={{ display: 'flex', height: '100%' }}>
      {/* Sidebar (desktop) */}
      <aside className="sutra-sidebar" style={{ width: 248, flexShrink: 0, borderRight: '1px solid var(--border)', background: 'var(--bg-secondary)', padding: 12, display: 'flex', flexDirection: 'column', gap: 2, overflowY: 'auto' }}>
        <div style={{ display: 'flex', alignItems: 'center', gap: 9, padding: '4px 8px 12px' }}>
          <LogoMark />
          <div>
            <div style={{ fontWeight: 700, fontSize: 16, lineHeight: 1.1 }}>Sutra</div>
            <div style={{ fontSize: 11.5, color: 'var(--text-secondary)' }}>Personal workspace</div>
          </div>
        </div>
        <input id="quick-capture" className="input" placeholder="⚡ Quick capture — Enter adds a task"
          value={capture} onChange={(e) => setCapture(e.target.value)}
          onKeyDown={(e) => { if (e.key === 'Enter' && capture.trim()) { addTask(capture.trim(), 'inbox'); setCapture('') } }}
          style={{ marginBottom: 10 }} />
        {NAV.slice(0, 6).map((n) => (
          <button key={n.id} className={`nav-item ${view === n.id ? 'active' : ''}`} onClick={() => setView(n.id)}>{n.icon}{n.label}</button>
        ))}
        <div style={{ fontSize: 11.5, color: 'var(--text-secondary)', padding: '12px 10px 4px', fontWeight: 600 }}>PAGES</div>
        {data.pages.filter((p) => !p.parentId).map((p) => (
          <PageTree key={p.id} page={p} pages={data.pages} depth={0} activeId={pageId}
            onOpen={(id) => { setPageId(id); setView('notes') }} onAddChild={(id) => addPage(id)} />
        ))}
        <button className="nav-item" onClick={() => addPage()}><Plus size={16} /> New page</button>
        <div style={{ flex: 1 }} />
        {NAV.slice(6).map((n) => (
          <button key={n.id} className={`nav-item ${view === n.id ? 'active' : ''}`} onClick={() => setView(n.id)}>{n.icon}{n.label}</button>
        ))}
        <div style={{ fontSize: 12, color: 'var(--text-secondary)', padding: '8px 10px', borderTop: '1px solid var(--border)', marginTop: 6 }}>
          {data.journal === 0 ? 'Synced' : `${data.journal} change${data.journal === 1 ? '' : 's'} pending`} · {isTauri ? 'SQLite' : 'Browser dev storage'}
          <br />{saveState === 'saved' ? 'All changes saved' : saveState === 'saving' ? 'Saving…' : 'Save failed — your edit is still on screen'}
        </div>
      </aside>

      {/* Main */}
      <main style={{ flex: 1, overflowY: 'auto', padding: '22px 26px 90px' }}>
        {view === 'home' && (
          <div style={{ maxWidth: 880, margin: '0 auto' }}>
            <h1 style={{ fontSize: 24, margin: '0 0 2px' }}>
              <span className="font-ne">{toNepaliDigits(String(todayBs.year))} {bsMonthsNe[todayBs.month - 1]} {toNepaliDigits(String(todayBs.day))}</span>
            </h1>
            <p style={{ color: 'var(--text-secondary)', margin: '0 0 18px' }}>{formatAdLong(today)}</p>
            <div style={{ display: 'grid', gridTemplateColumns: 'repeat(auto-fit, minmax(250px, 1fr))', gap: 14 }}>
              <section className="card" style={{ padding: 16 }}>
                <h3 style={{ margin: '0 0 8px', fontSize: 15 }}>Today's tasks</h3>
                {todaysTasks.length === 0 && overdue.length === 0 && <Empty text="No tasks due today. Capture one above, or press Ctrl+Shift+N." />}
                {overdue.map((t) => <TaskRow key={t.id} task={t} overdue onToggle={() => toggleTask(t)} />)}
                {todaysTasks.map((t) => <TaskRow key={t.id} task={t} onToggle={() => toggleTask(t)} />)}
              </section>
              <section className="card" style={{ padding: 16 }}>
                <h3 style={{ margin: '0 0 8px', fontSize: 15 }}>Upcoming events</h3>
                {upcomingEvents.length === 0 && <Empty text="No upcoming events. Add one from the Calendar." />}
                {upcomingEvents.map((e) => (
                  <div key={e.id} style={{ padding: '4px 0' }}>
                    <strong>{e.title}</strong>
                    <div style={{ fontSize: 12.5, color: 'var(--text-secondary)' }}>{e.date} · <span className="font-ne">{(() => { const b = adIsoToBs(e.date); return `${toNepaliDigits(String(b.day))} ${bsMonthsNe[b.month - 1]} ${toNepaliDigits(String(b.year))}` })()}</span></div>
                  </div>
                ))}
              </section>
              <section className="card" style={{ padding: 16 }}>
                <h3 style={{ margin: '0 0 8px', fontSize: 15 }}>Recent pages</h3>
                {recentPages.length === 0 && <Empty text="No pages yet. Create your first page with Ctrl+N." />}
                {recentPages.map((p) => (
                  <button key={p.id} className="nav-item" onClick={() => { setPageId(p.id); setView('notes') }}>
                    <FileText size={15} /> {p.title || 'Untitled'}
                  </button>
                ))}
              </section>
              <section className="card" style={{ padding: 16 }}>
                <h3 style={{ margin: '0 0 8px', fontSize: 15 }}>Daily plan</h3>
                <p style={{ color: 'var(--text-secondary)', margin: 0, fontSize: 14 }}>
                  {overdue.length > 0 ? `${overdue.length} overdue item${overdue.length === 1 ? '' : 's'} need attention first. ` : ''}
                  {todaysTasks.length > 0 ? `${todaysTasks.length} task${todaysTasks.length === 1 ? '' : 's'} due today.` : 'Nothing due today — a good day to plan ahead in the Calendar or Boards.'}
                </p>
              </section>
            </div>
          </div>
        )}

        {(view === 'tasks' || view === 'inbox') && (
          <TaskList title={view === 'inbox' ? 'Inbox' : 'Tasks'} tasks={data.tasks.filter((t) => (view === 'inbox' ? t.status === 'inbox' : true))}
            onAdd={(title) => addTask(title, view === 'inbox' ? 'inbox' : 'todo', view === 'tasks' ? today : null)}
            onToggle={(t) => toggleTask(t)} />
        )}

        {view === 'notes' && (
          currentPage
            ? <PageEditor page={currentPage} onChange={updatePage}
                onDelete={() => { mutate((d) => ({ ...d, pages: d.pages.filter((p) => p.id !== currentPage.id) })); setPageId(null) }}
                onToggleFavorite={() => updatePage({ ...currentPage, favorite: !currentPage.favorite })} />
            : <div style={{ maxWidth: 640, margin: '40px auto', textAlign: 'center' }}>
                <h2>No page open</h2>
                <p style={{ color: 'var(--text-secondary)' }}>Pick a page from the sidebar, or create one.</p>
                <button className="btn-accent" onClick={() => addPage()}><Plus size={15} /> New page</button>
              </div>
        )}

        {view === 'calendar' && (
          <div style={{ maxWidth: 980, margin: '0 auto' }}>
            <CalendarView events={data.events} tasks={data.tasks}
              onAddEvent={(date, title) => mutate((d) => ({ ...d, events: [...d.events, { id: uid(), title, date, allDay: true, createdAt: Date.now() }] }))} />
          </div>
        )}

        {view === 'boards' && <BoardView tasks={data.tasks} onMove={(t, s) => mutate((d) => ({ ...d, tasks: d.tasks.map((x) => (x.id === t.id ? { ...x, status: s } : x)) }))} onAdd={(title) => addTask(title, 'todo')} />}

        {view === 'search' && (
          <div style={{ maxWidth: 640, margin: '0 auto' }}>
            <h2>Search</h2>
            <input className="input" autoFocus placeholder="Search pages, tasks, events…" value={paletteQuery} onChange={(e) => setPaletteQuery(e.target.value)} />
            <p style={{ fontSize: 12.5, color: 'var(--text-secondary)' }}>In the Tauri build this runs on SQLite FTS5 (unicode61, Devanagari-aware). Here it filters the same data locally.</p>
            {searchResults.map((r, i) => (
              <button key={i} className="nav-item" onClick={() => { r.go(); setPaletteQuery('') }}>
                <span style={{ fontSize: 11, border: '1px solid var(--border)', borderRadius: 4, padding: '1px 5px' }}>{r.kind}</span> {r.label}
              </button>
            ))}
            {paletteQuery && searchResults.length === 0 && <Empty text="No results." />}
          </div>
        )}

        {view === 'favorites' && (
          <div style={{ maxWidth: 640, margin: '0 auto' }}>
            <h2>Favorites</h2>
            {data.pages.filter((p) => p.favorite).length === 0 && <Empty text="Star a page to pin it here." />}
            {data.pages.filter((p) => p.favorite).map((p) => (
              <button key={p.id} className="nav-item" onClick={() => { setPageId(p.id); setView('notes') }}><Star size={15} /> {p.title || 'Untitled'}</button>
            ))}
          </div>
        )}

        {view === 'sync' && (
          <div style={{ maxWidth: 640, margin: '0 auto' }}>
            <h2>Sync</h2>
            <section className="card" style={{ padding: 16 }}>
              <p style={{ margin: '0 0 6px' }}><strong>Status:</strong> {data.journal === 0 ? 'Synced (no pending changes)' : `Changes pending — ${data.journal} local change${data.journal === 1 ? '' : 's'} not yet synced`}</p>
              <p style={{ margin: '0 0 6px', fontSize: 14, color: 'var(--text-secondary)' }}>
                Storage on this device: {isTauri ? 'SQLite (sutra.db, WAL mode)' : 'Browser development storage (localStorage). The desktop/mobile builds store the same data in SQLite.'}
              </p>
              <p style={{ margin: 0, fontSize: 14, color: 'var(--text-secondary)' }}>
                No devices are paired yet. Local Wi-Fi discovery, QR pairing and encrypted sync arrive in
                Phase 4 — this screen will then list paired devices, last-sync times and any conflicts.
                Nothing here contacts a server: Sutra has no cloud.
              </p>
            </section>
          </div>
        )}

        {view === 'settings' && (
          <div style={{ maxWidth: 640, margin: '0 auto' }}>
            <h2>Settings</h2>
            <section className="card" style={{ padding: 16 }}>
              <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center' }}>
                <div>
                  <div style={{ fontWeight: 600 }}>Theme</div>
                  <div style={{ fontSize: 13, color: 'var(--text-secondary)' }}>Device-only — never synced, so your phone and desktop can differ.</div>
                </div>
                <div style={{ display: 'flex', gap: 6 }}>
                  {(['light', 'system', 'dark'] as Theme[]).map((t) => (
                    <button key={t} className={theme === t ? 'btn-accent' : 'btn-ghost'} onClick={() => setTheme(t)}>
                      {t === 'light' ? <Sun size={14} /> : t === 'dark' ? <Moon size={14} /> : <Zap size={14} />} {t}
                    </button>
                  ))}
                </div>
              </div>
              <div style={{ borderTop: '1px solid var(--border)', marginTop: 14, paddingTop: 14, fontSize: 14, color: 'var(--text-secondary)' }}>
                Default timezone: Asia/Kathmandu · Week starts Sunday · Calendar range BS 1975–2100.
                Backups and device pairing live here from Phase 5 / Phase 4.
              </div>
            </section>
          </div>
        )}
      </main>

      {/* Mobile bottom nav */}
      <nav className="sutra-bottomnav">
        {NAV.slice(0, 5).map((n) => (
          <button key={n.id} onClick={() => setView(n.id)} style={{ background: 'none', border: 'none', cursor: 'pointer', color: view === n.id ? 'var(--accent)' : 'var(--text-secondary)', display: 'flex', flexDirection: 'column', alignItems: 'center', fontSize: 10.5, gap: 2, flex: 1, padding: '7px 0' }}>
            {n.icon}{n.label}
          </button>
        ))}
        <button onClick={() => setView('sync')} style={{ background: 'none', border: 'none', cursor: 'pointer', color: view === 'sync' ? 'var(--accent)' : 'var(--text-secondary)', display: 'flex', flexDirection: 'column', alignItems: 'center', fontSize: 10.5, gap: 2, flex: 1, padding: '7px 0' }}>
          <RefreshCw size={17} />Sync
        </button>
      </nav>

      {/* Command palette (Ctrl/Cmd+K) */}
      {palette && (
        <div style={{ position: 'fixed', inset: 0, background: 'rgba(0,0,0,0.35)', zIndex: 50 }} onClick={() => setPalette(false)}>
          <div className="card" style={{ maxWidth: 520, margin: '12vh auto 0', padding: 12 }} onClick={(e) => e.stopPropagation()}>
            <input className="input" autoFocus placeholder="Search or jump to…" value={paletteQuery} onChange={(e) => setPaletteQuery(e.target.value)} />
            {searchResults.map((r, i) => (
              <button key={i} className="nav-item" onClick={() => { r.go(); setPalette(false); setPaletteQuery('') }}>
                <span style={{ fontSize: 11, border: '1px solid var(--border)', borderRadius: 4, padding: '1px 5px' }}>{r.kind}</span> {r.label}
              </button>
            ))}
            {!paletteQuery && <p style={{ fontSize: 13, color: 'var(--text-secondary)', padding: '6px 4px 0' }}>Type to search pages, tasks and events. Ctrl+N new page · Ctrl+Shift+N quick capture · Esc close.</p>}
          </div>
        </div>
      )}

      <style>{`
        .sutra-bottomnav { display: none; }
        @media (max-width: 760px) {
          .sutra-sidebar { display: none !important; }
          .sutra-bottomnav { display: flex; position: fixed; bottom: 0; left: 0; right: 0; background: var(--surface); border-top: 1px solid var(--border); z-index: 40; }
        }
      `}</style>
    </div>
  )

  function toggleTask(t: Task) {
    mutate((d) => ({ ...d, tasks: d.tasks.map((x) => (x.id === t.id ? { ...x, status: x.status === 'done' ? 'todo' : 'done', updatedAt: Date.now() } : x)) }))
  }
}

function LogoMark() {
  // Geometric mark: three connected nodes on a thread — pages, tasks, time.
  return (
    <svg width="30" height="30" viewBox="0 0 32 32" aria-hidden="true">
      <path d="M7 24 C 13 8, 19 24, 25 8" fill="none" stroke="var(--accent)" strokeWidth="2.4" strokeLinecap="round" />
      <circle cx="7" cy="24" r="3.4" fill="var(--accent)" />
      <circle cx="16" cy="16" r="3.4" fill="var(--surface)" stroke="var(--accent)" strokeWidth="2.2" />
      <circle cx="25" cy="8" r="3.4" fill="var(--accent)" />
    </svg>
  )
}

function Empty({ text }: { text: string }) {
  return <p style={{ color: 'var(--text-secondary)', fontSize: 14, margin: '4px 0' }}>{text}</p>
}

function TaskRow({ task, onToggle, overdue }: { task: Task; onToggle: () => void; overdue?: boolean }) {
  return (
    <label style={{ display: 'flex', gap: 9, alignItems: 'flex-start', padding: '5px 0', cursor: 'pointer' }}>
      <input type="checkbox" checked={task.status === 'done'} onChange={onToggle} style={{ marginTop: 3 }} />
      <span style={{ textDecoration: task.status === 'done' ? 'line-through' : 'none', color: overdue ? 'var(--danger)' : undefined }}>
        {task.title}
        {overdue && <span style={{ fontSize: 12 }}> · overdue {task.dueDate}</span>}
        {task.priority !== 'none' && <span style={{ fontSize: 12, color: 'var(--text-secondary)' }}> · {task.priority}</span>}
      </span>
    </label>
  )
}

function TaskList({ title, tasks, onAdd, onToggle }: { title: string; tasks: Task[]; onAdd: (t: string) => void; onToggle: (t: Task) => void }) {
  const [draft, setDraft] = useState('')
  return (
    <div style={{ maxWidth: 680, margin: '0 auto' }}>
      <h2>{title}</h2>
      <div style={{ display: 'flex', gap: 8, marginBottom: 12 }}>
        <input className="input" placeholder="Add a task and press Enter…" value={draft} onChange={(e) => setDraft(e.target.value)}
          onKeyDown={(e) => { if (e.key === 'Enter' && draft.trim()) { onAdd(draft.trim()); setDraft('') } }} />
        <button className="btn-accent" onClick={() => { if (draft.trim()) { onAdd(draft.trim()); setDraft('') } }}>Add</button>
      </div>
      {tasks.length === 0 && <Empty text="Nothing here yet." />}
      {tasks.map((t) => <TaskRow key={t.id} task={t} onToggle={() => onToggle(t)} overdue={!!t.dueDate && t.dueDate < todayAdIso() && t.status !== 'done'} />)}
    </div>
  )
}

function PageTree({ page, pages, depth, activeId, onOpen, onAddChild }: {
  page: Page; pages: Page[]; depth: number; activeId: string | null
  onOpen: (id: string) => void; onAddChild: (id: string) => void
}) {
  const children = pages.filter((p) => p.parentId === page.id)
  return (
    <div>
      <div style={{ display: 'flex', alignItems: 'center' }}>
        <button className={`nav-item ${activeId === page.id ? 'active' : ''}`} style={{ paddingLeft: 10 + depth * 14 }} onClick={() => onOpen(page.id)}>
          <FileText size={15} /> <span style={{ whiteSpace: 'nowrap', overflow: 'hidden', textOverflow: 'ellipsis' }}>{page.title || 'Untitled'}</span>
        </button>
        <button title="Add sub-page" style={{ background: 'none', border: 'none', cursor: 'pointer', color: 'var(--text-secondary)' }} onClick={() => onAddChild(page.id)}><Plus size={14} /></button>
      </div>
      {children.map((c) => (
        <PageTree key={c.id} page={c} pages={pages} depth={depth + 1} activeId={activeId} onOpen={onOpen} onAddChild={onAddChild} />
      ))}
    </div>
  )
}

function PageEditor({ page, onChange, onDelete, onToggleFavorite }: {
  page: Page; onChange: (p: Page) => void; onDelete: () => void; onToggleFavorite: () => void
}) {
  const setBlock = (b: Block) => onChange({ ...page, blocks: page.blocks.map((x) => (x.id === b.id ? b : x)) })
  const addBlockAfter = (index: number) => {
    const blocks = [...page.blocks]
    blocks.splice(index + 1, 0, emptyBlock())
    onChange({ ...page, blocks })
  }
  return (
    <div style={{ maxWidth: 760, margin: '0 auto' }}>
      <div style={{ display: 'flex', gap: 8, justifyContent: 'flex-end' }}>
        <button className="btn-ghost" onClick={onToggleFavorite}><Star size={14} /> {page.favorite ? 'Favorited' : 'Favorite'}</button>
        <button className="btn-ghost" style={{ color: 'var(--danger)' }} onClick={() => { if (confirm('Move this page to trash? In the full build this is a recoverable tombstone, never an instant hard delete.')) onDelete() }}>Delete</button>
      </div>
      <input value={page.title} placeholder="Untitled"
        onChange={(e) => onChange({ ...page, title: e.target.value })}
        style={{ width: '100%', fontSize: 30, fontWeight: 700, border: 'none', background: 'transparent', color: 'var(--text)', padding: '6px 0 14px', outline: 'none' }} />
      <p style={{ fontSize: 12.5, color: 'var(--text-secondary)', marginTop: -8 }}>
        Phase 1 block editor — type <code>/</code> is coming with the TipTap editor in Phase 2. Blocks below already
        save as individual blocks, which is what makes per-block sync merging possible.
      </p>
      {page.blocks.map((b, i) => (
        <div key={b.id} style={{ display: 'flex', gap: 8, alignItems: 'flex-start', marginBottom: 4 }}>
          <select value={b.type} onChange={(e) => setBlock({ ...b, type: e.target.value as Block['type'] })}
            style={{ background: 'var(--surface)', color: 'var(--text-secondary)', border: '1px solid var(--border)', borderRadius: 6, fontSize: 12, padding: '3px 4px', marginTop: 4 }}>
            <option value="paragraph">Text</option>
            <option value="heading1">H1</option>
            <option value="heading2">H2</option>
            <option value="heading3">H3</option>
            <option value="todo">To-do</option>
            <option value="bullet">Bullet</option>
            <option value="quote">Quote</option>
            <option value="divider">Divider</option>
          </select>
          {b.type === 'todo' && <input type="checkbox" checked={!!b.checked} onChange={(e) => setBlock({ ...b, checked: e.target.checked })} style={{ marginTop: 9 }} />}
          {b.type === 'divider'
            ? <hr style={{ flex: 1, borderColor: 'var(--border)' }} />
            : <textarea value={b.text} rows={1} placeholder={i === 0 ? 'Start writing…' : 'Type here…'}
                onChange={(e) => setBlock({ ...b, text: e.target.value })}
                onKeyDown={(e) => { if (e.key === 'Enter' && !e.shiftKey) { e.preventDefault(); addBlockAfter(i) } }}
                style={{
                  flex: 1, border: 'none', background: 'transparent', color: 'var(--text)', resize: 'none',
                  fontSize: b.type === 'heading1' ? 24 : b.type === 'heading2' ? 20 : b.type === 'heading3' ? 17 : 15,
                  fontWeight: b.type.startsWith('heading') ? 650 : 400,
                  fontStyle: b.type === 'quote' ? 'italic' : 'normal', padding: '5px 2px', outline: 'none',
                  textDecoration: b.type === 'todo' && b.checked ? 'line-through' : 'none',
                }} />}
          <button title="Remove block" style={{ background: 'none', border: 'none', cursor: 'pointer', color: 'var(--text-secondary)', marginTop: 5 }}
            onClick={() => onChange({ ...page, blocks: page.blocks.filter((x) => x.id !== b.id) })}>×</button>
        </div>
      ))}
      <button className="btn-ghost" onClick={() => onChange({ ...page, blocks: [...page.blocks, emptyBlock()] })}><Plus size={14} /> Add block</button>
    </div>
  )
}

const BOARD_COLUMNS: Array<{ status: TaskStatus; label: string }> = [
  { status: 'inbox', label: 'Backlog / Inbox' },
  { status: 'todo', label: 'To Do' },
  { status: 'in_progress', label: 'In Progress' },
  { status: 'done', label: 'Done' },
]

function BoardView({ tasks, onMove, onAdd }: { tasks: Task[]; onMove: (t: Task, s: TaskStatus) => void; onAdd: (title: string) => void }) {
  const [draft, setDraft] = useState('')
  return (
    <div>
      <div style={{ display: 'flex', gap: 8, marginBottom: 14, maxWidth: 520 }}>
        <input className="input" placeholder="Add a card (creates a real task)…" value={draft} onChange={(e) => setDraft(e.target.value)}
          onKeyDown={(e) => { if (e.key === 'Enter' && draft.trim()) { onAdd(draft.trim()); setDraft('') } }} />
        <button className="btn-accent" onClick={() => { if (draft.trim()) { onAdd(draft.trim()); setDraft('') } }}>Add</button>
      </div>
      <p style={{ fontSize: 12.5, color: 'var(--text-secondary)' }}>Cards are placements of tasks, never copies — moving a card updates the same task everywhere. Drag cards between columns (touch: use the move menu on each card).</p>
      <div style={{ display: 'flex', gap: 12, overflowX: 'auto', paddingBottom: 10 }}>
        {BOARD_COLUMNS.map((col) => (
          <div key={col.status} className="card"
            style={{ minWidth: 240, flex: '1 0 240px', padding: 10, background: 'var(--bg-secondary)' }}
            onDragOver={(e) => e.preventDefault()}
            onDrop={(e) => { const id = e.dataTransfer.getData('text/plain'); const t = tasks.find((x) => x.id === id); if (t) onMove(t, col.status) }}>
            <div style={{ fontWeight: 600, fontSize: 13.5, marginBottom: 8 }}>{col.label}</div>
            {tasks.filter((t) => t.status === col.status).map((t) => (
              <div key={t.id} className="card" draggable
                onDragStart={(e) => e.dataTransfer.setData('text/plain', t.id)}
                style={{ padding: '8px 10px', marginBottom: 8, cursor: 'grab' }}>
                <div style={{ fontSize: 14 }}>{t.title}</div>
                <div style={{ display: 'flex', justifyContent: 'space-between', marginTop: 4 }}>
                  <span style={{ fontSize: 12, color: 'var(--text-secondary)' }}>{t.dueDate ?? ''} {t.priority !== 'none' ? `· ${t.priority}` : ''}</span>
                  <select aria-label="Move card" value={t.status} onChange={(e) => onMove(t, e.target.value as TaskStatus)}
                    style={{ fontSize: 12, background: 'var(--surface)', color: 'var(--text)', border: '1px solid var(--border)', borderRadius: 5 }}>
                    {BOARD_COLUMNS.map((c) => <option key={c.status} value={c.status}>{c.label}</option>)}
                  </select>
                </div>
              </div>
            ))}
            {tasks.filter((t) => t.status === col.status).length === 0 && <Empty text="No cards." />}
          </div>
        ))}
      </div>
    </div>
  )
}
