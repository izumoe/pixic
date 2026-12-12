/**
 * Drive the pixic editor like Playwright and write a PNG.
 *
 * `launch()` starts `app.tsx` as a child process and speaks the automation
 * protocol over its stdin pipe. Draws a tiny pixel sprite on the live canvas
 * before capturing so the viewport shows real artwork + grid + palette.
 *
 *   bun run screenshot           writes screenshots/pixic.png
 *   bun run screenshot out.png   writes that path instead
 */

import { mkdirSync } from 'node:fs'
import path from 'node:path'

import { launch } from '@gpuix/solid/automation'

const out = process.argv[2] ?? 'screenshots/pixic.png'
mkdirSync(path.dirname(out), { recursive: true })

const app = await launch({
  command: 'bun',
  args: ['app.tsx'],
  env: { GPUIX_BACKGROUND: '1' },
})

await app.getByTestId('viewport').waitFor({ timeoutMs: 60_000 })
await app.clock.pause()

// Select crimson (#7) and draw a small stroke on the canvas center.
await app.getByTestId('swatch-7').click()
const center = await app.getByTestId('viewport').center()
await app.mouse.drag(
  { x: center.x - 40, y: center.y - 20 },
  { x: center.x + 40, y: center.y + 20 },
  { steps: 6 },
)

await app.screenshot({ path: out })
await app.close()

console.log(`[screenshot] wrote ${out}`)
