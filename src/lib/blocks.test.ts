import { describe, it, expect } from 'vitest'
import { blocksToDoc, docToBlocks, blockText } from './blocks'
import { emptyBlock, type Block } from './store'

let counter = 0
const mint = () => `minted-${++counter}`

describe('block <-> TipTap doc mapping', () => {
  it('round-trips Nepali and English text with stable ids', () => {
    const blocks: Block[] = [
      { id: 'h1', type: 'heading', contentJson: JSON.stringify({ type: 'heading', attrs: { id: 'h1', level: 1 }, content: [{ type: 'text', text: 'नेपालको नोट' }] }) },
      { id: 'p1', type: 'paragraph', contentJson: JSON.stringify({ type: 'paragraph', attrs: { id: 'p1' }, content: [{ type: 'text', text: 'Mixed English र नेपाली text.' }] }) },
    ]
    const doc = blocksToDoc(blocks)
    expect(doc.content).toHaveLength(2)
    const back = docToBlocks(doc, mint)
    expect(back.map((b) => b.id)).toEqual(['h1', 'p1'])
    expect(blockText(back[0])).toBe('नेपालको नोट')
    expect(blockText(back[1])).toBe('Mixed English र नेपाली text.')
  })

  it('empty page becomes a single empty paragraph', () => {
    const doc = blocksToDoc([])
    expect(doc.content).toHaveLength(1)
    expect(doc.content[0].type).toBe('paragraph')
  })

  it('emptyBlock produces a valid paragraph node with matching id', () => {
    const b = emptyBlock()
    const node = JSON.parse(b.contentJson)
    expect(node.type).toBe('paragraph')
    expect(node.attrs.id).toBe(b.id)
  })

  it('a node missing an id is minted one, never left id-less', () => {
    const blocks = docToBlocks({ type: 'doc', content: [{ type: 'paragraph', content: [{ type: 'text', text: 'x' }] }] }, mint)
    expect(blocks[0].id).toMatch(/^minted-/)
    expect(JSON.parse(blocks[0].contentJson).attrs.id).toBe(blocks[0].id)
  })
})
