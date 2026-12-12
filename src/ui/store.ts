import { createSignal } from 'solid-js'
import type { KeyEvent } from '@gpuix/solid'

import { WorkspaceEngine } from '../../native/index.cjs'
import type { ToolId } from './tokens'

export interface DocSummary {
  doc_id: number
  name: string
  file_path: string | null
  dirty: boolean
  width: number
  height: number
  active_layer_id: number
  active_frame: number
  frame_count: number
  revision: number
  focused: boolean
}

export interface LayerInfo {
  id: number
  name: string
  visible: boolean
  locked: boolean
  opacity: number
  blend_mode: string
  cels: Record<string, number>
}

export interface DocInfo {
  doc_id: number
  name: string
  file_path: string | null
  dirty: boolean
  width: number
  height: number
  active_layer_id: number
  active_frame: number
  revision: number
  can_undo: boolean
  can_redo: boolean
  palette: Record<string, string>
  ramps: Array<{ name: string; indices: number[] }>
  layers: LayerInfo[]
  frames: Array<{ duration_ms: number }>
  tags: Array<{ name: string; from_frame: number; to_frame: number; direction: string }>
}

export interface ViewportBounds {
  x: number
  y: number
  width: number
  height: number
}

export interface CreateEditorOptions {
  engine?: WorkspaceEngine
  initialDoc?: boolean
}

export function createEditorController(options: CreateEditorOptions = {}) {
  const engine = options.engine ?? new WorkspaceEngine()

  const initialList = JSON.parse(engine.listDocsJson()) as DocSummary[]
  if (options.initialDoc !== false && initialList.length === 0) {
    engine.createDoc('sprite-1', 16, 16)
  }

  const [docs, setDocs] = createSignal<DocSummary[]>([])
  const [activeDoc, setActiveDoc] = createSignal<DocInfo | null>(null)
  const [tool, setTool] = createSignal<ToolId>('brush')
  const [activeColor, setActiveColor] = createSignal<number>(7)
  const [zoom, setZoom] = createSignal<number>(20)
  const [panX, setPanX] = createSignal<number>(120)
  const [panY, setPanY] = createSignal<number>(120)
  const [showGrid, setShowGrid] = createSignal<boolean>(true)
  const [showAgentFocus, setShowAgentFocus] = createSignal<boolean>(true)
  const [onionSkin, setOnionSkin] = createSignal<boolean>(false)
  const [pixelPerfect, setPixelPerfect] = createSignal<boolean>(false)
  const [shadingInk, setShadingInk] = createSignal<boolean>(false)
  const [shadingHighlight, setShadingHighlight] = createSignal<boolean>(true)
  const [symmetryX, setSymmetryX] = createSignal<boolean>(false)
  const [symmetryY, setSymmetryY] = createSignal<boolean>(false)
  const [activeRampIndex, setActiveRampIndex] = createSignal<number | null>(null)
  const [isPlaying, setIsPlaying] = createSignal<boolean>(false)
  const [activeTagName, setActiveTagName] = createSignal<string | null>(null)
  const [viewportBounds, setViewportBounds] = createSignal<ViewportBounds>({
    x: 0,
    y: 0,
    width: 560,
    height: 520,
  })
  const [cursorPixel, setCursorPixel] = createSignal<{ x: number; y: number } | null>(null)
  const [statusMessage, setStatusMessage] = createSignal<string>('Ready')
  const [revision, setRevision] = createSignal<number>(0)

  let hasFittedInitial = false
  let nextUntitledNum = 2
  let isDrawing = false
  let isPanning = false
  let spaceHeld = false
  let lastStrokePt: { x: number; y: number } | null = null
  let strokePoints: Array<{ x: number; y: number }> = []
  let strokeUsesPath = false
  let strokeColor = 7
  let strokeUseShading = false
  let lastPanWin: { x: number; y: number } | null = null
  let lastHandledKeystrokeId: number | undefined
  let playTimer: ReturnType<typeof setTimeout> | null = null
  let pingPongDir: 1 | -1 = 1

  const syncFromEngine = () => {
    const list = JSON.parse(engine.listDocsJson()) as DocSummary[]
    setDocs(list)
    if (list.length === 0) {
      setActiveDoc(null)
    } else {
      const info = JSON.parse(engine.getInfoJson(undefined)) as DocInfo
      setActiveDoc(info)
    }
    setRevision((r) => r + 1)
  }

  const fitCanvasToViewport = (bounds = viewportBounds()) => {
    const doc = activeDoc()
    if (!doc || bounds.width <= 0 || bounds.height <= 0) return
    const fitZoom = Math.max(
      1,
      Math.min(32, Math.floor(Math.min((bounds.width * 0.78) / doc.width, (bounds.height * 0.78) / doc.height))),
    )
    setZoom(fitZoom)
    setPanX(Math.floor((bounds.width - doc.width * fitZoom) / 2))
    setPanY(Math.floor((bounds.height - doc.height * fitZoom) / 2))
  }

  syncFromEngine()

  const setViewportLayout = (bounds: ViewportBounds) => {
    const w = Math.max(1, Math.floor(bounds.width))
    const h = Math.max(1, Math.floor(bounds.height))
    const prev = viewportBounds()
    setViewportBounds({ x: bounds.x, y: bounds.y, width: w, height: h })
    if (!hasFittedInitial && w > 1 && h > 1) {
      hasFittedInitial = true
      fitCanvasToViewport({ x: bounds.x, y: bounds.y, width: w, height: h })
    } else if (prev.width !== w || prev.height !== h) {
      const dx = (w - prev.width) / 2
      const dy = (h - prev.height) / 2
      setPanX((px) => Math.round(px + dx))
      setPanY((py) => Math.round(py + dy))
    }
  }

  const screenToCanvas = (winX: number, winY: number): { x: number; y: number } | null => {
    const doc = activeDoc()
    if (!doc) return null
    const bounds = viewportBounds()
    const lx = winX - bounds.x
    const ly = winY - bounds.y
    const cx = Math.floor((lx - panX()) / zoom())
    const cy = Math.floor((ly - panY()) / zoom())
    if (cx < 0 || cy < 0 || cx >= doc.width || cy >= doc.height) return null
    return { x: cx, y: cy }
  }

  const zoomBy = (factor: number, anchorWinX?: number, anchorWinY?: number) => {
    const bounds = viewportBounds()
    const oldZoom = zoom()
    const nextZoom = Math.max(1, Math.min(64, Math.round(oldZoom * factor * 100) / 100))
    const finalZoom = nextZoom === oldZoom ? (factor > 1 ? Math.min(64, oldZoom + 1) : Math.max(1, oldZoom - 1)) : nextZoom
    const lx = anchorWinX !== undefined ? anchorWinX - bounds.x : bounds.width / 2
    const ly = anchorWinY !== undefined ? anchorWinY - bounds.y : bounds.height / 2
    const canvasX = (lx - panX()) / oldZoom
    const canvasY = (ly - panY()) / oldZoom
    setZoom(finalZoom)
    setPanX(Math.round(lx - canvasX * finalZoom))
    setPanY(Math.round(ly - canvasY * finalZoom))
  }

  const createNewDoc = (width = 16, height = 16, name?: string) => {
    const title = name ?? `sprite-${nextUntitledNum++}`
    engine.createDoc(title, width, height)
    syncFromEngine()
    fitCanvasToViewport()
    setStatusMessage(`Created ${title} (${width}x${height})`)
  }

  const selectDoc = (docId: number) => {
    engine.setActiveDoc(docId)
    syncFromEngine()
    fitCanvasToViewport()
  }

  const closeDoc = (docId: number) => {
    engine.closeDoc(docId)
    syncFromEngine()
    if (activeDoc()) fitCanvasToViewport()
  }

  const openDocPath = (filePath: string) => {
    const id = engine.openDocPath(filePath)
    syncFromEngine()
    fitCanvasToViewport()
    setStatusMessage(`Opened ${filePath} (#${id})`)
  }

  const saveDocPath = (filePath?: string) => {
    const doc = activeDoc()
    if (!doc) return
    const target = engine.saveDocPath(doc.doc_id, filePath)
    syncFromEngine()
    setStatusMessage(`Saved ${target}`)
  }

  const selectColor = (index: number) => {
    setActiveColor(index)
    if (tool() === 'eraser') setTool('brush')
  }

  const symmetryAxisX = (): number | undefined => {
    const doc = activeDoc()
    if (!doc || !symmetryX()) return undefined
    return doc.width / 2
  }

  const symmetryAxisY = (): number | undefined => {
    const doc = activeDoc()
    if (!doc || !symmetryY()) return undefined
    return doc.height / 2
  }

  const mirrorCoord = (coord: number, axis: number) => Math.round(2 * axis) - 1 - coord

  const symmetricPoints = (cx: number, cy: number): Array<{ x: number; y: number }> => {
    const sx = symmetryAxisX()
    const sy = symmetryAxisY()
    const pts: Array<{ x: number; y: number }> = [{ x: cx, y: cy }]
    const mx = sx !== undefined ? mirrorCoord(cx, sx) : cx
    const my = sy !== undefined ? mirrorCoord(cy, sy) : cy
    if (sx !== undefined && mx !== cx) {
      pts.push({ x: mx, y: cy })
    }
    if (sy !== undefined && my !== cy) {
      pts.push({ x: cx, y: my })
      if (sx !== undefined && mx !== cx) {
        pts.push({ x: mx, y: my })
      }
    }
    return pts
  }

  const drawSinglePoint = (cx: number, cy: number, color: number) => {
    const doc = activeDoc()
    if (!doc) return
    const ops = symmetricPoints(cx, cy).map((pt) => ({
      op: 'pixel' as const,
      x: pt.x,
      y: pt.y,
      color,
    }))
    engine.drawOpsJson(doc.doc_id, doc.active_layer_id, doc.active_frame, JSON.stringify(ops))
    setRevision((r) => r + 1)
  }

  const drawSegment = (x0: number, y0: number, x1: number, y1: number, color: number) => {
    const doc = activeDoc()
    if (!doc) return
    const sx = symmetryAxisX()
    const sy = symmetryAxisY()
    const ops: Array<{ op: 'line'; x0: number; y0: number; x1: number; y1: number; color: number }> = [
      { op: 'line', x0, y0, x1, y1, color },
    ]
    const mx0 = sx !== undefined ? mirrorCoord(x0, sx) : x0
    const mx1 = sx !== undefined ? mirrorCoord(x1, sx) : x1
    const my0 = sy !== undefined ? mirrorCoord(y0, sy) : y0
    const my1 = sy !== undefined ? mirrorCoord(y1, sy) : y1
    if (sx !== undefined && (mx0 !== x0 || mx1 !== x1)) {
      ops.push({ op: 'line', x0: mx0, y0, x1: mx1, y1, color })
    }
    if (sy !== undefined && (my0 !== y0 || my1 !== y1)) {
      ops.push({ op: 'line', x0, y0: my0, x1, y1: my1, color })
      if (sx !== undefined && (mx0 !== x0 || mx1 !== x1)) {
        ops.push({ op: 'line', x0: mx0, y0: my0, x1: mx1, y1: my1, color })
      }
    }
    engine.drawOpsJson(doc.doc_id, doc.active_layer_id, doc.active_frame, JSON.stringify(ops))
    setRevision((r) => r + 1)
  }

  const pickAt = (cx: number, cy: number) => {
    const doc = activeDoc()
    if (!doc) return
    const picked = engine.pickColor(doc.doc_id, doc.active_frame, cx, cy)
    if (picked > 0) {
      setActiveColor(picked)
      setStatusMessage(`Picked color #${picked} (${doc.palette[String(picked)] ?? ''})`)
    } else {
      setStatusMessage(`Transparent pixel at ${cx},${cy}`)
    }
  }

  const onViewportPointerDown = (winX: number, winY: number, button = 0) => {
    if (button === 1 || spaceHeld) {
      isPanning = true
      lastPanWin = { x: winX, y: winY }
      return
    }
    const pt = screenToCanvas(winX, winY)
    setCursorPixel(pt)
    if (!pt) return
    const doc = activeDoc()
    if (!doc) return

    if (button === 2) {
      pickAt(pt.x, pt.y)
      return
    }

    const activeTool = tool()
    if (activeTool === 'eyedropper') {
      pickAt(pt.x, pt.y)
      setTool('brush')
      return
    }
    if (activeTool === 'fill') {
      try {
        const fillOps = symmetricPoints(pt.x, pt.y).map((p) => ({
          op: 'flood_fill' as const,
          x: p.x,
          y: p.y,
          color: activeColor(),
        }))
        engine.drawOpsJson(
          doc.doc_id,
          doc.active_layer_id,
          doc.active_frame,
          JSON.stringify(fillOps),
        )
        syncFromEngine()
        setStatusMessage(`Filled at ${pt.x},${pt.y}`)
      } catch (err) {
        setStatusMessage(err instanceof Error ? err.message : String(err))
      }
      return
    }

    const color = activeTool === 'eraser' ? 0 : activeColor()
    const useShading = activeTool === 'brush' && shadingInk()
    const usePathStroke = pixelPerfect() || useShading
    try {
      engine.beginBatch(doc.doc_id, activeTool)
      isDrawing = true
      lastStrokePt = pt
      strokeUsesPath = usePathStroke
      strokeColor = color
      strokeUseShading = useShading
      strokePoints = [pt]
      if (usePathStroke) {
        engine.drawFreehandStroke(
          doc.doc_id,
          doc.active_layer_id,
          doc.active_frame,
          strokePoints,
          color,
          pixelPerfect(),
          useShading,
          activeRampIndex() ?? undefined,
          shadingHighlight(),
          symmetryAxisX(),
          symmetryAxisY(),
        )
        setRevision((r) => r + 1)
      } else {
        drawSinglePoint(pt.x, pt.y, color)
      }
    } catch (err) {
      isDrawing = false
      lastStrokePt = null
      strokePoints = []
      engine.rollbackBatch(doc.doc_id)
      setStatusMessage(err instanceof Error ? err.message : String(err))
    }
  }

  const onViewportPointerMove = (winX: number, winY: number, pressedButton?: number) => {
    if (isPanning && lastPanWin) {
      const dx = winX - lastPanWin.x
      const dy = winY - lastPanWin.y
      lastPanWin = { x: winX, y: winY }
      setPanX((px) => px + dx)
      setPanY((py) => py + dy)
      return
    }
    const pt = screenToCanvas(winX, winY)
    setCursorPixel(pt)
    if (!isDrawing || !pt) return
    if (pressedButton !== undefined && pressedButton !== 0) return

    const prev = lastStrokePt
    if (prev && prev.x === pt.x && prev.y === pt.y) return
    const doc = activeDoc()
    if (!doc) return
    try {
      if (strokeUsesPath) {
        strokePoints.push(pt)
        engine.drawFreehandStroke(
          doc.doc_id,
          doc.active_layer_id,
          doc.active_frame,
          strokePoints,
          strokeColor,
          pixelPerfect(),
          strokeUseShading,
          activeRampIndex() ?? undefined,
          shadingHighlight(),
          symmetryAxisX(),
          symmetryAxisY(),
        )
        setRevision((r) => r + 1)
      } else if (prev) {
        drawSegment(prev.x, prev.y, pt.x, pt.y, strokeColor)
      } else {
        drawSinglePoint(pt.x, pt.y, strokeColor)
      }
      lastStrokePt = pt
    } catch (err) {
      setStatusMessage(err instanceof Error ? err.message : String(err))
    }
  }

  const onViewportPointerUp = () => {
    isPanning = false
    lastPanWin = null
    if (!isDrawing) return
    isDrawing = false
    lastStrokePt = null
    strokePoints = []
    strokeUsesPath = false
    const doc = activeDoc()
    if (!doc) return
    engine.commitBatch(doc.doc_id)
    syncFromEngine()
  }

  const undo = () => {
    const doc = activeDoc()
    if (!doc) return
    if (engine.undo(doc.doc_id)) {
      syncFromEngine()
      setStatusMessage('Undo')
    }
  }

  const redo = () => {
    const doc = activeDoc()
    if (!doc) return
    if (engine.redo(doc.doc_id)) {
      syncFromEngine()
      setStatusMessage('Redo')
    }
  }

  const addLayer = () => {
    const doc = activeDoc()
    if (!doc) return
    const num = doc.layers.length + 1
    engine.addLayer(doc.doc_id, `Layer ${num}`)
    syncFromEngine()
  }

  const selectLayer = (layerId: number) => {
    const doc = activeDoc()
    if (!doc) return
    engine.setActiveLayer(doc.doc_id, layerId)
    syncFromEngine()
  }

  const toggleLayerVisible = (layerId: number) => {
    const doc = activeDoc()
    if (!doc) return
    const layer = doc.layers.find((l) => l.id === layerId)
    if (!layer) return
    engine.setLayerVisible(doc.doc_id, layerId, !layer.visible)
    syncFromEngine()
  }

  const toggleLayerLocked = (layerId: number) => {
    const doc = activeDoc()
    if (!doc) return
    const layer = doc.layers.find((l) => l.id === layerId)
    if (!layer) return
    engine.setLayerLocked(doc.doc_id, layerId, !layer.locked)
    syncFromEngine()
  }

  const selectFrame = (frame: number) => {
    const doc = activeDoc()
    if (!doc) return
    if (frame < 0 || frame >= doc.frames.length) return
    engine.setActiveFrame(doc.doc_id, frame)
    syncFromEngine()
  }

  const selectLayerAndFrame = (layerId: number, frame: number) => {
    const doc = activeDoc()
    if (!doc) return
    if (frame < 0 || frame >= doc.frames.length) return
    engine.setActiveLayer(doc.doc_id, layerId)
    engine.setActiveFrame(doc.doc_id, frame)
    syncFromEngine()
  }

  const addFrame = () => {
    const doc = activeDoc()
    if (!doc) return
    engine.callMcpTool(
      'sprite_manage_anim',
      JSON.stringify({ doc_id: doc.doc_id, action: 'insert_frame' }),
    )
    syncFromEngine()
    const updated = activeDoc()
    if (updated) {
      engine.setActiveFrame(updated.doc_id, updated.frames.length - 1)
      syncFromEngine()
    }
  }

  const duplicateFrame = (frame?: number) => {
    const doc = activeDoc()
    if (!doc) return
    const target = frame ?? doc.active_frame
    engine.callMcpTool(
      'sprite_manage_anim',
      JSON.stringify({ doc_id: doc.doc_id, action: 'duplicate_frame', frame: target }),
    )
    syncFromEngine()
    setStatusMessage(`Duplicated frame ${target + 1}`)
  }

  const deleteFrame = (frame?: number) => {
    const doc = activeDoc()
    if (!doc || doc.frames.length <= 1) return
    const target = frame ?? doc.active_frame
    try {
      engine.callMcpTool(
        'sprite_manage_anim',
        JSON.stringify({ doc_id: doc.doc_id, action: 'delete_frame', frame: target }),
      )
      syncFromEngine()
      setStatusMessage(`Deleted frame ${target + 1}`)
    } catch (err) {
      setStatusMessage(err instanceof Error ? err.message : String(err))
    }
  }

  const linkCel = (sourceFrame: number, targetFrame: number, layerId?: number) => {
    const doc = activeDoc()
    if (!doc) return
    try {
      engine.callMcpTool(
        'sprite_manage_anim',
        JSON.stringify({
          doc_id: doc.doc_id,
          action: 'link_cel',
          layer_id: layerId ?? doc.active_layer_id,
          source_frame: sourceFrame,
          target_frame: targetFrame,
        }),
      )
      syncFromEngine()
      setStatusMessage(`Linked frame ${sourceFrame + 1} -> ${targetFrame + 1}`)
    } catch (err) {
      setStatusMessage(err instanceof Error ? err.message : String(err))
    }
  }

  const linkActiveCelToPrev = () => {
    const doc = activeDoc()
    if (!doc || doc.frames.length < 2) return
    if (doc.active_frame > 0) {
      linkCel(doc.active_frame - 1, doc.active_frame, doc.active_layer_id)
    } else {
      linkCel(0, 1, doc.active_layer_id)
    }
  }

  const setFrameDuration = (frame: number, durationMs: number) => {
    const doc = activeDoc()
    if (!doc) return
    engine.callMcpTool(
      'sprite_manage_anim',
      JSON.stringify({
        doc_id: doc.doc_id,
        action: 'set_frame_duration',
        frame,
        duration_ms: Math.max(10, durationMs),
      }),
    )
    syncFromEngine()
  }

  const addTag = (
    name: string,
    fromFrame: number,
    toFrame: number,
    direction: 'forward' | 'reverse' | 'ping_pong' = 'forward',
  ) => {
    const doc = activeDoc()
    if (!doc) return
    engine.callMcpTool(
      'sprite_manage_anim',
      JSON.stringify({
        doc_id: doc.doc_id,
        action: 'add_tag',
        name,
        from_frame: fromFrame,
        to_frame: toFrame,
        direction,
      }),
    )
    syncFromEngine()
    setStatusMessage(`Tag '${name}' (${fromFrame + 1}-${toFrame + 1})`)
  }

  const removeTag = (name: string) => {
    const doc = activeDoc()
    if (!doc) return
    engine.callMcpTool(
      'sprite_manage_anim',
      JSON.stringify({ doc_id: doc.doc_id, action: 'remove_tag', name }),
    )
    if (activeTagName() === name) setActiveTagName(null)
    syncFromEngine()
  }

  const stopPlayback = () => {
    if (playTimer !== null) {
      clearTimeout(playTimer)
      playTimer = null
    }
    setIsPlaying(false)
  }

  const stepPlaybackFrame = () => {
    const doc = activeDoc()
    if (!doc || !isPlaying() || doc.frames.length <= 1) {
      stopPlayback()
      return
    }
    const tag = doc.tags.find((t) => t.name === activeTagName())
    const from = tag ? Math.max(0, tag.from_frame) : 0
    const to = tag ? Math.min(doc.frames.length - 1, tag.to_frame) : doc.frames.length - 1
    const dir = tag?.direction ?? 'forward'
    let next = doc.active_frame

    if (from >= to) {
      next = from
    } else if (dir === 'reverse') {
      next = doc.active_frame <= from ? to : doc.active_frame - 1
    } else if (dir === 'ping_pong') {
      if (doc.active_frame >= to) pingPongDir = -1
      else if (doc.active_frame <= from) pingPongDir = 1
      next = Math.max(from, Math.min(to, doc.active_frame + pingPongDir))
    } else {
      next = doc.active_frame >= to || doc.active_frame < from ? from : doc.active_frame + 1
    }

    engine.setActiveFrame(doc.doc_id, next)
    syncFromEngine()
    const delay = doc.frames[next]?.duration_ms ?? 100
    playTimer = setTimeout(stepPlaybackFrame, Math.max(16, delay))
  }

  const togglePlayback = () => {
    if (isPlaying()) {
      stopPlayback()
      return
    }
    const doc = activeDoc()
    if (!doc || doc.frames.length <= 1) return
    pingPongDir = 1
    setIsPlaying(true)
    const delay = doc.frames[doc.active_frame]?.duration_ms ?? 100
    playTimer = setTimeout(stepPlaybackFrame, Math.max(16, delay))
  }

  const rotateCel = (angleDeg: number) => {
    const doc = activeDoc()
    if (!doc) return
    try {
      engine.rotateCelRotsprite(doc.doc_id, doc.active_layer_id, doc.active_frame, angleDeg)
      syncFromEngine()
      setStatusMessage(`RotSprite ${angleDeg > 0 ? `+${angleDeg}` : angleDeg}°`)
    } catch (err) {
      setStatusMessage(err instanceof Error ? err.message : String(err))
    }
  }

  const cycleLayerBlendMode = (layerId: number) => {
    const doc = activeDoc()
    if (!doc) return
    const layer = doc.layers.find((l) => l.id === layerId)
    if (!layer) return
    const modes = ['normal', 'multiply', 'screen', 'overlay', 'darken', 'lighten']
    const idx = modes.indexOf(layer.blend_mode)
    const next = modes[(idx + 1) % modes.length]
    engine.setLayerBlendMode(doc.doc_id, layerId, next)
    syncFromEngine()
    setStatusMessage(`${layer.name}: ${next}`)
  }

  const exportSpriteSheet = (
    pngPath?: string,
    jsonPath?: string,
    columns?: number,
    padding = 0,
    scale = 1,
  ) => {
    const doc = activeDoc()
    if (!doc) return null
    const base = doc.name.replace(/\.[^.]+$/, '')
    const targetPng = pngPath ?? `${base}.sheet.png`
    const targetJson = jsonPath ?? `${base}.sheet.json`
    const raw = engine.exportSpriteSheet(
      doc.doc_id,
      targetPng,
      targetJson,
      columns,
      padding,
      scale,
    )
    const parsed = JSON.parse(raw) as { width: number; height: number; png_path: string; json_path: string }
    setStatusMessage(`Exported sheet ${targetPng} (${parsed.width}x${parsed.height})`)
    return parsed
  }

  const dispose = () => {
    stopPlayback()
  }

  const handleMcpToolCall = (name: string, args: Record<string, unknown>) => {
    const prevId = activeDoc()?.doc_id
    const json = engine.callMcpTool(name, JSON.stringify(args ?? {}))
    const parsed = JSON.parse(json) as unknown
    syncFromEngine()
    const nextDoc = activeDoc()
    if (nextDoc && nextDoc.doc_id !== prevId) {
      fitCanvasToViewport()
    }
    setStatusMessage(`MCP: ${name}`)
    return parsed
  }

  const renderViewportBgra = (): { width: number; height: number; buffer: Buffer } | null => {
    const doc = activeDoc()
    if (!doc) return null
    const bounds = viewportBounds()
    const vw = Math.max(1, Math.floor(bounds.width))
    const vh = Math.max(1, Math.floor(bounds.height))
    const buffer = engine.renderViewportBgra(doc.doc_id, {
      frame: doc.active_frame,
      viewportWidth: vw,
      viewportHeight: vh,
      panX: panX(),
      panY: panY(),
      zoom: zoom(),
      showGrid: showGrid(),
      onionSkin: onionSkin(),
      symmetryX: symmetryAxisX(),
      symmetryY: symmetryAxisY(),
      showAgentFocus: showAgentFocus(),
    })
    return { width: vw, height: vh, buffer }
  }

  const handleKeyDown = (event: KeyEvent) => {
    if (event.defaultPrevented) return
    if (event.keystrokeId !== undefined && lastHandledKeystrokeId === event.keystrokeId) {
      return
    }
    const key = (event.key ?? '').toLowerCase()
    const mod = event.modifiers

    if (key === 'space') {
      spaceHeld = true
      return
    }

    const cmdOrCtrl = Boolean(mod?.cmd || mod?.ctrl)
    if (cmdOrCtrl && key === 'z') {
      lastHandledKeystrokeId = event.keystrokeId
      event.preventDefault()
      if (mod?.shift) redo()
      else undo()
      return
    }
    if (cmdOrCtrl && key === 'y') {
      lastHandledKeystrokeId = event.keystrokeId
      event.preventDefault()
      redo()
      return
    }

    if (cmdOrCtrl || mod?.alt) return

    if (key === 'b') {
      lastHandledKeystrokeId = event.keystrokeId
      setTool('brush')
    } else if (key === 'e') {
      lastHandledKeystrokeId = event.keystrokeId
      setTool('eraser')
    } else if (key === 'g') {
      lastHandledKeystrokeId = event.keystrokeId
      setTool('fill')
    } else if (key === 'i') {
      lastHandledKeystrokeId = event.keystrokeId
      setTool('eyedropper')
    } else if (key === '=' || key === '+') {
      lastHandledKeystrokeId = event.keystrokeId
      zoomBy(1.5)
    } else if (key === '-') {
      lastHandledKeystrokeId = event.keystrokeId
      zoomBy(1 / 1.5)
    } else if (key === '0') {
      lastHandledKeystrokeId = event.keystrokeId
      fitCanvasToViewport()
    } else if (key === '#') {
      lastHandledKeystrokeId = event.keystrokeId
      setShowGrid((g) => !g)
    } else if (key === '[') {
      lastHandledKeystrokeId = event.keystrokeId
      const doc = activeDoc()
      const maxIdx = doc ? Object.keys(doc.palette).length : 16
      setActiveColor((c) => (c <= 1 ? maxIdx : c - 1))
    } else if (key === ']') {
      lastHandledKeystrokeId = event.keystrokeId
      const doc = activeDoc()
      const maxIdx = doc ? Object.keys(doc.palette).length : 16
      setActiveColor((c) => (c >= maxIdx ? 1 : c + 1))
    } else if (key === 'p') {
      lastHandledKeystrokeId = event.keystrokeId
      setPixelPerfect((v) => !v)
    } else if (key === 's') {
      lastHandledKeystrokeId = event.keystrokeId
      setShadingInk((v) => !v)
    } else if (key === 'x') {
      lastHandledKeystrokeId = event.keystrokeId
      setSymmetryX((v) => !v)
    } else if (key === 'y') {
      lastHandledKeystrokeId = event.keystrokeId
      setSymmetryY((v) => !v)
    } else if (key === 'enter' || key === 'return') {
      lastHandledKeystrokeId = event.keystrokeId
      togglePlayback()
    }
  }

  const handleKeyUp = (event: KeyEvent) => {
    if ((event.key ?? '').toLowerCase() === 'space') {
      spaceHeld = false
    }
  }

  return {
    engine,
    docs,
    activeDoc,
    tool,
    setTool,
    activeColor,
    selectColor,
    zoom,
    panX,
    panY,
    showGrid,
    toggleGrid: () => setShowGrid((v) => !v),
    showAgentFocus,
    toggleAgentFocus: () => setShowAgentFocus((v) => !v),
    onionSkin,
    toggleOnionSkin: () => setOnionSkin((v) => !v),
    pixelPerfect,
    togglePixelPerfect: () => setPixelPerfect((v) => !v),
    shadingInk,
    toggleShadingInk: () => setShadingInk((v) => !v),
    shadingHighlight,
    toggleShadingDirection: () => setShadingHighlight((v) => !v),
    symmetryX,
    toggleSymmetryX: () => setSymmetryX((v) => !v),
    symmetryY,
    toggleSymmetryY: () => setSymmetryY((v) => !v),
    symmetryAxisX,
    symmetryAxisY,
    activeRampIndex,
    setActiveRampIndex,
    isPlaying,
    togglePlayback,
    stopPlayback,
    activeTagName,
    selectTag: (name: string | null) => {
      if (name === null || activeTagName() === name) {
        setActiveTagName(null)
        return
      }
      setActiveTagName(name)
      const tag = activeDoc()?.tags.find((t) => t.name === name)
      if (tag) selectFrame(tag.from_frame)
    },
    viewportBounds,
    setViewportLayout,
    cursorPixel,
    statusMessage,
    setStatusMessage,
    revision,
    syncFromEngine,
    fitCanvasToViewport,
    zoomBy,
    createNewDoc,
    selectDoc,
    closeDoc,
    openDocPath,
    saveDocPath,
    onViewportPointerDown,
    onViewportPointerMove,
    onViewportPointerUp,
    undo,
    redo,
    addLayer,
    selectLayer,
    toggleLayerVisible,
    toggleLayerLocked,
    cycleLayerBlendMode,
    selectFrame,
    selectLayerAndFrame,
    addFrame,
    duplicateFrame,
    deleteFrame,
    linkCel,
    linkActiveCelToPrev,
    setFrameDuration,
    addTag,
    removeTag,
    rotateCel,
    exportSpriteSheet,
    dispose,
    handleMcpToolCall,
    renderViewportBgra,
    handleKeyDown,
    handleKeyUp,
  }
}

export type EditorController = ReturnType<typeof createEditorController>
