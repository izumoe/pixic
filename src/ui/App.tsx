import { onCleanup } from 'solid-js'

import { Sidebar } from './Sidebar'
import { Tabs } from './Tabs'
import { Timeline } from './Timeline'
import { Tools } from './Tools'
import { Viewport } from './Viewport'
import { createEditorController, type EditorController } from './store'
import { C } from './tokens'

export function PixicApp(props: { controller?: EditorController; onCleanup?: () => void }) {
  const controller = props.controller ?? createEditorController()

  onCleanup(() => {
    controller.dispose()
    props.onCleanup?.()
  })

  return (
    <div
      testId="pixic-root"
      tabIndex={0}
      autoFocus
      onKeyDown={(event) => controller.handleKeyDown(event)}
      onKeyUp={(event) => controller.handleKeyUp(event)}
      style={{
        width: '100%',
        height: '100%',
        display: 'flex',
        flexDirection: 'column',
        backgroundColor: C.shell,
      }}
    >
      <Tabs controller={controller} />
      <div
        style={{
          flexGrow: 1,
          minHeight: 0,
          display: 'flex',
          flexDirection: 'row',
        }}
      >
        <Tools controller={controller} />
        <Viewport controller={controller} />
        <Sidebar controller={controller} />
      </div>
      <Timeline controller={controller} />
    </div>
  )
}
