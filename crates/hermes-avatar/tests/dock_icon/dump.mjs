import { readFileSync, writeFileSync } from 'node:fs'
import vm from 'node:vm'

const [reference, outDir] = process.argv.slice(2)
const source = readFileSync(reference, 'utf8')
  .replace(/^<script>/, '')
  .replace(/<\/script>\s*$/, '')
  .replace('window.ICON = { sheet }', 'window.ICON = { sheet, draw }')
if (!source.includes('window.ICON = { sheet, draw }')) throw new Error('the export line moved')

const ids = [['i0m', 'edge'], ['i0', 'shape'], ['b1g', 'glow'], ['b1', 'eyes']]
const combos = []
for (const color of ['black', 'blue', 'white'])
  for (const fill of ['halftone', 'solid'])
    for (const [edge, border] of [['plain', false], ['perforated', false], ['perforated', true]])
      combos.push({ color, fill, edge, border })

for (const px of [1024, 64]) {
  const lines = combos.map((combo) => {
    const context = { window: {}, document: {} }
    vm.runInNewContext(source, context)
    let svg = context.window.ICON.draw(combo, px)
    for (const [from, to] of ids) svg = svg.replace(new RegExp(`(id="|url\\(#)${from}\\b`, 'g'), `$1${to}`)
    if (/(id="|url\(#)[ib]\d/.test(svg)) throw new Error('an id was not renamed')
    return `${combo.color} ${combo.fill} ${combo.edge}${combo.border ? ' border' : ''}\t${svg}`
  })
  writeFileSync(`${outDir}/${px}.txt`, `${lines.join('\n')}\n`)
}
