// TipTap (ProseMirror) block editor — Phase 2.
//
// The editor's document and the stored block model are the same thing:
// every top-level node is one block row in SQLite (stable id from the
// UniqueId extension). Autosave flows through App's existing debounced
// save path (Rust commands in native mode, localStorage in browser dev
// mode); this component only emits changed blocks, it never persists
// directly and never shows its own "saved" state.
import { useEffect, useRef, useState } from 'react'
import { EditorContent, useEditor, type Editor } from '@tiptap/react'
import StarterKit from '@tiptap/starter-kit'
import TaskList from '@tiptap/extension-task-list'
import TaskItem from '@tiptap/extension-task-item'
import Underline from '@tiptap/extension-underline'
import Placeholder from '@tiptap/extension-placeholder'
import UniqueId from '@tiptap/extension-unique-id'
import { Extension } from '@tiptap/core'
import Suggestion, { type SuggestionProps, type SuggestionKeyDownProps } from '@tiptap/suggestion'
import {
  Bold, Code, Heading1, Heading2, Heading3, Italic, List, ListOrdered,
  ListTodo, Minus, Quote, Strikethrough, Underline as UnderlineIcon,
} from 'lucide-react'
import { blocksToDoc, docToBlocks, type PmDoc } from '../lib/blocks'
import { uid, type Page } from '../lib/store'

interface SlashItem {
  title: string
  hint: string
  run: (editor: Editor, range: { from: number; to: number }) => void
}

const SLASH_ITEMS: SlashItem[] = [
  { title: 'Text', hint: 'Plain paragraph', run: (e, r) => e.chain().focus().deleteRange(r).setParagraph().run() },
  { title: 'Heading 1', hint: 'Large heading', run: (e, r) => e.chain().focus().deleteRange(r).setHeading({ level: 1 }).run() },
  { title: 'Heading 2', hint: 'Medium heading', run: (e, r) => e.chain().focus().deleteRange(r).setHeading({ level: 2 }).run() },
  { title: 'Heading 3', hint: 'Small heading', run: (e, r) => e.chain().focus().deleteRange(r).setHeading({ level: 3 }).run() },
  { title: 'Bulleted list', hint: 'Simple list', run: (e, r) => e.chain().focus().deleteRange(r).toggleBulletList().run() },
  { title: 'Numbered list', hint: 'Ordered list', run: (e, r) => e.chain().focus().deleteRange(r).toggleOrderedList().run() },
  { title: 'To-do list', hint: 'Checklist', run: (e, r) => e.chain().focus().deleteRange(r).toggleTaskList().run() },
  { title: 'Quote', hint: 'Block quote', run: (e, r) => e.chain().focus().deleteRange(r).toggleBlockquote().run() },
  { title: 'Code block', hint: 'Monospaced code', run: (e, r) => e.chain().focus().deleteRange(r).toggleCodeBlock().run() },
  { title: 'Divider', hint: 'Horizontal rule', run: (e, r) => e.chain().focus().deleteRange(r).setHorizontalRule().run() },
]

interface SlashState {
  items: SlashItem[]
  selected: number
  command: (item: SlashItem) => void
  rect: DOMRect | null
}

export default function BlockEditor({ page, onChange }: { page: Page; onChange: (p: Page) => void }) {
  const [slash, setSlash] = useState<SlashState | null>(null)
  const slashRef = useRef<SlashState | null>(null)
  slashRef.current = slash
  const lastEmitted = useRef<string>('')
  const pageRef = useRef(page)
  pageRef.current = page
  const emitTimer = useRef<number | undefined>(undefined)

  const editor = useEditor({
    extensions: [
      StarterKit.configure({ heading: { levels: [1, 2, 3] } }),
      TaskList,
      TaskItem.configure({ nested: true }),
      Underline,
      Placeholder.configure({ placeholder: 'Type / for blocks, or just start writing…' }),
      UniqueId.configure({
        types: ['paragraph', 'heading', 'bulletList', 'orderedList', 'taskList', 'blockquote', 'codeBlock', 'horizontalRule'],
        generateID: () => uid(),
      }),
      Extension.create({
        name: 'slashCommands',
        addProseMirrorPlugins() {
          return [
            Suggestion({
              editor: this.editor,
              char: '/',
              startOfLine: false,
              items: ({ query }) =>
                SLASH_ITEMS.filter((i) => i.title.toLowerCase().includes(query.toLowerCase())),
              command: ({ editor: ed, range, props }) => {
                ;(props as SlashItem).run(ed, range)
              },
              render: () => ({
                onStart: (props: SuggestionProps<SlashItem>) => {
                  setSlash({
                    items: props.items,
                    selected: 0,
                    command: (item) => props.command(item),
                    rect: props.clientRect ? props.clientRect() : null,
                  })
                },
                onUpdate: (props: SuggestionProps<SlashItem>) => {
                  setSlash((s) => (s ? { ...s, items: props.items, command: (item: SlashItem) => props.command(item), rect: props.clientRect ? props.clientRect() : s.rect } : s))
                },
                onKeyDown: (props: SuggestionKeyDownProps) => {
                  const s = slashRef.current
                  if (!s) return false
                  if (props.event.key === 'ArrowDown') {
                    setSlash({ ...s, selected: (s.selected + 1) % Math.max(1, s.items.length) })
                    return true
                  }
                  if (props.event.key === 'ArrowUp') {
                    setSlash({ ...s, selected: (s.selected - 1 + s.items.length) % Math.max(1, s.items.length) })
                    return true
                  }
                  if (props.event.key === 'Enter') {
                    const item = s.items[s.selected]
                    if (item) s.command(item)
                    return true
                  }
                  if (props.event.key === 'Escape') {
                    setSlash(null)
                    return true
                  }
                  return false
                },
                onExit: () => setSlash(null),
              }),
            }),
          ]
        },
      }),
    ],
    content: blocksToDoc(page.blocks) as never,
    onUpdate: ({ editor: ed }) => {
      window.clearTimeout(emitTimer.current)
      emitTimer.current = window.setTimeout(() => {
        const doc = ed.getJSON() as PmDoc
        const json = JSON.stringify(doc)
        if (json === lastEmitted.current) return
        lastEmitted.current = json
        onChange({ ...pageRef.current, blocks: docToBlocks(doc, uid) })
      }, 300)
    },
  }, [page.id])

  // Keep the "last emitted" marker in sync when a different page is opened.
  useEffect(() => {
    lastEmitted.current = JSON.stringify(blocksToDoc(page.blocks))
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [page.id])

  if (!editor) return null

  const tb = (active: boolean): React.CSSProperties => ({
    background: active ? 'var(--accent-soft)' : 'transparent',
    border: 'none', borderRadius: 6, padding: '5px 7px', cursor: 'pointer', color: 'var(--text)',
  })

  return (
    <div>
      <div style={{ display: 'flex', gap: 2, flexWrap: 'wrap', borderBottom: '1px solid var(--border)', paddingBottom: 8, marginBottom: 12, position: 'sticky', top: 0, background: 'var(--bg)', zIndex: 5 }}>
        <button style={tb(editor.isActive('bold'))} title="Bold (Ctrl+B)" onClick={() => editor.chain().focus().toggleBold().run()}><Bold size={15} /></button>
        <button style={tb(editor.isActive('italic'))} title="Italic (Ctrl+I)" onClick={() => editor.chain().focus().toggleItalic().run()}><Italic size={15} /></button>
        <button style={tb(editor.isActive('underline'))} title="Underline (Ctrl+U)" onClick={() => editor.chain().focus().toggleUnderline().run()}><UnderlineIcon size={15} /></button>
        <button style={tb(editor.isActive('strike'))} title="Strikethrough" onClick={() => editor.chain().focus().toggleStrike().run()}><Strikethrough size={15} /></button>
        <span style={{ width: 10 }} />
        <button style={tb(editor.isActive('heading', { level: 1 }))} title="Heading 1" onClick={() => editor.chain().focus().toggleHeading({ level: 1 }).run()}><Heading1 size={15} /></button>
        <button style={tb(editor.isActive('heading', { level: 2 }))} title="Heading 2" onClick={() => editor.chain().focus().toggleHeading({ level: 2 }).run()}><Heading2 size={15} /></button>
        <button style={tb(editor.isActive('heading', { level: 3 }))} title="Heading 3" onClick={() => editor.chain().focus().toggleHeading({ level: 3 }).run()}><Heading3 size={15} /></button>
        <span style={{ width: 10 }} />
        <button style={tb(editor.isActive('bulletList'))} title="Bulleted list" onClick={() => editor.chain().focus().toggleBulletList().run()}><List size={15} /></button>
        <button style={tb(editor.isActive('orderedList'))} title="Numbered list" onClick={() => editor.chain().focus().toggleOrderedList().run()}><ListOrdered size={15} /></button>
        <button style={tb(editor.isActive('taskList'))} title="To-do list" onClick={() => editor.chain().focus().toggleTaskList().run()}><ListTodo size={15} /></button>
        <button style={tb(editor.isActive('blockquote'))} title="Quote" onClick={() => editor.chain().focus().toggleBlockquote().run()}><Quote size={15} /></button>
        <button style={tb(editor.isActive('codeBlock'))} title="Code block" onClick={() => editor.chain().focus().toggleCodeBlock().run()}><Code size={15} /></button>
        <button style={tb(false)} title="Divider" onClick={() => editor.chain().focus().setHorizontalRule().run()}><Minus size={15} /></button>
      </div>

      <EditorContent editor={editor} className="sutra-editor" />

      {slash && slash.items.length > 0 && slash.rect && (
        <div className="card" style={{
          position: 'fixed', left: Math.min(slash.rect.left, window.innerWidth - 260),
          top: slash.rect.bottom + 6, zIndex: 60, width: 248, padding: 6,
          boxShadow: '0 10px 30px rgba(0,0,0,0.18)', maxHeight: 320, overflowY: 'auto',
        }}>
          {slash.items.map((item, i) => (
            <button key={item.title} className="nav-item" style={i === slash.selected ? { background: 'var(--accent-soft)' } : undefined}
              onMouseDown={(e) => { e.preventDefault(); slash.command(item) }}>
              <span style={{ fontWeight: 550 }}>{item.title}</span>
              <span style={{ fontSize: 12, color: 'var(--text-secondary)' }}>{item.hint}</span>
            </button>
          ))}
        </div>
      )}
    </div>
  )
}
