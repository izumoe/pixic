import { For } from 'solid-js'
import { Button } from '@gpuix/solid'

import { Icon, IconButton } from './Icon'
import type { EditorController } from './store'
import { C, MONO, type IconName, type ToolId } from './tokens'

const TOOL_ITEMS: Array<{ id: ToolId; label: string; key: string; icon: IconName }> = [
  { id: 'brush', label: 'Brush', key: 'B', icon: 'brush' },
  { id: 'eraser', label: 'Eraser', key: 'E', icon: 'eraser' },
  { id: 'fill', label: 'Fill', key: 'G', icon: 'fill' },
  { id: 'eyedropper', label: 'Eyedropper', key: 'I', icon: 'eyedropper' },
]

export function Tools(props: { controller: EditorController }) {
  const ctrl = () => props.controller

  return (
    <div
      style={{
        width: 48,
        flexShrink: 0,
        height: '100%',
        display: 'flex',
        flexDirection: 'column',
        alignItems: 'center',
        paddingTop: 10,
        paddingBottom: 10,
        gap: 6,
        backgroundColor: C.panel,
        borderRightWidth: 1,
        borderColor: C.border,
        userSelect: 'none',
      }}
    >
      <For each={TOOL_ITEMS}>
        {(item) => {
          const active = () => ctrl().tool() === item.id
          return (
            <Button
              testId={`tool-${item.id}`}
              aria-label={`${item.label} (${item.key})`}
              onClick={() => ctrl().setTool(item.id)}
              style={{
                width: 36,
                height: 36,
                borderRadius: 8,
                display: 'flex',
                flexDirection: 'column',
                alignItems: 'center',
                justifyContent: 'center',
                cursor: 'pointer',
                backgroundColor: active() ? C.active : undefined,
                borderWidth: 1,
                borderColor: active() ? C.accent : 'transparent',
                hover: active() ? undefined : { backgroundColor: C.hover },
              }}
            >
              <Icon
                name={item.icon}
                size={20}
                weight={active() ? 'bold' : 'regular'}
                color={active() ? C.accent : C.secondary}
              />
            </Button>
          )
        }}
      </For>

      <div style={{ width: 24, height: 1, backgroundColor: C.border, marginTop: 2, marginBottom: 2 }} />

      <IconButton
        icon="pixelPerfect"
        testId="toggle-pixel-perfect"
        ariaLabel="Toggle pixel-perfect freehand (P)"
        size={30}
        active={ctrl().pixelPerfect()}
        onClick={() => ctrl().togglePixelPerfect()}
      />
      <IconButton
        icon="shading"
        testId="toggle-shading-ink"
        ariaLabel="Toggle shading ink (S)"
        size={30}
        active={ctrl().shadingInk()}
        onClick={() => ctrl().toggleShadingInk()}
      />
      <IconButton
        icon="symmetryH"
        testId="toggle-symmetry-x"
        ariaLabel="Toggle horizontal symmetry (X)"
        size={30}
        active={ctrl().symmetryX()}
        onClick={() => ctrl().toggleSymmetryX()}
      />
      <IconButton
        icon="symmetryV"
        testId="toggle-symmetry-y"
        ariaLabel="Toggle vertical symmetry (Y)"
        size={30}
        active={ctrl().symmetryY()}
        onClick={() => ctrl().toggleSymmetryY()}
      />

      <div style={{ flexGrow: 1 }} />

      <IconButton
        icon="zoomIn"
        testId="zoom-in"
        ariaLabel="Zoom in"
        size={26}
        onClick={() => ctrl().zoomBy(1.5)}
      />
      <text style={{ fontSize: 10, fontFamily: MONO, color: C.tertiary }}>
        {`${Math.round(ctrl().zoom() * 100)}%`}
      </text>
      <IconButton
        icon="zoomOut"
        testId="zoom-out"
        ariaLabel="Zoom out"
        size={26}
        onClick={() => ctrl().zoomBy(1 / 1.5)}
      />
      <IconButton
        icon="fit"
        testId="zoom-fit"
        ariaLabel="Fit canvas"
        size={26}
        onClick={() => ctrl().fitCanvasToViewport()}
      />
    </div>
  )
}
