import { For, Show, createMemo } from 'solid-js'
import { Button } from '@gpuix/solid'

import { Icon, IconButton } from './Icon'
import type { EditorController, LayerInfo } from './store'
import { C, FONT, MONO } from './tokens'

const DURATION_STEPS = [50, 80, 100, 150, 200]

function dirSymbol(direction: string): string {
  if (direction === 'reverse') return '<-'
  if (direction === 'ping_pong') return '<->'
  return '->'
}

export function Timeline(props: { controller: EditorController }) {
  const ctrl = () => props.controller

  const layersTopDown = createMemo(() => {
    const doc = ctrl().activeDoc()
    if (!doc) return []
    return [...doc.layers].reverse()
  })

  const frames = createMemo(() => ctrl().activeDoc()?.frames ?? [])

  const celLinkCounts = createMemo(() => {
    const doc = ctrl().activeDoc()
    const map = new Map<number, Map<number, number>>()
    if (!doc) return map
    for (const layer of doc.layers) {
      const counts = new Map<number, number>()
      for (const cid of Object.values(layer.cels)) {
        counts.set(cid, (counts.get(cid) ?? 0) + 1)
      }
      map.set(layer.id, counts)
    }
    return map
  })

  const isCelLinked = (layer: LayerInfo, frameIdx: number): boolean => {
    const cid = layer.cels[String(frameIdx)]
    if (cid === undefined) return false
    return (celLinkCounts().get(layer.id)?.get(cid) ?? 0) > 1
  }

  const cycleActiveDuration = () => {
    const doc = ctrl().activeDoc()
    if (!doc) return
    const cur = doc.frames[doc.active_frame]?.duration_ms ?? 100
    const next = DURATION_STEPS.find((d) => d > cur) ?? DURATION_STEPS[0]
    ctrl().setFrameDuration(doc.active_frame, next)
  }

  const handleAddOrCycleTag = () => {
    const doc = ctrl().activeDoc()
    if (!doc) return
    const last = Math.max(0, doc.frames.length - 1)
    const from = Math.min(doc.active_frame, last)
    const existing = doc.tags.find((t) => t.from_frame === from && t.to_frame === last)
    if (existing) {
      const dirs: Array<'forward' | 'ping_pong' | 'reverse'> = ['forward', 'ping_pong', 'reverse']
      const idx = dirs.indexOf(existing.direction as 'forward' | 'ping_pong' | 'reverse')
      ctrl().addTag(existing.name, from, last, dirs[(idx + 1) % dirs.length])
      return
    }
    let n = doc.tags.length + 1
    while (doc.tags.some((t) => t.name === `loop-${n}`)) n += 1
    ctrl().addTag(`loop-${n}`, from, last, 'forward')
  }

  return (
    <div
      testId="timeline-panel"
      style={{
        height: 148,
        flexShrink: 0,
        display: 'flex',
        flexDirection: 'column',
        backgroundColor: C.panel,
        borderTopWidth: 1,
        borderColor: C.border,
        userSelect: 'none',
      }}
    >
      {/* Timeline toolbar */}
      <div
        style={{
          height: 30,
          flexShrink: 0,
          paddingLeft: 12,
          paddingRight: 10,
          display: 'flex',
          flexDirection: 'row',
          alignItems: 'center',
          gap: 4,
          borderBottomWidth: 1,
          borderColor: C.border,
        }}
      >
        <text style={{ fontSize: 11, fontWeight: 600, fontFamily: FONT, color: C.secondary, paddingRight: 6 }}>
          TIMELINE
        </text>

        <IconButton
          icon={ctrl().isPlaying() ? 'pause' : 'play'}
          testId="timeline-play"
          ariaLabel={ctrl().isPlaying() ? 'Pause animation' : 'Play animation'}
          size={24}
          active={ctrl().isPlaying()}
          disabled={(ctrl().activeDoc()?.frames.length ?? 0) <= 1}
          onClick={() => ctrl().togglePlayback()}
        />
        <IconButton
          icon="chevronLeft"
          testId="frame-prev"
          ariaLabel="Previous frame"
          size={24}
          disabled={(ctrl().activeDoc()?.active_frame ?? 0) <= 0}
          onClick={() => ctrl().selectFrame((ctrl().activeDoc()?.active_frame ?? 0) - 1)}
        />
        <text testId="frame-indicator" style={{ fontSize: 11, fontFamily: MONO, color: C.text, paddingLeft: 2, paddingRight: 2 }}>
          {(() => {
            const doc = ctrl().activeDoc()
            return doc ? `${doc.active_frame + 1}/${doc.frames.length}` : '0/0'
          })()}
        </text>
        <IconButton
          icon="chevronRight"
          testId="frame-next"
          ariaLabel="Next frame"
          size={24}
          disabled={
            !ctrl().activeDoc() ||
            ctrl().activeDoc()!.active_frame >= ctrl().activeDoc()!.frames.length - 1
          }
          onClick={() => ctrl().selectFrame((ctrl().activeDoc()?.active_frame ?? 0) + 1)}
        />

        <div style={{ width: 1, height: 14, backgroundColor: C.border, marginLeft: 4, marginRight: 4 }} />

        <IconButton
          icon="plus"
          testId="add-frame"
          ariaLabel="Insert frame"
          size={24}
          onClick={() => ctrl().addFrame()}
        />
        <IconButton
          icon="copy"
          testId="dup-frame"
          ariaLabel="Duplicate frame"
          size={24}
          onClick={() => ctrl().duplicateFrame()}
        />
        <IconButton
          icon="trash"
          testId="del-frame"
          ariaLabel="Delete frame"
          size={24}
          disabled={(ctrl().activeDoc()?.frames.length ?? 0) <= 1}
          onClick={() => ctrl().deleteFrame()}
        />
        <IconButton
          icon="link"
          testId="link-cel"
          ariaLabel="Link cel from previous frame"
          size={24}
          disabled={(ctrl().activeDoc()?.frames.length ?? 0) < 2}
          onClick={() => ctrl().linkActiveCelToPrev()}
        />

        <Button
          testId="frame-duration"
          aria-label="Cycle frame duration"
          onClick={cycleActiveDuration}
          style={{
            height: 22,
            paddingLeft: 6,
            paddingRight: 6,
            borderRadius: 4,
            display: 'flex',
            alignItems: 'center',
            justifyContent: 'center',
            backgroundColor: C.raised,
            borderWidth: 1,
            borderColor: C.border,
            cursor: 'pointer',
            hover: { backgroundColor: C.hover },
          }}
        >
          <text style={{ fontSize: 10, fontFamily: MONO, color: C.secondary }}>
            {(() => {
              const doc = ctrl().activeDoc()
              const ms = doc?.frames[doc.active_frame]?.duration_ms ?? 100
              return `${ms}ms`
            })()}
          </text>
        </Button>

        <div style={{ width: 1, height: 14, backgroundColor: C.border, marginLeft: 4, marginRight: 4 }} />

        <IconButton
          icon="tag"
          testId="add-tag"
          ariaLabel="Add or cycle loop tag"
          size={24}
          onClick={handleAddOrCycleTag}
        />

        <div
          style={{
            flexGrow: 1,
            minWidth: 0,
            display: 'flex',
            flexDirection: 'row',
            alignItems: 'center',
            gap: 4,
            overflowX: 'scroll',
          }}
        >
          <For each={ctrl().activeDoc()?.tags ?? []}>
            {(tag) => {
              const active = () => ctrl().activeTagName() === tag.name
              return (
                <div
                  style={{
                    height: 22,
                    flexShrink: 0,
                    display: 'flex',
                    flexDirection: 'row',
                    alignItems: 'center',
                    gap: 4,
                    paddingLeft: 6,
                    paddingRight: 4,
                    borderRadius: 4,
                    backgroundColor: active() ? C.active : C.raised,
                    borderWidth: 1,
                    borderColor: active() ? C.accent : C.border,
                  }}
                >
                  <Button
                    testId={`tag-${tag.name}`}
                    onClick={() => ctrl().selectTag(tag.name)}
                    style={{
                      display: 'flex',
                      flexDirection: 'row',
                      alignItems: 'center',
                      gap: 4,
                      cursor: 'pointer',
                    }}
                  >
                    <text style={{ fontSize: 10, fontFamily: MONO, color: active() ? C.accent : C.text }}>
                      {`${tag.name} ${tag.from_frame + 1}-${tag.to_frame + 1} ${dirSymbol(tag.direction)}`}
                    </text>
                  </Button>
                  <Button
                    testId={`remove-tag-${tag.name}`}
                    aria-label={`Remove tag ${tag.name}`}
                    onClick={() => ctrl().removeTag(tag.name)}
                    style={{
                      width: 14,
                      height: 14,
                      borderRadius: 3,
                      display: 'flex',
                      alignItems: 'center',
                      justifyContent: 'center',
                      cursor: 'pointer',
                      hover: { backgroundColor: C.hover },
                    }}
                  >
                    <Icon name="close" size={10} color={C.tertiary} />
                  </Button>
                </div>
              )
            }}
          </For>
        </div>
      </div>

      {/* Matrix: Layers x Frames */}
      <div
        style={{
          flexGrow: 1,
          minHeight: 0,
          display: 'flex',
          flexDirection: 'row',
        }}
      >
        {/* Left layer labels */}
        <div
          style={{
            width: 148,
            flexShrink: 0,
            display: 'flex',
            flexDirection: 'column',
            borderRightWidth: 1,
            borderColor: C.border,
          }}
        >
          <div
            style={{
              height: 22,
              flexShrink: 0,
              paddingLeft: 12,
              display: 'flex',
              alignItems: 'center',
              borderBottomWidth: 1,
              borderColor: C.border,
            }}
          >
            <text style={{ fontSize: 10, fontFamily: MONO, color: C.ghost }}>
              LAYER / FRAME
            </text>
          </div>
          <div style={{ flexGrow: 1, minHeight: 0, overflowY: 'scroll' }}>
            <For each={layersTopDown()}>
              {(layer) => {
                const active = () => ctrl().activeDoc()?.active_layer_id === layer.id
                return (
                  <Button
                    testId={`timeline-layer-${layer.id}`}
                    onClick={() => ctrl().selectLayer(layer.id)}
                    style={{
                      height: 24,
                      width: '100%',
                      paddingLeft: 12,
                      paddingRight: 8,
                      display: 'flex',
                      flexDirection: 'row',
                      alignItems: 'center',
                      backgroundColor: active() ? C.raised : undefined,
                      borderBottomWidth: 1,
                      borderColor: C.border,
                      cursor: 'pointer',
                    }}
                  >
                    <text
                      style={{
                        fontSize: 11,
                        fontFamily: FONT,
                        color: active() ? C.text : C.secondary,
                        opacity: layer.visible ? 1 : 0.45,
                      }}
                    >
                      {layer.name}
                    </text>
                  </Button>
                )
              }}
            </For>
          </div>
        </div>

        {/* Right frames x layers grid */}
        <div
          style={{
            flexGrow: 1,
            minWidth: 0,
            display: 'flex',
            flexDirection: 'column',
            overflowX: 'scroll',
            overflowY: 'scroll',
          }}
        >
          {/* Frame numbers header */}
          <div
            style={{
              height: 22,
              flexShrink: 0,
              display: 'flex',
              flexDirection: 'row',
              borderBottomWidth: 1,
              borderColor: C.border,
            }}
          >
            <For each={frames()}>
              {(_meta, idx) => {
                const active = () => ctrl().activeDoc()?.active_frame === idx()
                const inTag = () =>
                  (ctrl().activeDoc()?.tags ?? []).some(
                    (t) => idx() >= t.from_frame && idx() <= t.to_frame,
                  )
                return (
                  <Button
                    testId={`timeline-frame-${idx()}`}
                    onClick={() => ctrl().selectFrame(idx())}
                    style={{
                      width: 34,
                      height: '100%',
                      flexShrink: 0,
                      display: 'flex',
                      flexDirection: 'column',
                      alignItems: 'center',
                      justifyContent: 'space-between',
                      backgroundColor: active() ? C.active : undefined,
                      borderRightWidth: 1,
                      borderColor: C.border,
                      cursor: 'pointer',
                    }}
                  >
                    <div
                      style={{
                        width: '100%',
                        height: 2,
                        backgroundColor: inTag() ? C.accent : undefined,
                        pointerEvents: 'none',
                      }}
                    />
                    <text
                      style={{
                        fontSize: 10,
                        fontFamily: MONO,
                        color: active() ? C.accent : C.tertiary,
                      }}
                    >
                      {`${idx() + 1}`}
                    </text>
                    <div style={{ height: 2, pointerEvents: 'none' }} />
                  </Button>
                )
              }}
            </For>
          </div>

          {/* Cel cells per layer */}
          <For each={layersTopDown()}>
            {(layer) => (
              <div
                style={{
                  height: 24,
                  flexShrink: 0,
                  display: 'flex',
                  flexDirection: 'row',
                  borderBottomWidth: 1,
                  borderColor: C.border,
                }}
              >
                <For each={frames()}>
                  {(_meta, idx) => {
                    const frameIdx = idx()
                    const hasCel = () => layer.cels[String(frameIdx)] !== undefined
                    const linked = () => isCelLinked(layer, frameIdx)
                    const activeCell = () =>
                      ctrl().activeDoc()?.active_layer_id === layer.id &&
                      ctrl().activeDoc()?.active_frame === frameIdx
                    return (
                      <Button
                        testId={`cel-${layer.id}-${frameIdx}`}
                        aria-label={`${layer.name} frame ${frameIdx + 1}`}
                        onClick={() => ctrl().selectLayerAndFrame(layer.id, frameIdx)}
                        style={{
                          width: 34,
                          height: '100%',
                          flexShrink: 0,
                          display: 'flex',
                          alignItems: 'center',
                          justifyContent: 'center',
                          backgroundColor: activeCell() ? C.active : undefined,
                          borderRightWidth: 1,
                          borderColor: C.border,
                          cursor: 'pointer',
                          hover: activeCell() ? undefined : { backgroundColor: C.hover },
                        }}
                      >
                        <Show
                          when={linked()}
                          fallback={
                            <div
                              style={{
                                width: hasCel() ? 8 : 4,
                                height: hasCel() ? 8 : 4,
                                borderRadius: hasCel() ? 4 : 2,
                                backgroundColor: hasCel()
                                  ? activeCell()
                                    ? C.accent
                                    : C.text
                                  : C.ghost,
                                pointerEvents: 'none',
                              }}
                            />
                          }
                        >
                          <div
                            testId={`cel-linked-${layer.id}-${frameIdx}`}
                            style={{
                              width: 18,
                              height: 16,
                              borderRadius: 4,
                              display: 'flex',
                              alignItems: 'center',
                              justifyContent: 'center',
                              backgroundColor: activeCell() ? C.accent : C.raised,
                              borderWidth: 1,
                              borderColor: activeCell() ? C.accent : C.borderStrong,
                              pointerEvents: 'none',
                            }}
                          >
                            <Icon
                              name="link"
                              size={11}
                              weight="bold"
                              color={activeCell() ? C.onAccent : C.accent}
                            />
                          </div>
                        </Show>
                      </Button>
                    )
                  }}
                </For>
              </div>
            )}
          </For>
        </div>
      </div>
    </div>
  )
}
