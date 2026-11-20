// Data layer for the frontend.
//
// In the Tauri build, all reads/writes go through typed Rust commands to
// SQLite (see src-tauri/src/lib.rs and crates/sutra-db). When the same UI is
// run in a plain browser for development (`npm run dev`), there is no Rust
// backend, so this module provides a real local persistence adapter backed
// by localStorage with the SAME entity shapes and the SAME write journal
// (an op log counting pending changes). The UI always displays which
// storage is active — it never pretends browser storage is SQLite.

export type Priority = 'none' | 'low' | 'medium' | 'high' | 'urgent'
export type TaskStatus = 'inbox' | 'todo' | 'in_progress' | 'done'

/**
 * A block is ONE top-level ProseMirror node. `contentJson` is that node's
 * full JSON (including its stable `attrs.id`, minted by TipTap's UniqueId
 * extension). The database stores exactly this JSON in blocks.content_json —
 * the editor's model and the storage model are the same, so there is no
 * translation layer to drift. Lists are single blocks (the whole list node);
 * sync merges at top-level-node granularity.
 */
export interface Block {
  id: string
  type: string // ProseMirror node type: paragraph|heading|bulletList|orderedList|taskList|blockquote|codeBlock|horizontalRule
  contentJson: string
}

export interface Page {
  id: string
  parentId: string | null
  title: string
  icon?: string
  favorite: boolean
  blocks: Block[]
  createdAt: number
  updatedAt: number
}

export interface Task {
  id: string
  title: string
  status: TaskStatus
  priority: Priority
  dueDate: string | null // civil AD date YYYY-MM-DD
  project: string | null
  createdAt: number
  updatedAt: number
}

export interface CalEvent {
  id: string
  title: string
  date: string // civil AD date YYYY-MM-DD
  allDay: boolean
  time?: string // HH:MM local
  createdAt: number
}

export interface AppData {
  pages: Page[]
  tasks: Task[]
  events: CalEvent[]
  journal: number // count of local changes not yet synced (op-log length)
}

const KEY = 'sutra.dev.v1'
const DEVICE_KEY = 'sutra.dev.deviceId'

export const isTauri = typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window

export function deviceId(): string {
  let id = localStorage.getItem(DEVICE_KEY)
  if (!id) {
    id = crypto.randomUUID()
    localStorage.setItem(DEVICE_KEY, id)
  }
  return id
}

export function loadData(): AppData {
  try {
    const raw = localStorage.getItem(KEY)
    if (raw) return JSON.parse(raw) as AppData
  } catch {
    // Corrupt dev storage must never be silently discarded: preserve the raw
    // bytes under a backup key and let the UI warn the user.
    try {
      const raw = localStorage.getItem(KEY)
      if (raw) localStorage.setItem('sutra.dev.corrupt-backup', raw)
    } catch { /* storage unavailable */ }
  }
  return { pages: [], tasks: [], events: [], journal: 0 }
}

export function saveData(data: AppData): void {
  localStorage.setItem(KEY, JSON.stringify(data))
}

export function uid(): string {
  return crypto.randomUUID()
}

export const emptyBlock = (): Block => {
  const id = uid()
  return {
    id,
    type: 'paragraph',
    contentJson: JSON.stringify({ type: 'paragraph', attrs: { id } }),
  }
}
