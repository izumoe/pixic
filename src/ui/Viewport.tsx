import { createEffect, createSignal, onCleanup } from 'solid-js'
import type { HostElement } from '@gpuix/solid'

import type { EditorController } from './store'
import { C, FONT, MONO } from './tokens'

export function Viewport(props: { controller: EditorController }) {
  const ctrl = () => props.controller
  const [imgEl, setImgEl] = createSignal<HostElement | undefined>(undefined)

  let paintScheduled = false
  let disposed = false
  onCleanup(() => {
    disposed = true
  })

  const paintNow = () => {
    paintScheduled = false
    if (disposed) return
    const el = imgEl()
    const doc = ctrl().activeDoc()
    if (!el || !el.mounted || !doc) return
    const frame = ctrl().renderViewportBgra()
    if (!frame) return
    el.setImagePixels(frame.width, frame.height, frame.buffer, { format: 'bgra' })
  }

  const schedulePaint = () => {
    if (paintScheduled) return
    paintScheduled = true
    queueMicrotask(paintNow)
  }

  createEffect(() => {
    const el = imgEl()
    // Subscribe to reactive viewport state.
    ctrl().revision()
    ctrl().zoom()
    ctrl().panX()
    ctrl().panY()
    ctrl().showGrid()
    ctrl().onionSkin()
    ctrl().symmetryX()
    ctrl().symmetryY()
    ctrl().showAgentFocus()
    ctrl().viewportBounds()
    const doc = ctrl().activeDoc()

    if (!el || !el.mounted || !doc) return
    schedulePaint()
  })

  return (
    <div
      style={{
        flexGrow: 1,
        minWidth: 0,
        height: '100%',
        display: 'flex',
        flexDirection: 'column',
        backgroundColor: C.shell,
      }}
    >
      <div
        testId="viewport"
        onLayout={(event) => {
          if (event.width && event.height) {
            ctrl().setViewportLayout({
              x: event.x ?? 0,
              y: event.y ?? 0,
              width: event.width,
              height: event.height,
            })
          }
        }}
        onMouseDown={(event) => {
          if (event.x === undefined || event.y === undefined) return
          ctrl().onViewportPointerDown(event.x, event.y, event.button ?? 0)
        }}
        onMouseMove={(event) => {
          if (event.x === undefined || event.y === undefined) return
          ctrl().onViewportPointerMove(event.x, event.y, event.pressedButton)
        }}
        onMouseUp={() => {
          ctrl().onViewportPointerUp()
        }}
        onMouseLeave={() => {
          ctrl().onViewportPointerUp()
        }}
        onScroll={(event) => {
          const dy = event.deltaY ?? 0
          const dx = event.deltaX ?? 0
          if (event.modifiers?.shift && (dx !== 0 || dy !== 0)) {
            return
          }
          if (dy !== 0) {
            const factor = dy > 0 ? 1.15 : 1 / 1.15
            ctrl().zoomBy(factor, event.x, event.y)
          }
        }}
        style={{
          flexGrow: 1,
          minHeight: 0,
          width: '100%',
          overflow: 'hidden',
          cursor: ctrl().tool() === 'eyedropper' ? 'pointer' : 'crosshair',
        }}
      >
        <img
          ref={setImgEl}
          testId="viewport-img"
          objectFit="fill"
          alt="Pixel canvas"
          style={{
            width: '100%',
            height: '100%',
            pointerEvents: 'none',
          }}
        />
      </div>

      <div
        style={{
          height: 26,
          flexShrink: 0,
          display: 'flex',
          flexDirection: 'row',
          alignItems: 'center',
          gap: 14,
          paddingLeft: 12,
          paddingRight: 12,
          backgroundColor: C.panel,
          borderTopWidth: 1,
          borderColor: C.border,
          userSelect: 'none',
        }}
      >
        <text testId="status-tool" style={{ fontSize: 11, fontFamily: MONO, color: C.accent }}>
          {ctrl().tool()}
        </text>
        <text testId="status-cursor" style={{ fontSize: 11, fontFamily: MONO, color: C.secondary }}>
          {(() => {
            const pt = ctrl().cursorPixel()
            return pt ? `${pt.x},${pt.y}` : '--,--'
          })()}
        </text>
        <text style={{ fontSize: 11, fontFamily: MONO, color: C.tertiary }}>
          {(() => {
            const doc = ctrl().activeDoc()
            return doc ? `${doc.width}x${doc.height}` : 'no doc'
          })()}
        </text>
        <text testId="status-modes" style={{ fontSize: 10, fontFamily: MONO, color: C.secondary }}>
          {(() => {
            const flags: string[] = []
            if (ctrl().pixelPerfect()) flags.push('PP')
            if (ctrl().shadingInk()) flags.push(ctrl().shadingHighlight() ? 'SHADE+' : 'SHADE-')
            if (ctrl().symmetryX()) flags.push('SYM-X')
            if (ctrl().symmetryY()) flags.push('SYM-Y')
            if (ctrl().onionSkin()) flags.push('ONION')
            return flags.join(' · ')
          })()}
        </text>
        <div style={{ flexGrow: 1 }} />
        <text testId="status-message" style={{ fontSize: 11, fontFamily: FONT, color: C.tertiary }}>
          {ctrl().statusMessage()}
        </text>
      </div>
    </div>
  )
}
