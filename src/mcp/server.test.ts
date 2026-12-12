import { afterEach, describe, expect, it } from 'bun:test'
import { existsSync, mkdtempSync, readFileSync, rmSync } from 'node:fs'
import { tmpdir } from 'node:os'
import path from 'node:path'

import { WorkspaceEngine } from '../../native/index.cjs'
import { startMcpIpcServer, tryConnectIpcExecutor } from './ipc'
import { createAutoExecutor, createLocalExecutor, handleJsonRpcLine } from './server'

const tempDirs: string[] = []

afterEach(() => {
  while (tempDirs.length > 0) {
    const dir = tempDirs.pop()!
    rmSync(dir, { recursive: true, force: true })
  }
})

describe('WorkspaceEngine N-API', () => {
  it('creates docs, collapses batches, and renders BGRA viewport buffers', () => {
    const engine = new WorkspaceEngine()
    const docId = engine.createDoc('sprite', 8, 8)

    engine.beginBatch(docId, 'stroke')
    engine.drawOpsJson(
      docId,
      undefined,
      undefined,
      JSON.stringify([
        { op: 'pixel', x: 1, y: 1, color: 7 },
        { op: 'pixel', x: 2, y: 1, color: 7 },
      ]),
    )
    expect(engine.commitBatch(docId)).toBe(true)

    const bgra = engine.renderViewportBgra(docId, {
      viewportWidth: 16,
      viewportHeight: 16,
      zoom: 2,
      showGrid: false,
      showAgentFocus: false,
    })
    expect(bgra.length).toBe(16 * 16 * 4)

    // Color 7 is crimson Rgb8(208, 70, 72) -> BGRA [72, 70, 208, 255] at screen (2, 2).
    const off = (2 * 16 + 2) * 4
    expect([bgra[off], bgra[off + 1], bgra[off + 2], bgra[off + 3]]).toEqual([72, 70, 208, 255])

    expect(engine.undo(docId)).toBe(true)
    const afterUndo = engine.renderViewportBgra(docId, {
      viewportWidth: 16,
      viewportHeight: 16,
      zoom: 2,
      showGrid: false,
      showAgentFocus: false,
    })
    // Reverts to checkerboard instead of crimson.
    expect([afterUndo[off], afterUndo[off + 1], afterUndo[off + 2]]).not.toEqual([72, 70, 208])
  })
})

describe('MCP JSON-RPC handler', () => {
  it('handles initialize, notifications, tools/list, and tool errors', async () => {
    const exec = createLocalExecutor()

    const initRaw = await handleJsonRpcLine(
      JSON.stringify({ jsonrpc: '2.0', id: 1, method: 'initialize', params: {} }),
      exec,
    )
    const init = JSON.parse(initRaw!)
    expect(init.result.serverInfo.name).toBe('pixic')

    // Notifications produce no output line.
    const notif = await handleJsonRpcLine(
      JSON.stringify({ jsonrpc: '2.0', method: 'notifications/initialized' }),
      exec,
    )
    expect(notif).toBeNull()

    const listRaw = await handleJsonRpcLine(
      JSON.stringify({ jsonrpc: '2.0', id: 2, method: 'tools/list' }),
      exec,
    )
    const list = JSON.parse(listRaw!)
    const names = list.result.tools.map((t: { name: string }) => t.name)
    expect(names).toContain('sprite_inspect')
    expect(names).toContain('sprite_draw_ascii')
    expect(names).toContain('sprite_render_png')

    const errRaw = await handleJsonRpcLine(
      JSON.stringify({
        jsonrpc: '2.0',
        id: 3,
        method: 'tools/call',
        params: { name: 'sprite_inspect', arguments: {} },
      }),
      exec,
    )
    const errRes = JSON.parse(errRaw!)
    expect(errRes.result.isError).toBe(true)
  })
})

describe('MCP stdio process (16x16 character roundtrip)', () => {
  it('creates, draws, outlines, inspects, undoes, saves/reopens, and renders a 16x16 sprite', async () => {
    const dir = mkdtempSync(path.join(tmpdir(), 'pixic-mcp-'))
    tempDirs.push(dir)
    const savePath = path.join(dir, 'hero.pixic.json')

    const requests = [
      { jsonrpc: '2.0', id: 1, method: 'initialize', params: {} },
      { jsonrpc: '2.0', method: 'notifications/initialized' },
      {
        jsonrpc: '2.0',
        id: 2,
        method: 'tools/call',
        params: {
          name: 'workspace_create_doc',
          arguments: { name: 'hero', width: 16, height: 16 },
        },
      },
      {
        jsonrpc: '2.0',
        id: 3,
        method: 'tools/call',
        params: {
          name: 'sprite_draw_ascii',
          arguments: {
            x: 4,
            y: 3,
            legend: { '.': 0, h: 13, e: 1, s: 7, b: 9 },
            rows: [
              '..hhhh..',
              '.hheehh.',
              '.hhhhhh.',
              '..ssss..',
              '.ssssss.',
              '.s.ss.s.',
              '...bb...',
              '..b..b..',
            ],
          },
        },
      },
      {
        jsonrpc: '2.0',
        id: 4,
        method: 'tools/call',
        params: {
          name: 'sprite_fx_outline',
          arguments: { color_index: 16, connectivity: 4 },
        },
      },
      {
        jsonrpc: '2.0',
        id: 5,
        method: 'tools/call',
        params: {
          name: 'sprite_inspect',
          arguments: { rect: { x: 3, y: 2, w: 10, h: 10 } },
        },
      },
      {
        jsonrpc: '2.0',
        id: 6,
        method: 'tools/call',
        params: { name: 'sprite_undo', arguments: {} },
      },
      {
        jsonrpc: '2.0',
        id: 7,
        method: 'tools/call',
        params: { name: 'workspace_save_doc', arguments: { path: savePath } },
      },
      {
        jsonrpc: '2.0',
        id: 8,
        method: 'tools/call',
        params: { name: 'workspace_open_doc', arguments: { path: savePath } },
      },
      {
        jsonrpc: '2.0',
        id: 9,
        method: 'tools/call',
        params: {
          name: 'sprite_render_png',
          arguments: { scale: 4, show_grid: true },
        },
      },
    ]

    const proc = Bun.spawn(['bun', 'src/mcp/server.ts'], {
      stdin: 'pipe',
      stdout: 'pipe',
      stderr: 'pipe',
      env: { ...process.env, PIXIC_IPC_SOCKET: path.join(dir, 'isolated.sock') },
    })

    for (const req of requests) {
      proc.stdin.write(`${JSON.stringify(req)}\n`)
    }
    proc.stdin.end()

    const exitCode = await proc.exited
    const stdoutText = await new Response(proc.stdout).text()
    const stderrText = await new Response(proc.stderr).text()

    expect(stderrText).toBe('')
    expect(exitCode).toBe(0)

    const responses = stdoutText
      .trim()
      .split('\n')
      .map((line) => JSON.parse(line))

    // 9 requests with ids (notification #2 produces no response).
    expect(responses.length).toBe(9)

    const inspectPayload = JSON.parse(responses[4].result.content[0].text)
    expect(inspectPayload.mode).toBe('ascii')
    expect(inspectPayload.rows.length).toBe(10)
    // Outline color 16 must appear in legend before undo.
    expect(Object.values(inspectPayload.legend)).toContain(16)

    const undoPayload = JSON.parse(responses[5].result.content[0].text)
    expect(undoPayload.undone).toBe(true)

    const reopenPayload = JSON.parse(responses[7].result.content[0].text)
    expect(reopenPayload.width).toBe(16)
    expect(reopenPayload.height).toBe(16)

    const pngResult = responses[8].result
    expect(pngResult.content[0].type).toBe('image')
    expect(pngResult.content[0].mimeType).toBe('image/png')
    const pngBytes = Buffer.from(pngResult.content[0].data, 'base64')
    expect(pngBytes.subarray(0, 8)).toEqual(Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]))
    const pngMeta = JSON.parse(pngResult.content[1].text)
    expect(pngMeta.width).toBe(64)
    expect(pngMeta.height).toBe(64)
  })
})

describe('MCP Unix socket IPC bridge', () => {
  it('forwards stdio MCP calls to a live IPC host workspace', async () => {
    const dir = mkdtempSync(path.join(tmpdir(), 'pixic-ipc-'))
    tempDirs.push(dir)
    const sockPath = path.join(dir, 'gui.sock')

    const hostEngine = new WorkspaceEngine()
    const docId = hostEngine.createDoc('live-sprite', 8, 8)
    let toolCalls = 0
    const ipcServer = await startMcpIpcServer((name, args) => {
      toolCalls += 1
      return JSON.parse(hostEngine.callMcpTool(name, JSON.stringify(args ?? {})))
    }, sockPath)

    try {
      // Direct client check.
      const direct = await tryConnectIpcExecutor(sockPath)
      expect(direct).not.toBeNull()
      const info = (await direct!.executor('sprite_get_info', {})) as { doc_id: number; width: number }
      expect(info.doc_id).toBe(docId)
      expect(info.width).toBe(8)
      direct!.close()

      // Spawned `--mcp` stdio process auto-attaches via PIXIC_IPC_SOCKET.
      const proc = Bun.spawn(['bun', 'src/mcp/server.ts'], {
        stdin: 'pipe',
        stdout: 'pipe',
        stderr: 'pipe',
        env: { ...process.env, PIXIC_IPC_SOCKET: sockPath },
      })

      const reqs = [
        { jsonrpc: '2.0', id: 1, method: 'initialize', params: {} },
        {
          jsonrpc: '2.0',
          id: 2,
          method: 'tools/call',
          params: {
            name: 'sprite_draw_ops',
            arguments: { ops: [{ op: 'pixel', x: 3, y: 4, color: 9 }] },
          },
        },
      ]
      for (const req of reqs) {
        proc.stdin.write(`${JSON.stringify(req)}\n`)
      }
      proc.stdin.end()

      const exitCode = await proc.exited
      const stderrText = await new Response(proc.stderr).text()
      expect(exitCode).toBe(0)
      expect(stderrText).toBe('')
      expect(toolCalls).toBe(2)

      // Host engine state now reflects the pixel drawn over MCP IPC.
      expect(hostEngine.pickColor(docId, 0, 3, 4)).toBe(9)
    } finally {
      ipcServer.close()
    }
  })

  it('supports .ase save/open, sprite_fx_rotate, shade op, and sprite_export_sheet', () => {
    const dir = mkdtempSync(path.join(tmpdir(), 'pixic-m3-mcp-'))
    tempDirs.push(dir)
    const asePath = path.join(dir, 'hero.ase')
    const pngPath = path.join(dir, 'sheet.png')
    const jsonPath = path.join(dir, 'sheet.json')

    const exec = createLocalExecutor()
    exec('workspace_create_doc', { name: 'hero', width: 16, height: 16 })
    exec('sprite_draw_ops', {
      ops: [
        { op: 'rect', x: 4, y: 6, w: 8, h: 4, color: 7, filled: true },
        { op: 'shade', x: 8, y: 8, ramp_index: 1, highlight: true },
      ],
    })
    const info1 = exec('sprite_get_info', {}) as { doc_id: number }
    expect(info1.doc_id).toBe(1)

    // Add frame + link cel + tag + rotate frame 0.
    exec('sprite_manage_anim', { action: 'insert_frame', duration_ms: 150 })
    exec('sprite_manage_anim', { action: 'link_cel', layer_id: 1, source_frame: 0, target_frame: 1 })
    exec('sprite_manage_anim', { action: 'add_tag', name: 'idle', from_frame: 0, to_frame: 1, direction: 'ping_pong' })
    const rot = exec('sprite_fx_rotate', { frame: 0, angle_deg: 45 }) as { rect: { w: number } | null }
    expect(rot.rect).not.toBeNull()

    // Save & reopen .ase binary.
    exec('workspace_save_doc', { path: asePath })
    expect(existsSync(asePath)).toBe(true)
    const aseHead = readFileSync(asePath).subarray(4, 6)
    expect(aseHead).toEqual(Buffer.from([0xe0, 0xa5]))

    // Reopening the same path focuses the existing tab instead of creating a duplicate.
    const focused = exec('workspace_open_doc', { path: asePath }) as { doc_id: number }
    expect(focused.doc_id).toBe(info1.doc_id)
    expect((exec('workspace_list_docs', {}) as { docs: unknown[] }).docs.length).toBe(1)

    // Reopen .ase binary in a fresh workspace to verify disk deserialization.
    const freshExec = createLocalExecutor()
    const reopened = freshExec('workspace_open_doc', { path: asePath }) as {
      doc_id: number
      frames: Array<{ duration_ms: number }>
      tags: Array<{ name: string; from_frame: number; to_frame: number; direction: string }>
      layers: Array<{ cels: Record<string, number> }>
    }
    expect(reopened.frames.length).toBe(2)
    expect(reopened.frames[1].duration_ms).toBe(150)
    expect(reopened.tags[0]).toEqual({ name: 'idle', from_frame: 0, to_frame: 1, direction: 'ping_pong' })
    expect(reopened.layers[0].cels['0']).toBe(reopened.layers[0].cels['1'])

    // Export sprite sheet PNG + JSON metadata.
    const sheet = freshExec('sprite_export_sheet', {
      doc_id: reopened.doc_id,
      png_path: pngPath,
      json_path: jsonPath,
      columns: 2,
      padding: 2,
      scale: 2,
    }) as { width: number; height: number }
    expect(sheet.width).toBe(66)
    expect(sheet.height).toBe(32)
    expect(readFileSync(pngPath).subarray(0, 8)).toEqual(
      Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]),
    )
    const meta = JSON.parse(readFileSync(jsonPath, 'utf8'))
    expect(meta.frames.length).toBe(2)
    expect(meta.meta.frameTags[0].name).toBe('idle')
  })

  it('handles large (>8KB) request and response payloads over the Unix socket IPC bridge', async () => {
    const dir = mkdtempSync(path.join(tmpdir(), 'pixic-ipc-large-'))
    tempDirs.push(dir)
    const sockPath = path.join(dir, 'large.sock')

    const hostEngine = new WorkspaceEngine()
    hostEngine.createDoc('large-canvas', 128, 96)
    const ipcServer = await startMcpIpcServer((name, args) => {
      return JSON.parse(hostEngine.callMcpTool(name, JSON.stringify(args ?? {})))
    }, sockPath)

    const direct = await tryConnectIpcExecutor(sockPath)
    expect(direct).not.toBeNull()

    try {
      const rows = Array.from({ length: 96 }, (_v, y) =>
        Array.from({ length: 128 }, (_w, x) => ((x + y) % 2 === 0 ? 'a' : 'b')).join(''),
      )
      const drawRes = (await direct!.executor('sprite_draw_ascii', {
        x: 0,
        y: 0,
        legend: { a: 9, b: 14 },
        rows,
      })) as { rect: { x: number; y: number; w: number; h: number } }
      expect(drawRes.rect).toEqual({ x: 0, y: 0, w: 128, h: 96 })

      const pngRes = (await direct!.executor('sprite_render_png', {
        frame: 0,
        scale: 4,
        show_grid: true,
      })) as { width: number; height: number; base64: string }
      expect(pngRes.width).toBe(512)
      expect(pngRes.height).toBe(384)
      expect(pngRes.base64.length).toBeGreaterThan(12000)
    } finally {
      direct!.close()
      ipcServer.close()
    }
  })

  it('auto-attaches lazily when empty, reconnects on GUI restart, and moves local docs with workspace_attach_gui', async () => {
    const dir = mkdtempSync(path.join(tmpdir(), 'pixic-auto-attach-'))
    tempDirs.push(dir)
    const sockPath = path.join(dir, 'auto.sock')

    // 1. Empty local auto-executor probes lazily and attaches once GUI socket appears.
    const emptyAuto = await createAutoExecutor(sockPath)
    expect(emptyAuto.mode).toBe('local')

    const gui1 = new WorkspaceEngine()
    gui1.createDoc('gui-initial', 8, 8)
    let ipcServer = await startMcpIpcServer((name, args) => {
      return JSON.parse(gui1.callMcpTool(name, JSON.stringify(args ?? {})))
    }, sockPath)

    try {
      const listed = (await emptyAuto.execute('workspace_list_docs', {})) as {
        docs: Array<{ name: string }>
      }
      expect(listed.docs.map((d) => d.name)).toEqual(['gui-initial'])

      // 2. When GUI closes, calls error cleanly instead of silently reverting to an empty local engine,
      // and reconnect automatically when a new GUI socket starts.
      ipcServer.close()
      await expect(emptyAuto.execute('workspace_list_docs', {})).rejects.toThrow(/Disconnected/)

      const gui2 = new WorkspaceEngine()
      gui2.createDoc('gui-restarted', 8, 8)
      ipcServer = await startMcpIpcServer((name, args) => {
        return JSON.parse(gui2.callMcpTool(name, JSON.stringify(args ?? {})))
      }, sockPath)

      const relisted = (await emptyAuto.execute('workspace_list_docs', {})) as {
        docs: Array<{ name: string }>
      }
      expect(relisted.docs.map((d) => d.name)).toEqual(['gui-restarted'])
    } finally {
      emptyAuto.close()
      ipcServer.close()
    }

    // 3. Auto-executor with existing local docs stays local until workspace_attach_gui moves them.
    const sockPath2 = path.join(dir, 'promote.sock')
    const localAuto = await createAutoExecutor(sockPath2)
    expect(localAuto.mode).toBe('local')

    const cat = (await localAuto.execute('workspace_create_doc', {
      name: 'cat',
      width: 4,
      height: 4,
    })) as { doc_id: number }
    await localAuto.execute('sprite_draw_ops', {
      doc_id: cat.doc_id,
      ops: [{ op: 'pixel', x: 2, y: 1, color: 10 }],
    })
    const slime = (await localAuto.execute('workspace_create_doc', {
      name: 'slime',
      width: 4,
      height: 4,
    })) as { doc_id: number }
    // Focus cat while slime is also open.
    await localAuto.execute('workspace_select_doc', { doc_id: cat.doc_id })

    const gui3 = new WorkspaceEngine()
    gui3.createDoc('Untitled', 16, 16)
    const ipcServer3 = await startMcpIpcServer((name, args) => {
      return JSON.parse(gui3.callMcpTool(name, JSON.stringify(args ?? {})))
    }, sockPath2)

    try {
      // Normal tool calls do not silently abandon local docs.
      const stillLocal = (await localAuto.execute('workspace_list_docs', {})) as {
        docs: Array<{ name: string }>
      }
      expect(stillLocal.docs.map((d) => d.name)).toEqual(['cat', 'slime'])

      // Refuses attach without moving when local docs exist and move_local_docs is false.
      await expect(
        localAuto.execute('workspace_attach_gui', { move_local_docs: false }),
      ).rejects.toThrow(/Local headless documents are open/)

      // Move local docs into the GUI and switch session to IPC mode.
      const attached = (await localAuto.execute('workspace_attach_gui', {})) as {
        mode: string
        attached: boolean
        moved_docs: Array<{ local_doc_id: number; gui_doc_id: number; name: string }>
        active_doc_id: number | null
        docs: Array<{ doc_id: number; name: string; focused: boolean }>
      }
      expect(attached.mode).toBe('ipc')
      expect(attached.attached).toBe(true)
      expect(attached.moved_docs).toEqual([
        { local_doc_id: cat.doc_id, gui_doc_id: 2, name: 'cat' },
        { local_doc_id: slime.doc_id, gui_doc_id: 3, name: 'slime' },
      ])
      expect(attached.active_doc_id).toBe(2)
      expect(attached.docs.map((d) => d.name)).toEqual(['Untitled', 'cat', 'slime'])

      // Pixels survived transfer into the live GUI workspace.
      const inspected = (await localAuto.execute('sprite_inspect', {
        doc_id: 2,
      })) as { rows: string[]; legend: Record<string, number> }
      const sym = Object.entries(inspected.legend).find(([, idx]) => idx === 10)?.[0]
      expect(sym).toBeDefined()
      expect(inspected.rows[1]?.[2]).toBe(sym!)

      // Calling workspace_attach_gui again is idempotent.
      const second = (await localAuto.execute('workspace_attach_gui', {})) as {
        moved_docs: unknown[]
      }
      expect(second.moved_docs).toEqual([])
    } finally {
      localAuto.close()
      ipcServer3.close()
    }
  })
})
