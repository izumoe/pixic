/**
 * pixic desktop pixel editor & headless MCP entrypoint.
 *
 * Desktop GUI:  bun run dev
 * MCP stdio:    bun run mcp  (or ./dist/pixic --mcp)
 * Binary:       bun run build && ./dist/pixic
 */

import { render } from '@gpuix/solid'

import { startMcpIpcServer, type McpIpcServer } from './src/mcp/ipc'
import { PixicApp } from './src/ui/App'
import { createEditorController } from './src/ui/store'

export { PixicApp } from './src/ui/App'
export { createEditorController, type EditorController } from './src/ui/store'

const isEntryPoint =
  typeof Bun !== 'undefined'
    ? Bun.isStandaloneExecutable || Bun.main === import.meta.path
    : typeof window !== 'undefined'

if (isEntryPoint) {
  if (typeof process !== 'undefined' && process.argv.includes('--mcp')) {
    const { runMcpStdio } = await import('./src/mcp/server')
    await runMcpStdio()
  } else {
    const controller = createEditorController()
    let ipcServer: McpIpcServer | null = null

    try {
      ipcServer = await startMcpIpcServer((name, args) => controller.handleMcpToolCall(name, args))
    } catch (err) {
      // Non-fatal if another GUI instance already owns the IPC socket.
      console.warn('[pixic] IPC listener skipped:', err instanceof Error ? err.message : String(err))
    }

    const cleanup = () => {
      ipcServer?.close()
      ipcServer = null
    }
    if (typeof process !== 'undefined') {
      process.once('exit', cleanup)
      process.once('SIGINT', () => {
        cleanup()
        process.exit(0)
      })
      process.once('SIGTERM', () => {
        cleanup()
        process.exit(0)
      })
    }

    render(() => <PixicApp controller={controller} onCleanup={cleanup} />, {
      title: 'pixic',
      width: 1120,
      height: 740,
      minWidth: 820,
      minHeight: 540,
      titlebarTransparent: true,
      windowBackground: 'blurred',
      trafficLightX: 16,
      trafficLightY: 13,
      onKeyDown: (event) => controller.handleKeyDown(event),
      onKeyUp: (event) => controller.handleKeyUp(event),
      // Agent checks need real GPU paint, not control of the user's keyboard.
      focus: typeof process === 'undefined' || process.env.GPUIX_BACKGROUND !== '1',
    })
  }
}
