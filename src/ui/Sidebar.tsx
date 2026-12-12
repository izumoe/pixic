import { For, Show, createMemo } from 'solid-js'
import { Button } from '@gpuix/solid'

import { IconButton } from './Icon'
import type { EditorController } from './store'
import { C, FONT, MONO } from './tokens'

export function Sidebar(props: { controller: EditorController }) {
  const ctrl = () => props.controller

  const swatches = createMemo(() => {
    const doc = ctrl().activeDoc()
    if (!doc) return []
    return Object.entries(doc.palette)
      .map(([idx, hex]) => ({ index: Number(idx), hex }))
      .sort((a, b) => a.index - b.index)
  })

  const layersTopDown = createMemo(() => {
    const doc = ctrl().activeDoc()
    if (!doc) return []
    return [...doc.layers].reverse()
  })

  const activeHex = createMemo(() => {
    const doc = ctrl().activeDoc()
    if (!doc) return '#000000'
    return doc.palette[String(ctrl().activeColor())] ?? '#000000'
  })

  return (
    <div
      style={{
        width: 224,
        flexShrink: 0,
        height: '100%',
        display: 'flex',
        flexDirection: 'column',
        backgroundColor: C.panel,
        borderLeftWidth: 1,
        borderColor: C.border,
        userSelect: 'none',
      }}
    >
      {/* Palette section */}
      <div
        style={{
          padding: 12,
          display: 'flex',
          flexDirection: 'column',
          gap: 10,
          borderBottomWidth: 1,
          borderColor: C.border,
        }}
      >
        <div
          style={{
            display: 'flex',
            flexDirection: 'row',
            alignItems: 'center',
            justifyContent: 'space-between',
          }}
        >
          <text style={{ fontSize: 11, fontWeight: 600, fontFamily: FONT, color: C.secondary }}>
            PALETTE
          </text>
          <div style={{ display: 'flex', flexDirection: 'row', alignItems: 'center', gap: 6 }}>
            <div
              testId="active-color-preview"
              style={{
                width: 14,
                height: 14,
                borderRadius: 3,
                backgroundColor: activeHex(),
                borderWidth: 1,
                borderColor: C.borderStrong,
              }}
            />
            <text testId="active-color-label" style={{ fontSize: 11, fontFamily: MONO, color: C.text }}>
              {`#${ctrl().activeColor()} ${activeHex()}`}
            </text>
          </div>
        </div>

        <div
          style={{
            display: 'flex',
            flexDirection: 'row',
            flexWrap: 'wrap',
            gap: 5,
          }}
        >
          <For each={swatches()}>
            {(swatch) => {
              const selected = () => ctrl().activeColor() === swatch.index
              return (
                <Button
                  testId={`swatch-${swatch.index}`}
                  aria-label={`Color ${swatch.index} ${swatch.hex}`}
                  onClick={() => ctrl().selectColor(swatch.index)}
                  style={{
                    width: 24,
                    height: 24,
                    borderRadius: 4,
                    backgroundColor: swatch.hex,
                    cursor: 'pointer',
                    borderWidth: selected() ? 2 : 1,
                    borderColor: selected() ? '#FFFFFF' : C.border,
                  }}
                />
              )
            }}
          </For>
        </div>

        {/* Color ramps & Shading Ink controls */}
        <Show when={(ctrl().activeDoc()?.ramps.length ?? 0) > 0}>
          <div style={{ display: 'flex', flexDirection: 'column', gap: 5, paddingTop: 2 }}>
            <div
              style={{
                display: 'flex',
                flexDirection: 'row',
                alignItems: 'center',
                justifyContent: 'space-between',
              }}
            >
              <text style={{ fontSize: 10, fontWeight: 600, fontFamily: FONT, color: C.tertiary }}>
                SHADING RAMPS
              </text>
              <Button
                testId="shading-direction"
                aria-label="Toggle shading direction"
                onClick={() => ctrl().toggleShadingDirection()}
                style={{
                  height: 18,
                  paddingLeft: 6,
                  paddingRight: 6,
                  borderRadius: 4,
                  backgroundColor: ctrl().shadingInk() ? C.active : C.raised,
                  borderWidth: 1,
                  borderColor: ctrl().shadingInk() ? C.accent : C.border,
                  cursor: 'pointer',
                }}
              >
                <text
                  style={{
                    fontSize: 10,
                    fontFamily: MONO,
                    color: ctrl().shadingInk() ? C.accent : C.secondary,
                  }}
                >
                  {ctrl().shadingHighlight() ? 'Light +' : 'Dark -'}
                </text>
              </Button>
            </div>
            <div style={{ display: 'flex', flexDirection: 'row', flexWrap: 'wrap', gap: 4 }}>
              <For each={ctrl().activeDoc()?.ramps ?? []}>
                {(ramp, idx) => {
                  const selected = () => ctrl().activeRampIndex() === idx()
                  return (
                    <Button
                      testId={`ramp-${ramp.name}`}
                      onClick={() =>
                        ctrl().setActiveRampIndex(selected() ? null : idx())
                      }
                      style={{
                        height: 20,
                        paddingLeft: 5,
                        paddingRight: 5,
                        borderRadius: 4,
                        display: 'flex',
                        flexDirection: 'row',
                        alignItems: 'center',
                        gap: 3,
                        backgroundColor: selected() ? C.active : C.raised,
                        borderWidth: 1,
                        borderColor: selected() ? C.accent : C.border,
                        cursor: 'pointer',
                      }}
                    >
                      <For each={ramp.indices.slice(0, 4)}>
                        {(cIdx) => (
                          <div
                            style={{
                              width: 6,
                              height: 6,
                              borderRadius: 1,
                              backgroundColor: ctrl().activeDoc()?.palette[String(cIdx)] ?? '#000000',
                              pointerEvents: 'none',
                            }}
                          />
                        )}
                      </For>
                      <text
                        style={{
                          fontSize: 10,
                          fontFamily: FONT,
                          color: selected() ? C.text : C.secondary,
                        }}
                      >
                        {ramp.name}
                      </text>
                    </Button>
                  )
                }}
              </For>
            </div>
          </div>
        </Show>
      </div>

      {/* Layers section */}
      <div
        style={{
          flexGrow: 1,
          minHeight: 0,
          padding: 12,
          display: 'flex',
          flexDirection: 'column',
          gap: 8,
        }}
      >
        <div
          style={{
            display: 'flex',
            flexDirection: 'row',
            alignItems: 'center',
            justifyContent: 'space-between',
          }}
        >
          <text style={{ fontSize: 11, fontWeight: 600, fontFamily: FONT, color: C.secondary }}>
            LAYERS
          </text>
          <IconButton
            icon="plus"
            testId="add-layer"
            ariaLabel="Add layer"
            size={22}
            onClick={() => ctrl().addLayer()}
          />
        </div>

        <div
          style={{
            flexGrow: 1,
            minHeight: 0,
            display: 'flex',
            flexDirection: 'column',
            gap: 4,
            overflowY: 'scroll',
          }}
        >
          <For each={layersTopDown()}>
            {(layer) => {
              const active = () => ctrl().activeDoc()?.active_layer_id === layer.id
              return (
                <div
                  style={{
                    height: 30,
                    flexShrink: 0,
                    display: 'flex',
                    flexDirection: 'row',
                    alignItems: 'center',
                    gap: 4,
                    paddingLeft: 8,
                    paddingRight: 4,
                    borderRadius: 6,
                    backgroundColor: active() ? C.active : C.raised,
                    borderWidth: 1,
                    borderColor: active() ? C.accent : C.border,
                  }}
                >
                  <Button
                    testId={`layer-${layer.id}`}
                    onClick={() => ctrl().selectLayer(layer.id)}
                    style={{
                      flexGrow: 1,
                      minWidth: 0,
                      height: '100%',
                      display: 'flex',
                      alignItems: 'center',
                      cursor: 'pointer',
                    }}
                  >
                    <text
                      style={{
                        fontSize: 12,
                        fontFamily: FONT,
                        color: active() ? C.text : C.secondary,
                        opacity: layer.visible ? 1 : 0.45,
                      }}
                    >
                      {layer.name}
                    </text>
                  </Button>
                  <Show when={active() || layer.blend_mode !== 'normal'}>
                    <Button
                      testId={`layer-blend-${layer.id}`}
                      aria-label={`Cycle blend mode for ${layer.name}`}
                      onClick={() => ctrl().cycleLayerBlendMode(layer.id)}
                      style={{
                        height: 18,
                        paddingLeft: 4,
                        paddingRight: 4,
                        borderRadius: 4,
                        display: 'flex',
                        alignItems: 'center',
                        backgroundColor: C.raised,
                        borderWidth: 1,
                        borderColor: C.border,
                        cursor: 'pointer',
                      }}
                    >
                      <text style={{ fontSize: 9, fontFamily: MONO, color: C.tertiary }}>
                        {layer.blend_mode.slice(0, 4)}
                      </text>
                    </Button>
                  </Show>
                  <IconButton
                    icon={layer.visible ? 'eye' : 'eyeOff'}
                    testId={`layer-vis-${layer.id}`}
                    ariaLabel={layer.visible ? `Hide ${layer.name}` : `Show ${layer.name}`}
                    size={22}
                    color={layer.visible ? C.secondary : C.ghost}
                    onClick={() => ctrl().toggleLayerVisible(layer.id)}
                  />
                  <IconButton
                    icon={layer.locked ? 'lock' : 'unlock'}
                    testId={`layer-lock-${layer.id}`}
                    ariaLabel={layer.locked ? `Unlock ${layer.name}` : `Lock ${layer.name}`}
                    size={22}
                    weight={layer.locked ? 'bold' : 'regular'}
                    color={layer.locked ? C.accent : C.ghost}
                    onClick={() => ctrl().toggleLayerLocked(layer.id)}
                  />
                </div>
              )
            }}
          </For>
        </div>
      </div>
    </div>
  )
}
