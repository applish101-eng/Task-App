// Native data adapter — used ONLY when running inside Tauri.
// Every function is a typed invoke() to a Rust command backed by SQLite.
// The browser adapter (store.ts localStorage) is a separate module and is
// never touched in native mode; App.tsx branches on `isTauri` once at
// startup and keeps the two paths apart.
import { invoke } from '@tauri-apps/api/core'
import type { Block, CalEvent, Page, Task } from './store'

export interface BootstrapInfo {
  version: string
  device_id: string
  workspace_id: string
  schema_version: number
  storage: string
  db_path: string
  pending_ops: number
}

interface PageRow { id: string; parent_id: string | null; title: string }
interface TaskRow { id: string; title: string; status: string; priority: string; due_date: string | null; created_at: number; updated_at: number }
interface EventRow { id: string; title: string; date: string; all_day: boolean }
interface BlockRow { id: string; type: string; content_json: string; sort_key: string }

export const nativeBootstrap = () => invoke<BootstrapInfo>('bootstrap')
export const nativeListPages = (workspaceId: string) => invoke<PageRow[]>('list_pages', { workspaceId })
export const nativeCreatePage = (workspaceId: string, parentId: string | null, title: string) =>
  invoke<string>('create_page', { workspaceId, parentId, title })
export const nativeUpdatePageTitle = (pageId: string, title: string) =>
  invoke<void>('update_page_title', { pageId, title })
export const nativeDeletePage = (pageId: string) => invoke<void>('delete_page', { pageId })
export const nativeListTasks = (workspaceId: string) => invoke<TaskRow[]>('list_tasks', { workspaceId })
export const nativeCreateTask = (workspaceId: string, title: string) => invoke<string>('create_task', { workspaceId, title })
export const nativeSetTaskStatus = (taskId: string, status: string) => invoke<void>('set_task_status', { taskId, status })
export const nativeListEvents = (workspaceId: string) => invoke<EventRow[]>('list_events', { workspaceId })
export const nativeCreateEvent = (workspaceId: string, title: string, date: string) =>
  invoke<string>('create_event', { workspaceId, title, date })
export const nativeSearch = (query: string) => invoke<Array<[string, string, string]>>('search_native', { query })
export const nativeBackup = () => invoke<{ path: string; verified: boolean }>('backup_now')
export const nativePendingOps = async () => (await nativeBootstrap()).pending_ops

// ---- Block mapping -------------------------------------------------------
// Blocks ARE ProseMirror nodes (see store.ts): the row's content_json is the
// node's JSON verbatim, so this mapping is a passthrough — no translation
// layer between the editor and SQLite.

export function blockToRow(b: Block, index: number): BlockRow {
  return {
    id: b.id,
    type: b.type,
    content_json: b.contentJson,
    sort_key: `a${String(index).padStart(5, '0')}`,
  }
}

export function rowToBlock(r: BlockRow): Block {
  return { id: r.id, type: r.type, contentJson: r.content_json }
}

export const nativeGetBlocks = async (pageId: string): Promise<Block[]> => {
  const rows = await invoke<BlockRow[]>('get_page_blocks', { pageId })
  return rows.map(rowToBlock)
}

export const nativeSaveBlocks = (pageId: string, blocks: Block[]) =>
  invoke<void>('save_page_blocks', { pageId, blocks: blocks.map(blockToRow) })

// ---- Row mapping ----------------------------------------------------------

export const rowToPage = (r: PageRow): Page => ({
  id: r.id, parentId: r.parent_id, title: r.title, favorite: false,
  blocks: [], createdAt: 0, updatedAt: 0,
})

export const rowToTask = (r: TaskRow): Task => ({
  id: r.id, title: r.title,
  status: (r.status === 'inbox' || r.status === 'todo' || r.status === 'in_progress' || r.status === 'done' ? r.status : 'todo') as Task['status'],
  priority: (['none', 'low', 'medium', 'high', 'urgent'].includes(r.priority) ? r.priority : 'none') as Task['priority'],
  dueDate: r.due_date, project: null, createdAt: r.created_at, updatedAt: r.updated_at,
})

export const rowToEvent = (r: EventRow): CalEvent => ({
  id: r.id, title: r.title, date: r.date, allDay: r.all_day, createdAt: 0,
})
