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

export interface Block {
  id: string
  type: 'paragraph' | 'heading1' | 'heading2' | 'heading3' | 'todo' | 'bullet' | 'quote' | 'divider'
  text: string
  checked?: boolean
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

export const emptyBlock = (): Block => ({ id: uid(), type: 'paragraph', text: '' })
