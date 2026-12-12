import { For, Show } from 'solid-js'
import { Button, useGpuix } from '@gpuix/solid'

import { Icon, IconButton } from './Icon'
import type { EditorController } from './store'
import { C, FONT, MONO, TITLEBAR_CLEARANCE } from './tokens'

export function Tabs(props: { controller: EditorController }) {
  const gpuix = useGpuix()
  const ctrl = () => props.controller

  const handleOpen = async () => {
    const renderer = gpuix?.renderer
    if (!renderer || typeof renderer.promptForPaths !== 'function') return
    const paths = await renderer.promptForPaths({
      files: true,
      multiple: false,
      prompt: 'Open Sprite',
    })
    if (paths && paths.length > 0 && paths[0]) {
      try {
        ctrl().openDocPath(paths[0])
      } catch (err) {
        ctrl().setStatusMessage(err instanceof Error ? err.message : String(err))
      }
    }
  }

  const handleSave = () => {
    const doc = ctrl().activeDoc()
    if (!doc) return
    try {
      const target = doc.file_path ?? `${doc.name}.pixic.json`
      ctrl().saveDocPath(target)
    } catch (err) {
      ctrl().setStatusMessage(err instanceof Error ? err.message : String(err))
    }
  }

  const handleExportSheet = () => {
    const doc = ctrl().activeDoc()
    if (!doc) return
    try {
      ctrl().exportSpriteSheet()
    } catch (err) {
      ctrl().setStatusMessage(err instanceof Error ? err.message : String(err))
    }
  }

  return (
    <div
      style={{
        height: 44,
        flexShrink: 0,
        display: 'flex',
        flexDirection: 'row',
        alignItems: 'center',
        gap: 8,
        paddingLeft: TITLEBAR_CLEARANCE,
        paddingRight: 12,
        backgroundColor: C.panel,
        borderBottomWidth: 1,
        borderColor: C.border,
        userSelect: 'none',
      }}
    >
      <div
        style={{
          display: 'flex',
          flexDirection: 'row',
          alignItems: 'center',
          gap: 6,
          paddingRight: 8,
        }}
      >
        <div
          style={{
            width: 8,
            height: 8,
            borderRadius: 2,
            backgroundColor: C.accent,
          }}
        />
        <text style={{ fontSize: 13, fontWeight: 600, fontFamily: FONT, color: C.text }}>
          pixic
        </text>
      </div>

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
        <For each={ctrl().docs()}>
          {(doc) => {
            const active = () => ctrl().activeDoc()?.doc_id === doc.doc_id
            return (
              <div
                style={{
                  height: 28,
                  display: 'flex',
                  flexDirection: 'row',
                  alignItems: 'center',
                  gap: 6,
                  paddingLeft: 10,
                  paddingRight: 6,
                  borderRadius: 6,
                  backgroundColor: active() ? C.raised : undefined,
                  borderWidth: 1,
                  borderColor: active() ? C.borderStrong : 'transparent',
                  hover: active() ? undefined : { backgroundColor: C.hover },
                }}
              >
                <Button
                  testId={`tab-${doc.doc_id}`}
                  onClick={() => ctrl().selectDoc(doc.doc_id)}
                  style={{
                    display: 'flex',
                    flexDirection: 'row',
                    alignItems: 'center',
                    gap: 6,
                    cursor: 'pointer',
                  }}
                >
                  <text
                    style={{
                      fontSize: 12,
                      fontFamily: FONT,
                      color: active() ? C.text : C.secondary,
                    }}
                  >
                    {doc.dirty ? `${doc.name}*` : doc.name}
                  </text>
                  <text
                    style={{
                      fontSize: 10,
                      fontFamily: MONO,
                      color: C.ghost,
                    }}
                  >
                    {`${doc.width}x${doc.height}`}
                  </text>
                </Button>
                <Show when={ctrl().docs().length > 1}>
                  <Button
                    testId={`close-tab-${doc.doc_id}`}
                    aria-label={`Close ${doc.name}`}
                    onClick={() => ctrl().closeDoc(doc.doc_id)}
                    style={{
                      width: 16,
                      height: 16,
                      borderRadius: 4,
                      display: 'flex',
                      alignItems: 'center',
                      justifyContent: 'center',
                      cursor: 'pointer',
                      hover: { backgroundColor: C.active },
                    }}
                  >
                    <Icon name="close" size={12} color={C.tertiary} />
                  </Button>
                </Show>
              </div>
            )
          }}
        </For>

        <IconButton
          icon="plus"
          testId="new-doc"
          ariaLabel="New 16x16 sprite"
          size={26}
          onClick={() => ctrl().createNewDoc(16, 16)}
        />
      </div>

      <div style={{ display: 'flex', flexDirection: 'row', alignItems: 'center', gap: 4 }}>
        <IconButton
          icon="undo"
          testId="undo-btn"
          ariaLabel="Undo"
          disabled={!ctrl().activeDoc()?.can_undo}
          onClick={() => ctrl().undo()}
        />
        <IconButton
          icon="redo"
          testId="redo-btn"
          ariaLabel="Redo"
          disabled={!ctrl().activeDoc()?.can_redo}
          onClick={() => ctrl().redo()}
        />
        <div style={{ width: 1, height: 16, backgroundColor: C.border, marginLeft: 2, marginRight: 2 }} />
        <IconButton
          icon="grid"
          testId="toggle-grid"
          ariaLabel="Toggle pixel grid"
          active={ctrl().showGrid()}
          onClick={() => ctrl().toggleGrid()}
        />
        <IconButton
          icon="onion"
          testId="toggle-onion"
          ariaLabel="Toggle onion skin"
          active={ctrl().onionSkin()}
          onClick={() => ctrl().toggleOnionSkin()}
        />
        <IconButton
          icon="focus"
          testId="toggle-agent-focus"
          ariaLabel="Toggle agent focus rect"
          active={ctrl().showAgentFocus()}
          onClick={() => ctrl().toggleAgentFocus()}
        />
        <div style={{ width: 1, height: 16, backgroundColor: C.border, marginLeft: 2, marginRight: 2 }} />
        <IconButton
          icon="rotateCcw"
          testId="rotate-ccw"
          ariaLabel="RotSprite -15°"
          disabled={!ctrl().activeDoc()}
          onClick={() => ctrl().rotateCel(-15)}
        />
        <IconButton
          icon="rotateCw"
          testId="rotate-cw"
          ariaLabel="RotSprite +15°"
          disabled={!ctrl().activeDoc()}
          onClick={() => ctrl().rotateCel(15)}
        />
        <div style={{ width: 1, height: 16, backgroundColor: C.border, marginLeft: 2, marginRight: 2 }} />
        <IconButton
          icon="folder"
          testId="open-doc"
          ariaLabel="Open sprite (.pixic.json or .ase)"
          onClick={() => void handleOpen()}
        />
        <IconButton
          icon="save"
          testId="save-doc"
          ariaLabel="Save sprite"
          disabled={!ctrl().activeDoc()}
          onClick={handleSave}
        />
        <IconButton
          icon="export"
          testId="export-sheet"
          ariaLabel="Export PNG sprite sheet + JSON"
          disabled={!ctrl().activeDoc()}
          onClick={handleExportSheet}
        />
      </div>
    </div>
  )
}
