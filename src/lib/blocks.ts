// Pure conversions between the stored Block[] model and a TipTap document.
// Kept dependency-light and unit-tested (including Nepali text round-trips).
import type { Block } from './store'

export interface PmNode {
  type: string
  attrs?: Record<string, unknown>
  content?: PmNode[]
  text?: string
  marks?: Array<{ type: string; attrs?: Record<string, unknown> }>
}

export interface PmDoc {
  type: 'doc'
  content: PmNode[]
}

/** Assemble a TipTap document from stored blocks. Invalid JSON degrades to
 *  an empty paragraph with the same id — content is never silently dropped
 *  from storage, only from this render pass, and the raw JSON stays saved. */
export function blocksToDoc(blocks: Block[]): PmDoc {
  const content: PmNode[] = blocks.map((b) => {
    try {
      const node = JSON.parse(b.contentJson) as PmNode
      node.attrs = { ...(node.attrs ?? {}), id: b.id }
      return node
    } catch {
      return { type: 'paragraph', attrs: { id: b.id } }
    }
  })
  if (content.length === 0) {
    content.push({ type: 'paragraph' })
  }
  return { type: 'doc', content }
}

/** Split a TipTap document back into stored blocks. Node order is preserved;
 *  each node's stable id (UniqueId attr) becomes the block id. A node that
 *  somehow lacks an id gets one from `mintId` — ids are never reused. */
export function docToBlocks(doc: PmDoc, mintId: () => string): Block[] {
  return (doc.content ?? []).map((node) => {
    const id = typeof node.attrs?.id === 'string' ? (node.attrs.id as string) : mintId()
    const withId: PmNode = { ...node, attrs: { ...(node.attrs ?? {}), id } }
    return { id, type: node.type, contentJson: JSON.stringify(withId) }
  })
}

/** Plain text of a block, for search and previews. */
export function blockText(block: Block): string {
  try {
    const node = JSON.parse(block.contentJson) as PmNode
    const parts: string[] = []
    const walk = (n: PmNode) => {
      if (typeof n.text === 'string') parts.push(n.text)
      for (const child of n.content ?? []) walk(child)
    }
    walk(node)
    return parts.join(' ')
  } catch {
    return ''
  }
}

export function pageText(blocks: Block[]): string {
  return blocks.map(blockText).join('\n')
}
