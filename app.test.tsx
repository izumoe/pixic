/**
 * Drives the pixic pixel editor through the GPU test renderer.
 *
 * Uses `createTestRoot` + `connectTest` for real GPUI layout, hit testing,
 * `setImagePixels` BGRA viewport painting, pointer drags, and keyboard shortcuts.
 *
 *   bun run test
 */

import { existsSync, mkdtempSync, readFileSync, rmSync } from 'node:fs'
import { tmpdir } from 'node:os'
import path from 'node:path'
import { afterEach, describe, expect, it } from 'bun:test'
import { connectTest } from '@gpuix/solid/automation'
import { createTestRoot, hasNativeTestRenderer } from '@gpuix/solid/testing'

import { PixicApp, createEditorController } from './app'
import { startMcpIpcServer, tryConnectIpcExecutor } from './src/mcp/ipc'

const describeNative = hasNativeTestRenderer ? describe : describe.skip

const tempDirs: string[] = []

afterEach(() => {
  while (tempDirs.length > 0) {
    const dir = tempDirs.pop()!
    rmSync(dir, { recursive: true, force: true })
  }
})

function canvasPixelCenter(
  ctrl: ReturnType<typeof createEditorController>,
  cx: number,
  cy: number,
) {
  const b = ctrl.viewportBounds()
  const z = ctrl.zoom()
  return {
    x: b.x + ctrl.panX() + (cx + 0.5) * z,
    y: b.y + ctrl.panY() + (cy + 0.5) * z,
  }
}

describeNative('pixic editor shell', () => {
  it('renders tabs, tools, palette, layers, and paints the BGRA viewport', async () => {
    const controller = createEditorController()
    const { render, renderer, unmount } = createTestRoot({ width: 1120, height: 740 })
    render(() => <PixicApp controller={controller} />)
    const app = await connectTest(renderer)

    await app.getByTestId('viewport').waitFor()
    const painted = renderer.getPaintedText()
    expect(painted).toContain('pixic')
    expect(painted).toContain('sprite-1')
    expect(painted).toContain('16x16')
    expect(painted).toContain('Layer 1')
    expect(painted).toContain('1/1')

    expect(controller.viewportBounds().width).toBeGreaterThan(200)
    expect(controller.viewportBounds().height).toBeGreaterThan(200)

    await app.close()
    unmount()
  })

  it('draws a brush stroke via drag, collapses it into one undo step, and supports redo/eraser/fill/eyedropper', async () => {
    const controller = createEditorController()
    const { render, renderer, unmount } = createTestRoot({ width: 1120, height: 740 })
    render(() => <PixicApp controller={controller} />)
    const app = await connectTest(renderer)

    await app.getByTestId('viewport').waitFor()

    // Pick palette index 14 (cyan) from swatch grid.
    await app.getByTestId('swatch-14').click()
    expect(controller.activeColor()).toBe(14)

    // Drag across pixels (2,3) -> (5,3) to draw a horizontal line in one batch.
    const start = canvasPixelCenter(controller, 2, 3)
    const end = canvasPixelCenter(controller, 5, 3)
    await app.mouse.drag(start, end, { steps: 4 })

    const docId = controller.activeDoc()!.doc_id
    expect(controller.engine.pickColor(docId, 0, 2, 3)).toBe(14)
    expect(controller.engine.pickColor(docId, 0, 4, 3)).toBe(14)
    expect(controller.engine.pickColor(docId, 0, 5, 3)).toBe(14)
    expect(renderer.getPaintedText()).toContain('sprite-1*')

    // Single undo reverts the entire stroke.
    await app.getByTestId('pixic-root').press('cmd-z')
    expect(controller.engine.pickColor(docId, 0, 2, 3)).toBe(0)
    expect(controller.engine.pickColor(docId, 0, 5, 3)).toBe(0)

    // Redo restores the stroke.
    await app.getByTestId('redo-btn').click()
    expect(controller.engine.pickColor(docId, 0, 2, 3)).toBe(14)
    expect(controller.engine.pickColor(docId, 0, 5, 3)).toBe(14)

    // Eraser clears a painted pixel.
    await app.getByTestId('tool-eraser').click()
    expect(controller.tool()).toBe('eraser')
    await app.mouse.click(canvasPixelCenter(controller, 3, 3))
    expect(controller.engine.pickColor(docId, 0, 3, 3)).toBe(0)

    // Eyedropper picks color 14 from (2,3) after switching active color away.
    await app.getByTestId('swatch-7').click()
    expect(controller.activeColor()).toBe(7)
    await app.getByTestId('tool-eyedropper').click()
    await app.mouse.click(canvasPixelCenter(controller, 2, 3))
    expect(controller.activeColor()).toBe(14)
    expect(controller.tool()).toBe('brush')

    // Fill bucket fills background region at (0,0) with swatch 9.
    await app.getByTestId('swatch-9').click()
    await app.getByTestId('tool-fill').click()
    await app.mouse.click(canvasPixelCenter(controller, 0, 0))
    expect(controller.engine.pickColor(docId, 0, 0, 0)).toBe(9)
    expect(controller.engine.pickColor(docId, 0, 2, 3)).toBe(14)

    await app.close()
    unmount()
  })

  it('manages document tabs, layers, frames, and zoom controls', async () => {
    const controller = createEditorController()
    const { render, renderer, unmount } = createTestRoot({ width: 1120, height: 740 })
    render(() => <PixicApp controller={controller} />)
    const app = await connectTest(renderer)

    await app.getByTestId('viewport').waitFor()

    // Create a second document tab and switch back & forth.
    await app.getByTestId('new-doc').click()
    expect(controller.docs().length).toBe(2)
    expect(renderer.getPaintedText()).toContain('sprite-2')

    await app.getByTestId('tab-1').click()
    expect(controller.activeDoc()?.doc_id).toBe(1)

    await app.getByTestId('close-tab-2').click()
    expect(controller.docs().length).toBe(1)

    // Add a layer, toggle visibility and lock.
    await app.getByTestId('add-layer').click()
    expect(controller.activeDoc()?.layers.length).toBe(2)
    expect(renderer.getPaintedText()).toContain('Layer 2')

    await app.getByTestId('layer-vis-2').click()
    expect(controller.activeDoc()?.layers.find((l) => l.id === 2)?.visible).toBe(false)

    await app.getByTestId('layer-lock-2').click()
    expect(controller.activeDoc()?.layers.find((l) => l.id === 2)?.locked).toBe(true)

    // Add a frame and navigate.
    await app.getByTestId('add-frame').click()
    expect(controller.activeDoc()?.frames.length).toBe(2)
    expect(controller.activeDoc()?.active_frame).toBe(1)
    expect(renderer.getPaintedText()).toContain('2/2')

    await app.getByTestId('frame-prev').click()
    expect(controller.activeDoc()?.active_frame).toBe(0)

    // Zoom in and out.
    const z0 = controller.zoom()
    await app.getByTestId('zoom-in').click()
    expect(controller.zoom()).toBeGreaterThan(z0)
    await app.getByTestId('zoom-fit').click()
    expect(controller.zoom()).toBe(z0)

    await app.close()
    unmount()
  })

  it('syncs live GUI canvas when an MCP client edits over the Unix socket', async () => {
    const dir = mkdtempSync(path.join(tmpdir(), 'pixic-gui-ipc-'))
    tempDirs.push(dir)
    const sockPath = path.join(dir, 'live.sock')

    const controller = createEditorController()
    const ipc = await startMcpIpcServer(
      (name, args) => controller.handleMcpToolCall(name, args),
      sockPath,
    )

    const { render, renderer, unmount } = createTestRoot({ width: 1120, height: 740 })
    render(() => <PixicApp controller={controller} />)
    const app = await connectTest(renderer)

    try {
      await app.getByTestId('viewport').waitFor()
      const revBefore = controller.revision()

      const client = await tryConnectIpcExecutor(sockPath)
      expect(client).not.toBeNull()

      await client!.executor('sprite_draw_ascii', {
        x: 6,
        y: 6,
        legend: { '.': 0, x: 15 },
        rows: ['xx', 'xx'],
      })
      client!.close()

      expect(controller.revision()).toBeGreaterThan(revBefore)
      expect(controller.engine.pickColor(1, 0, 6, 6)).toBe(15)
      expect(renderer.getPaintedText()).toContain('MCP: sprite_draw_ascii')
    } finally {
      await app.close()
      unmount()
      ipc.close()
    }
  })

  it('supports pixel-perfect freehand, shading ink over ColorRamp, and RotSprite rotation', async () => {
    const dir = mkdtempSync(path.join(tmpdir(), 'pixic-m3-tools-'))
    tempDirs.push(dir)

    const controller = createEditorController()
    const { render, renderer, unmount } = createTestRoot({ width: 1120, height: 740 })
    render(() => <PixicApp controller={controller} />)
    const app = await connectTest(renderer)

    await app.getByTestId('viewport').waitFor()
    const docId = controller.activeDoc()!.doc_id

    // Enable pixel-perfect freehand and draw an L-staircase: (1,1) -> (2,1) -> (2,2).
    await app.getByTestId('toggle-pixel-perfect').click()
    expect(controller.pixelPerfect()).toBe(true)
    expect(renderer.getPaintedText()).toContain('PP')

    await app.getByTestId('swatch-7').click()
    const p0 = canvasPixelCenter(controller, 1, 1)
    const p1 = canvasPixelCenter(controller, 2, 1)
    const p2 = canvasPixelCenter(controller, 2, 2)
    await app.mouse.down(p0)
    await app.mouse.move(p1, { pressedButton: 0 })
    await app.mouse.move(p2, { pressedButton: 0 })
    await app.mouse.up(p2)

    expect(controller.engine.pickColor(docId, 0, 1, 1)).toBe(7)
    expect(controller.engine.pickColor(docId, 0, 2, 1)).toBe(0)
    expect(controller.engine.pickColor(docId, 0, 2, 2)).toBe(7)

    // Enable shading ink + select warm ramp ([2,5,7,10,13,15]) and highlight (7 -> 10).
    await app.getByTestId('toggle-shading-ink').click()
    await app.getByTestId('ramp-warm').click()
    expect(controller.shadingInk()).toBe(true)
    expect(controller.activeRampIndex()).toBe(1)

    await app.mouse.click(p0)
    expect(controller.engine.pickColor(docId, 0, 1, 1)).toBe(10)

    // Flip direction to Dark - and step 10 -> 7.
    await app.getByTestId('shading-direction').click()
    expect(controller.shadingHighlight()).toBe(false)
    await app.mouse.click(p0)
    expect(controller.engine.pickColor(docId, 0, 1, 1)).toBe(7)

    // Draw a 6x2 horizontal bar via MCP and apply RotSprite +15° button.
    controller.handleMcpToolCall('sprite_draw_ops', {
      ops: [{ op: 'rect', x: 5, y: 7, w: 6, h: 2, color: 14, filled: true }],
    })
    await app.getByTestId('rotate-cw').click()
    expect(renderer.getPaintedText()).toContain('RotSprite +15°')

    // Export sprite sheet to temp dir and verify PNG + JSON output.
    const pngPath = path.join(dir, 'out.png')
    const jsonPath = path.join(dir, 'out.json')
    const res = controller.exportSpriteSheet(pngPath, jsonPath)
    expect(res?.width).toBe(16)
    expect(existsSync(pngPath)).toBe(true)
    expect(JSON.parse(readFileSync(jsonPath, 'utf8')).frames.length).toBe(1)

    await app.close()
    unmount()
  })

  it('manages timeline matrix, linked cel badges, loop tags, durations, and onion skin', async () => {
    const controller = createEditorController()
    const { render, renderer, unmount } = createTestRoot({ width: 1120, height: 740 })
    render(() => <PixicApp controller={controller} />)
    const app = await connectTest(renderer)

    await app.getByTestId('viewport').waitFor()
    const docId = controller.activeDoc()!.doc_id

    // Paint a pixel on frame 0 before linking.
    await app.getByTestId('swatch-15').click()
    await app.mouse.click(canvasPixelCenter(controller, 4, 4))
    expect(controller.engine.pickColor(docId, 0, 4, 4)).toBe(15)

    // Insert frame 2, link cel from frame 0 -> frame 1, and confirm linked badge appears.
    await app.getByTestId('add-frame').click()
    expect(controller.activeDoc()?.frames.length).toBe(2)
    await app.getByTestId('link-cel').click()
    await app.getByTestId('cel-linked-1-1').waitFor()
    expect(controller.engine.pickColor(docId, 1, 4, 4)).toBe(15)

    // Mutating linked frame 1 propagates to frame 0.
    await app.getByTestId('swatch-9').click()
    await app.mouse.click(canvasPixelCenter(controller, 5, 5))
    expect(controller.engine.pickColor(docId, 0, 5, 5)).toBe(9)

    // Cycle duration, add loop tag, duplicate & delete frame, toggle onion skin & playback.
    await app.getByTestId('frame-duration').click()
    expect(controller.activeDoc()?.frames[1]?.duration_ms).toBe(150)

    await app.getByTestId('timeline-frame-0').click()
    await app.getByTestId('add-tag').click()
    await app.getByTestId('tag-loop-1').waitFor()
    expect(controller.activeDoc()?.tags[0]).toEqual({
      name: 'loop-1',
      from_frame: 0,
      to_frame: 1,
      direction: 'forward',
    })

    await app.getByTestId('toggle-onion').click()
    expect(controller.onionSkin()).toBe(true)

    await app.getByTestId('dup-frame').click()
    expect(controller.activeDoc()?.frames.length).toBe(3)
    await app.getByTestId('del-frame').click()
    expect(controller.activeDoc()?.frames.length).toBe(2)

    await app.getByTestId('timeline-play').click()
    expect(controller.isPlaying()).toBe(true)
    await app.getByTestId('timeline-play').click()
    expect(controller.isPlaying()).toBe(false)

    await app.close()
    unmount()
  })

  it('toggles X/Y symmetry guides, mirrors brush/pixel-perfect/fill strokes, and undoes as one step', async () => {
    const controller = createEditorController()
    const { render, renderer, unmount } = createTestRoot({ width: 1120, height: 740 })
    render(() => <PixicApp controller={controller} />)
    const app = await connectTest(renderer)

    await app.getByTestId('viewport').waitFor()
    const docId = controller.activeDoc()!.doc_id

    // Enable X symmetry via button and Y symmetry via shortcut key.
    await app.getByTestId('toggle-symmetry-x').click()
    expect(controller.symmetryX()).toBe(true)
    expect(controller.symmetryAxisX()).toBe(8)
    await app.getByTestId('pixic-root').press('y')
    expect(controller.symmetryY()).toBe(true)
    expect(controller.symmetryAxisY()).toBe(8)
    expect(renderer.getPaintedText()).toContain('SYM-X · SYM-Y')

    // Viewport BGRA buffer reflects the cyan symmetry guide lines at canvas center (8,8).
    const frame = controller.renderViewportBgra()!
    const lineX = Math.round(controller.panX() + 8 * controller.zoom())
    const lineY = Math.round(controller.panY() + 8 * controller.zoom())
    const probeY = Math.round(controller.panY()) + 1 // 1 & 7 < 5 -> active dash
    const offV = (probeY * frame.width + lineX) * 4
    expect(frame.buffer[offV]).toBeGreaterThan(frame.buffer[offV + 2])
    const probeX = Math.round(controller.panX()) + 1
    const offH = (lineY * frame.width + probeX) * 4
    expect(frame.buffer[offH]).toBeGreaterThan(frame.buffer[offH + 2])

    // Brush drag from (2,2) -> (3,2) mirrors into all 4 quadrants.
    await app.getByTestId('swatch-14').click()
    await app.mouse.drag(canvasPixelCenter(controller, 2, 2), canvasPixelCenter(controller, 3, 2), {
      steps: 2,
    })
    for (const [x, y] of [
      [2, 2],
      [3, 2],
      [13, 2],
      [12, 2],
      [2, 13],
      [3, 13],
      [13, 13],
      [12, 13],
    ]) {
      expect(controller.engine.pickColor(docId, 0, x, y)).toBe(14)
    }

    // Single undo clears all 4 mirrored quadrants.
    await app.getByTestId('pixic-root').press('cmd-z')
    expect(controller.engine.pickColor(docId, 0, 2, 2)).toBe(0)
    expect(controller.engine.pickColor(docId, 0, 13, 13)).toBe(0)

    // Pixel-perfect freehand mirrors cleanly across X only after toggling Y off.
    await app.getByTestId('toggle-symmetry-y').click()
    expect(controller.symmetryY()).toBe(false)
    await app.getByTestId('toggle-pixel-perfect').click()
    const p0 = canvasPixelCenter(controller, 1, 1)
    const p1 = canvasPixelCenter(controller, 2, 1)
    const p2 = canvasPixelCenter(controller, 2, 2)
    await app.mouse.down(p0)
    await app.mouse.move(p1, { pressedButton: 0 })
    await app.mouse.move(p2, { pressedButton: 0 })
    await app.mouse.up(p2)
    expect(controller.engine.pickColor(docId, 0, 1, 1)).toBe(14)
    expect(controller.engine.pickColor(docId, 0, 2, 1)).toBe(0)
    expect(controller.engine.pickColor(docId, 0, 2, 2)).toBe(14)
    expect(controller.engine.pickColor(docId, 0, 14, 1)).toBe(14)
    expect(controller.engine.pickColor(docId, 0, 13, 1)).toBe(0)
    expect(controller.engine.pickColor(docId, 0, 13, 2)).toBe(14)
    expect(controller.engine.pickColor(docId, 0, 1, 14)).toBe(0)

    await app.close()
    unmount()
  })
})
