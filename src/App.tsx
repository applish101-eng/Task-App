import { Suspense, lazy, useEffect, useMemo, useRef, useState, type ReactNode } from 'react'
import {
  CalendarDays, CheckSquare, FileText, Home, Inbox, KanbanSquare, Moon, Plus,
  RefreshCw, Search, Settings as SettingsIcon, Star, Sun, Zap,
} from 'lucide-react'
import CalendarView from './components/CalendarView'
import {
  nativeBootstrap, nativeCreateEvent, nativeCreatePage, nativeCreateTask,
  nativeDeletePage, nativeGetBlocks, nativeListEvents, nativeListPages,
  nativeListTasks, nativeSaveBlocks, nativeSearch, nativeSetTaskStatus, nativeBackup,
  nativeListWorkspaces,
  nativeSyncIdentity, nativeSyncDiscovered, nativeSyncPeers, nativeSyncConnect,
  nativeSyncWithPeer, nativeSyncConflicts, nativeSyncResolve,
  type SyncIdentity, type DiscoveredPeer, type Peer, type Conflict,
  nativeUpdatePageTitle, rowToEvent, rowToPage, rowToTask, type BootstrapInfo,
} from './lib/native'
import {
  emptyBlock, isTauri, loadData, saveData, uid,
  type AppData, type Page, type Task, type TaskStatus,
} from './lib/store'
import { adIsoToBs, bsMonthsNe, formatAdLong, todayAdIso, todayBsDate, toNepaliDigits } from './lib/calendar'
// The TipTap editor (ProseMirror) is the heaviest part of the bundle; it is
// code-split so the app shell, calendar and tasks load first and the editor
// chunk arrives only when a page is opened.
const BlockEditor = lazy(() => import('./components/BlockEditor'))
import { pageText, blockText } from './lib/blocks'

/** Human-readable preview of one side of a sync conflict. */
function conflictPreview(payloadJson: string): string {
  try {
    const p = JSON.parse(payloadJson) as Record<string, unknown>
    if (typeof p.title === 'string') return p.title || '(untitled)'
    if (typeof p.status === 'string') return `Status: ${p.status}`
    if (p.state === 'deleted') return 'Deleted'
    if (p.state === 'exists') return 'Kept (edited)'
    if (Array.isArray(p.blocks)) {
      const text = (p.blocks as Array<{ id: string; type: string; content_json: string }>)
        .map((b) => blockText({ id: b.id, type: b.type, contentJson: b.content_json }))
        .filter(Boolean)
        .join(' · ')
      return text || '(empty page)'
    }
    return '(no preview)'
  } catch {
    return '(unreadable)'
  }
}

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
  // Native mode must not even READ the browser adapter's storage: the two
  // data paths are fully isolated. Native state starts empty and is filled
  // from SQLite by the startup effect below.
  const [data, setData] = useState<AppData>(() => (isTauri ? { pages: [], tasks: [], events: [], journal: 0 } : loadData()))
  const [view, setView] = useState<View>('home')
  const [pageId, setPageId] = useState<string | null>(null)
  const [saveState, setSaveState] = useState<'saved' | 'saving' | 'error'>('saved')
  const [theme, setTheme] = useState<Theme>(() => (localStorage.getItem('sutra.theme') as Theme) || 'system')
  const [capture, setCapture] = useState('')
  const [palette, setPalette] = useState(false)
  const [paletteQuery, setPaletteQuery] = useState('')
  const [nativeInfo, setNativeInfo] = useState<BootstrapInfo | null>(null)
  const [nativeSearchResults, setNativeSearchResults] = useState<Array<[string, string, string]>>([])
  const [backupMsg, setBackupMsg] = useState('')
  const [syncInfo, setSyncInfo] = useState<SyncIdentity | null>(null)
  const [discovered, setDiscovered] = useState<DiscoveredPeer[]>([])
  const [peers, setPeers] = useState<Peer[]>([])
  const [conflicts, setConflicts] = useState<Conflict[]>([])
  const [addrInput, setAddrInput] = useState('')
  const [codeInput, setCodeInput] = useState('')
  const [syncMsg, setSyncMsg] = useState('')
  const workspaceRef = useRef<string | null>(null)
  const saveTimer = useRef<number | undefined>(undefined)
  const nativeSaveTimer = useRef<number | undefined>(undefined)

  // Native mode: load everything from SQLite via Rust commands at startup.
  // The localStorage adapter is never read or written in this mode.
  useEffect(() => {
    if (!isTauri) return
    ;(async () => {
      try {
        const info = await nativeBootstrap()
        setNativeInfo(info)
        workspaceRef.current = info.workspace_id
        // Read across ALL workspaces: synced content keeps the workspace id
        // it was created in on the other device.
        const workspaces = await nativeListWorkspaces()
        const ids = workspaces.length > 0 ? workspaces.map((w) => w.id) : [info.workspace_id]
        const [pageLists, taskLists, eventLists] = await Promise.all([
          Promise.all(ids.map((id) => nativeListPages(id))),
          Promise.all(ids.map((id) => nativeListTasks(id))),
          Promise.all(ids.map((id) => nativeListEvents(id))),
        ])
        setData({
          pages: pageLists.flat().map(rowToPage),
          tasks: taskLists.flat().map(rowToTask),
          events: eventLists.flat().map(rowToEvent),
          journal: info.pending_ops,
        })
        setSaveState('saved')
      } catch {
        setSaveState('error')
      }
    })()
  }, [])

  // Persist with debounce. "Saved" is shown ONLY after the write succeeds.
  // In native mode this function updates React state only — durable writes
  // happen through the explicit Rust commands in the action functions and
  // the page-save effect below, never through localStorage.
  const persist = (next: AppData) => {
    setData(next)
    if (isTauri) return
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
    // Browser mode: the journal counts local changes, mirroring the op log.
    // Native mode: the op count lives in SQLite; it is refreshed from
    // bootstrap after actions, not guessed on the client.
    if (!isTauri) next.journal += 1
    persist(next)
  }

  // ---- Sync panel (native only) ----
  const refreshSyncPanels = async () => {
    if (!isTauri) return
    try {
      const [info, disc, prs, cfs] = await Promise.all([
        nativeSyncIdentity(), nativeSyncDiscovered(), nativeSyncPeers(), nativeSyncConflicts(),
      ])
      setSyncInfo(info)
      setDiscovered(disc)
      setPeers(prs)
      setConflicts(cfs)
    } catch { /* panels retry on the next interval */ }
  }

  useEffect(() => {
    if (!isTauri || view !== 'sync') return
    void refreshSyncPanels()
    const t = window.setInterval(() => void refreshSyncPanels(), 5000)
    return () => window.clearInterval(t)
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [view])

  const reloadNativeData = async () => {
    if (!isTauri || !workspaceRef.current) return
    try {
      const workspaces = await nativeListWorkspaces()
      const ids = workspaces.length > 0 ? workspaces.map((w) => w.id) : [workspaceRef.current]
      const [pageLists, taskLists, eventLists] = await Promise.all([
        Promise.all(ids.map((id) => nativeListPages(id))),
        Promise.all(ids.map((id) => nativeListTasks(id))),
        Promise.all(ids.map((id) => nativeListEvents(id))),
      ])
      // Replace (not merge): the database is the source of truth after sync,
      // including tombstones and conflict resolutions. Blocks already loaded
      // for open pages are preserved by id.
      setData((d) => {
        const loadedBlocks = new Map(d.pages.map((p) => [p.id, p.blocks]))
        return {
          ...d,
          pages: pageLists.flat().map(rowToPage).map((p) => ({ ...p, blocks: loadedBlocks.get(p.id) ?? p.blocks })),
          tasks: taskLists.flat().map(rowToTask),
          events: eventLists.flat().map(rowToEvent),
        }
      })
    } catch { /* data refresh is best-effort after a successful sync */ }
  }

  const afterSync = async (msg: string) => {
    setSyncMsg(msg)
    await refreshSyncPanels()
    await reloadNativeData()
    void refreshPendingOps()
  }

  const connectByAddress = async () => {
    const address = addrInput.trim()
    if (!address) { setSyncMsg('Enter the other device’s address first.'); return }
    setSyncMsg('Connecting…')
    try {
      const outcome = await nativeSyncConnect(address, codeInput.trim() ? codeInput.trim() : null)
      if (outcome.status === 'needs_pairing') {
        setSyncMsg(`Found “${outcome.peer_name}”. Enter the pairing code shown on that device and connect again.`)
      } else {
        await afterSync(`Synced with ${outcome.peer_name}: sent ${outcome.sent}, received ${outcome.received}${outcome.conflicts ? `, ${outcome.conflicts} conflict(s) need your decision above` : ''}.`)
      }
    } catch (e) {
      setSyncMsg(`Sync failed: ${String(e)}`)
    }
  }

  const syncPeer = async (deviceId: string) => {
    setSyncMsg('Syncing…')
    try {
      const outcome = await nativeSyncWithPeer(deviceId)
      await afterSync(`Synced with ${outcome.peer_name}: sent ${outcome.sent}, received ${outcome.received}${outcome.conflicts ? `, ${outcome.conflicts} conflict(s) above` : ''}.`)
    } catch (e) {
      setSyncMsg(`Sync failed: ${String(e)}`)
    }
  }

  const resolveConflict = async (conflictId: string, keepRemote: boolean) => {
    try {
      await nativeSyncResolve(conflictId, keepRemote)
      await refreshSyncPanels()
      await reloadNativeData()
      setSyncMsg('Conflict resolved. The decision will reach the other device on the next sync.')
    } catch (e) {
      setSyncMsg(`Could not resolve: ${String(e)}`)
    }
  }

  const refreshPendingOps = async () => {
    if (!isTauri) return
    try {
      const info = await nativeBootstrap()
      setNativeInfo(info)
      setData((d) => ({ ...d, journal: info.pending_ops }))
    } catch { /* count refresh is best-effort; data itself is already saved */ }
  }

  useEffect(() => {
    const apply = () => {
      const dark = theme === 'dark' || (theme === 'system' && window.matchMedia('(prefers-color-scheme: dark)').matches)
      document.documentElement.dataset.theme = dark ? 'dark' : 'light'
    }
    apply()
    localStorage.setItem('sutra.theme', theme)
  }, [theme])

  // Native mode: debounced autosave of the open page (title + blocks) to
  // SQLite. "Saved" appears only after both commands resolve.
  const currentPageRef = useRef<Page | null>(null)
  useEffect(() => {
    if (!isTauri || !pageId) return
    const page = data.pages.find((p) => p.id === pageId)
    if (!page) return
    if (currentPageRef.current && currentPageRef.current.id === page.id
        && currentPageRef.current.title === page.title
        && currentPageRef.current.blocks === page.blocks) return
    currentPageRef.current = page
    setSaveState('saving')
    window.clearTimeout(nativeSaveTimer.current)
    nativeSaveTimer.current = window.setTimeout(async () => {
      try {
        await nativeUpdatePageTitle(page.id, page.title)
        await nativeSaveBlocks(page.id, page.blocks)
        setSaveState('saved')
        void refreshPendingOps()
      } catch {
        setSaveState('error')
      }
    }, 600)
  }, [data.pages, pageId])

  // Native mode: the Search view queries SQLite FTS5 through Rust.
  useEffect(() => {
    if (!isTauri || view !== 'search') return
    const q = paletteQuery.trim()
    if (!q) { setNativeSearchResults([]); return }
    const t = window.setTimeout(async () => {
      try {
        setNativeSearchResults(await nativeSearch(q))
      } catch {
        setNativeSearchResults([])
      }
    }, 250)
    return () => window.clearTimeout(t)
  }, [paletteQuery, view])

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

  async function addPage(parentId: string | null = null) {
    if (isTauri && workspaceRef.current) {
      setSaveState('saving')
      try {
        const id = await nativeCreatePage(workspaceRef.current, parentId, '')
        const page: Page = { id, parentId, title: '', favorite: false, blocks: [emptyBlock()], createdAt: Date.now(), updatedAt: Date.now() }
        setData((d) => ({ ...d, pages: [...d.pages, page] }))
        setSaveState('saved')
        void refreshPendingOps()
        setPageId(id)
        setView('notes')
      } catch {
        setSaveState('error')
      }
      return
    }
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

  // Native mode: opening a page loads its blocks from SQLite.
  async function openPage(id: string) {
    setPageId(id)
    setView('notes')
    if (!isTauri) return
    const existing = data.pages.find((p) => p.id === id)
    if (existing && existing.blocks.length > 0) return
    try {
      const blocks = await nativeGetBlocks(id)
      setData((d) => ({
        ...d,
        pages: d.pages.map((p) => (p.id === id ? { ...p, blocks: blocks.length > 0 ? blocks : [emptyBlock()] } : p)),
      }))
    } catch {
      setSaveState('error')
    }
  }

  async function addTask(title: string, status: TaskStatus = 'inbox', dueDate: string | null = null) {
    if (isTauri && workspaceRef.current) {
      setSaveState('saving')
      try {
        const id = await nativeCreateTask(workspaceRef.current, title)
        if (status !== 'todo') await nativeSetTaskStatus(id, status)
        const task: Task = { id, title, status, priority: 'none', dueDate, project: null, createdAt: Date.now(), updatedAt: Date.now() }
        setData((d) => ({ ...d, tasks: [...d.tasks, task] }))
        setSaveState('saved')
        void refreshPendingOps()
      } catch {
        setSaveState('error')
      }
      return
    }
    const task: Task = { id: uid(), title, status, priority: 'none', dueDate, project: null, createdAt: Date.now(), updatedAt: Date.now() }
    mutate((d) => ({ ...d, tasks: [...d.tasks, task] }))
  }

  const searchResults = useMemo(() => {
    const q = paletteQuery.trim().toLowerCase()
    if (!q) return []
    return [
      ...data.pages.filter((p) => p.title.toLowerCase().includes(q) || pageText(p.blocks).toLowerCase().includes(q)).map((p) => ({ kind: 'Page', label: p.title || 'Untitled', go: () => openPage(p.id) })),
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
            onOpen={openPage} onAddChild={(id) => addPage(id)} />
        ))}
        <button className="nav-item" onClick={() => addPage()}><Plus size={16} /> New page</button>
        <div style={{ flex: 1 }} />
        {NAV.slice(6).map((n) => (
          <button key={n.id} className={`nav-item ${view === n.id ? 'active' : ''}`} onClick={() => setView(n.id)}>{n.icon}{n.label}</button>
        ))}
        <div style={{ fontSize: 12, color: 'var(--text-secondary)', padding: '8px 10px', borderTop: '1px solid var(--border)', marginTop: 6 }}>
          {data.journal === 0 ? 'Synced' : `${data.journal} change${data.journal === 1 ? '' : 's'} pending`} · {isTauri ? `SQLite${nativeInfo ? ` · schema v${nativeInfo.schema_version}` : ''}` : 'Browser dev storage'}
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
                  <button key={p.id} className="nav-item" onClick={() => openPage(p.id)}>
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
            ? <div style={{ maxWidth: 760, margin: '0 auto' }}>
                <div style={{ display: 'flex', gap: 8, justifyContent: 'flex-end' }}>
                  <button className="btn-ghost" onClick={() => updatePage({ ...currentPage, favorite: !currentPage.favorite })}><Star size={14} /> {currentPage.favorite ? 'Favorited' : 'Favorite'}</button>
                  <button className="btn-ghost" style={{ color: 'var(--danger)' }} onClick={() => { if (confirm('Move this page to trash? This is a recoverable tombstone in the database, never an instant hard delete.')) deletePageNative(currentPage) }}>Delete</button>
                </div>
                <input value={currentPage.title} placeholder="Untitled"
                  onChange={(e) => updatePage({ ...currentPage, title: e.target.value })}
                  style={{ width: '100%', fontSize: 30, fontWeight: 700, border: 'none', background: 'transparent', color: 'var(--text)', padding: '6px 0 14px', outline: 'none' }} />
                <Suspense fallback={<p style={{ color: 'var(--text-secondary)', fontSize: 14 }}>Loading editor…</p>}>
                  <BlockEditor page={currentPage} onChange={updatePage} />
                </Suspense>
              </div>
            : <div style={{ maxWidth: 640, margin: '40px auto', textAlign: 'center' }}>
                <h2>No page open</h2>
                <p style={{ color: 'var(--text-secondary)' }}>Pick a page from the sidebar, or create one.</p>
                <button className="btn-accent" onClick={() => addPage()}><Plus size={15} /> New page</button>
              </div>
        )}

        {view === 'calendar' && (
          <div style={{ maxWidth: 980, margin: '0 auto' }}>
            <CalendarView events={data.events} tasks={data.tasks}
              onAddEvent={(date, title) => addEventNative(date, title)} />
          </div>
        )}

        {view === 'boards' && <BoardView tasks={data.tasks} onMove={(t, s) => moveTask(t, s)} onAdd={(title) => addTask(title, 'todo')} />}

        {view === 'search' && (
          <div style={{ maxWidth: 640, margin: '0 auto' }}>
            <h2>Search</h2>
            <input className="input" autoFocus placeholder="Search pages, tasks, events…" value={paletteQuery} onChange={(e) => setPaletteQuery(e.target.value)} />
            <p style={{ fontSize: 12.5, color: 'var(--text-secondary)' }}>{isTauri ? 'Running on SQLite FTS5 (unicode61, Devanagari-aware) through the Rust database layer.' : 'Browser dev mode: filters the local data. In the Tauri build this runs on SQLite FTS5.'}</p>
            {isTauri && paletteQuery.trim() && nativeSearchResults.map((r, i) => (
              <button key={`n${i}`} className="nav-item" onClick={() => { if (r[0] === 'page') openPage(r[1]); else if (r[0] === 'task') setView('tasks'); else setView('calendar'); setPaletteQuery('') }}>
                <span style={{ fontSize: 11, border: '1px solid var(--border)', borderRadius: 4, padding: '1px 5px' }}>{r[0]}</span> {r[2]}
              </button>
            ))}
            {isTauri && paletteQuery.trim() && nativeSearchResults.length === 0 && <Empty text="No results in the SQLite index." />}
            {!isTauri && searchResults.map((r, i) => (
              <button key={i} className="nav-item" onClick={() => { r.go(); setPaletteQuery('') }}>
                <span style={{ fontSize: 11, border: '1px solid var(--border)', borderRadius: 4, padding: '1px 5px' }}>{r.kind}</span> {r.label}
              </button>
            ))}
            {!isTauri && paletteQuery && searchResults.length === 0 && <Empty text="No results." />}
          </div>
        )}

        {view === 'favorites' && (
          <div style={{ maxWidth: 640, margin: '0 auto' }}>
            <h2>Favorites</h2>
            {data.pages.filter((p) => p.favorite).length === 0 && <Empty text="Star a page to pin it here." />}
            {data.pages.filter((p) => p.favorite).map((p) => (
              <button key={p.id} className="nav-item" onClick={() => openPage(p.id)}><Star size={15} /> {p.title || 'Untitled'}</button>
            ))}
          </div>
        )}

        {view === 'sync' && (
          <div style={{ maxWidth: 640, margin: '0 auto' }}>
            <h2>Sync</h2>
            {!isTauri && (
              <section className="card" style={{ padding: 16 }}>
                <p style={{ margin: 0, fontSize: 14, color: 'var(--text-secondary)' }}>
                  Local-network sync runs in the desktop and mobile builds, where Sutra can open a
                  network listener and store data in SQLite. This browser preview cannot sync.
                  Nothing in Sutra contacts a server — there is no cloud.
                </p>
              </section>
            )}
            {isTauri && (
              <>
                <section className="card" style={{ padding: 16, marginBottom: 12 }}>
                  <div style={{ fontWeight: 650, marginBottom: 6 }}>This device</div>
                  <p style={{ margin: '0 0 4px', fontSize: 14 }}>
                    {syncInfo ? `${syncInfo.name} · port ${syncInfo.port}` : 'Loading…'}
                  </p>
                  <p style={{ margin: '0 0 4px', fontSize: 14, color: 'var(--text-secondary)' }}>
                    To pair another device with this one, enter this code on the other device:
                  </p>
                  <p style={{ margin: '4px 0', fontSize: 30, fontWeight: 750, letterSpacing: 6, color: 'var(--accent)' }}>
                    {syncInfo ? `${syncInfo.pairing_code.slice(0, 3)} ${syncInfo.pairing_code.slice(3)}` : '——— ———'}
                  </p>
                  <p style={{ margin: 0, fontSize: 12.5, color: 'var(--text-secondary)' }}>
                    Fingerprint: <code>{syncInfo ? `${syncInfo.fingerprint.slice(0, 16)}…` : ''}</code> ·{' '}
                    {data.journal} change{data.journal === 1 ? '' : 's'} in the local log
                  </p>
                  <div style={{ marginTop: 10 }}>
                    <button className="btn-ghost" onClick={async () => {
                      setBackupMsg('Creating verified backup…')
                      try {
                        const r = await nativeBackup()
                        setBackupMsg(r.verified ? `Backup created and integrity-verified: ${r.path}` : `Backup written but NOT verified: ${r.path}`)
                      } catch (e) { setBackupMsg(`Backup failed: ${String(e)}`) }
                    }}>Back up now</button>
                    {backupMsg && <span style={{ fontSize: 13, marginLeft: 10 }}>{backupMsg}</span>}
                  </div>
                </section>

                {conflicts.length > 0 && (
                  <section className="card" style={{ padding: 16, marginBottom: 12, borderColor: 'var(--danger)' }}>
                    <div style={{ fontWeight: 650, marginBottom: 8 }}>Conflicts needing your decision ({conflicts.length})</div>
                    {conflicts.map((c) => (
                      <div key={c.id} style={{ borderTop: '1px solid var(--border)', padding: '10px 0' }}>
                        <div style={{ fontSize: 14, marginBottom: 4 }}>
                          <strong>{c.entity_type}</strong> · {c.field ? `field: ${c.field}` : 'deleted on the other device while edited here'}
                        </div>
                        <div style={{ fontSize: 13.5, display: 'grid', gridTemplateColumns: '1fr 1fr', gap: 10 }}>
                          <div><div style={{ color: 'var(--text-secondary)', fontSize: 12 }}>THIS DEVICE</div>{conflictPreview(c.local_payload_json)}</div>
                          <div><div style={{ color: 'var(--text-secondary)', fontSize: 12 }}>OTHER DEVICE</div>{conflictPreview(c.remote_payload_json)}</div>
                        </div>
                        <div style={{ display: 'flex', gap: 8, marginTop: 8 }}>
                          <button className="btn-ghost" onClick={() => resolveConflict(c.id, false)}>Keep mine</button>
                          <button className="btn-ghost" onClick={() => resolveConflict(c.id, true)}>Use theirs</button>
                        </div>
                      </div>
                    ))}
                  </section>
                )}

                <section className="card" style={{ padding: 16, marginBottom: 12 }}>
                  <div style={{ fontWeight: 650, marginBottom: 8 }}>Paired devices</div>
                  {peers.length === 0 && <p style={{ margin: 0, fontSize: 14, color: 'var(--text-secondary)' }}>None yet. Pair from the list below or by address.</p>}
                  {peers.map((p) => (
                    <div key={p.device_id} style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', padding: '6px 0', borderTop: '1px solid var(--border)' }}>
                      <div>
                        <div style={{ fontWeight: 550 }}>{p.display_name}</div>
                        <div style={{ fontSize: 12.5, color: 'var(--text-secondary)' }}>
                          {p.platform} · last sync {p.last_sync_at ? new Date(p.last_sync_at).toLocaleString() : 'never'}
                        </div>
                      </div>
                      <button className="btn-accent" onClick={() => syncPeer(p.device_id)}>Sync now</button>
                    </div>
                  ))}
                </section>

                <section className="card" style={{ padding: 16, marginBottom: 12 }}>
                  <div style={{ fontWeight: 650, marginBottom: 8 }}>On this network</div>
                  {discovered.length === 0 && <p style={{ margin: 0, fontSize: 14, color: 'var(--text-secondary)' }}>No other Sutra devices found yet. Make sure the other device is open on the same Wi-Fi — or connect by address below.</p>}
                  {discovered.map((d) => (
                    <div key={d.device_id} style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', padding: '6px 0', borderTop: '1px solid var(--border)' }}>
                      <div>
                        <div style={{ fontWeight: 550 }}>{d.name}</div>
                        <div style={{ fontSize: 12.5, color: 'var(--text-secondary)' }}>{d.addr}</div>
                      </div>
                      <button className="btn-ghost" onClick={() => { setAddrInput(d.addr); setSyncMsg('Enter the pairing code shown on that device, then Connect.') }}>Connect</button>
                    </div>
                  ))}
                  <div style={{ display: 'flex', gap: 8, marginTop: 12, flexWrap: 'wrap' }}>
                    <input className="input" style={{ flex: '2 1 200px' }} placeholder="IP address:port (e.g. 192.168.1.20:47474)" value={addrInput} onChange={(e) => setAddrInput(e.target.value)} />
                    <input className="input" style={{ flex: '1 1 110px' }} placeholder="Pairing code" value={codeInput} onChange={(e) => setCodeInput(e.target.value.replace(/\s/g, ''))} />
                    <button className="btn-accent" onClick={connectByAddress}>Connect &amp; sync</button>
                  </div>
                  {syncMsg && <p style={{ fontSize: 13.5, marginTop: 10 }}>{syncMsg}</p>}
                </section>
              </>
            )}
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

  async function toggleTask(t: Task) {
    const next = t.status === 'done' ? 'todo' : 'done'
    if (isTauri) {
      setSaveState('saving')
      try {
        await nativeSetTaskStatus(t.id, next)
        setData((d) => ({ ...d, tasks: d.tasks.map((x) => (x.id === t.id ? { ...x, status: next, updatedAt: Date.now() } : x)) }))
        setSaveState('saved')
        void refreshPendingOps()
      } catch {
        setSaveState('error')
      }
      return
    }
    mutate((d) => ({ ...d, tasks: d.tasks.map((x) => (x.id === t.id ? { ...x, status: next, updatedAt: Date.now() } : x)) }))
  }

  async function moveTask(t: Task, status: TaskStatus) {
    if (isTauri) {
      setSaveState('saving')
      try {
        await nativeSetTaskStatus(t.id, status)
        setData((d) => ({ ...d, tasks: d.tasks.map((x) => (x.id === t.id ? { ...x, status } : x)) }))
        setSaveState('saved')
        void refreshPendingOps()
      } catch {
        setSaveState('error')
      }
      return
    }
    mutate((d) => ({ ...d, tasks: d.tasks.map((x) => (x.id === t.id ? { ...x, status } : x)) }))
  }

  async function addEventNative(date: string, title: string) {
    if (isTauri && workspaceRef.current) {
      setSaveState('saving')
      try {
        const id = await nativeCreateEvent(workspaceRef.current, title, date)
        setData((d) => ({ ...d, events: [...d.events, { id, title, date, allDay: true, createdAt: Date.now() }] }))
        setSaveState('saved')
        void refreshPendingOps()
      } catch {
        setSaveState('error')
      }
      return
    }
    mutate((d) => ({ ...d, events: [...d.events, { id: uid(), title, date, allDay: true, createdAt: Date.now() }] }))
  }

  async function deletePageNative(page: Page) {
    if (isTauri) {
      setSaveState('saving')
      try {
        await nativeDeletePage(page.id)
        setData((d) => ({ ...d, pages: d.pages.filter((p) => p.id !== page.id) }))
        setPageId(null)
        setSaveState('saved')
        void refreshPendingOps()
      } catch {
        setSaveState('error')
      }
      return
    }
    mutate((d) => ({ ...d, pages: d.pages.filter((p) => p.id !== page.id) }))
    setPageId(null)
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
