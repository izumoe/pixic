/**
 * MCP stdio server (JSON-RPC 2.0 over newline-delimited stdin/stdout).
 *
 * Runs headlessly against `WorkspaceEngine` by default, or forwards tool calls
 * through an injected `ToolExecutor` (used in M2 to bridge to a live GUI).
 */

import { WorkspaceEngine } from '../../native/index.cjs'
import {
  type ConnectedIpcExecutor,
  getDefaultIpcSocketPath,
  tryConnectIpcExecutor,
} from './ipc'

export interface McpToolDefinition {
  name: string
  description: string
  inputSchema: Record<string, unknown>
}

export type ToolExecutor = (name: string, args: Record<string, unknown>) => Promise<unknown> | unknown

export const MCP_TOOLS: McpToolDefinition[] = [
  {
    name: 'workspace_list_docs',
    description: 'List all open sprite documents in the workspace.',
    inputSchema: { type: 'object', properties: {}, additionalProperties: false },
  },
  {
    name: 'workspace_create_doc',
    description: 'Create a new indexed-color sprite document and make it active.',
    inputSchema: {
      type: 'object',
      properties: {
        name: { type: 'string' },
        width: { type: 'integer', minimum: 1, maximum: 4096 },
        height: { type: 'integer', minimum: 1, maximum: 4096 },
      },
      required: ['width', 'height'],
    },
  },
  {
    name: 'workspace_open_doc',
    description:
      'Open a .pixic.json or .ase/.aseprite sprite document from disk (focuses the existing tab if already open).',
    inputSchema: {
      type: 'object',
      properties: { path: { type: 'string' } },
      required: ['path'],
    },
  },
  {
    name: 'workspace_select_doc',
    description: 'Focus an open sprite document tab by doc_id.',
    inputSchema: {
      type: 'object',
      properties: { doc_id: { type: 'integer' } },
      required: ['doc_id'],
    },
  },
  {
    name: 'workspace_close_doc',
    description: 'Close an open sprite document tab (defaults to the active document).',
    inputSchema: {
      type: 'object',
      properties: { doc_id: { type: 'integer' } },
    },
  },
  {
    name: 'workspace_save_doc',
    description: 'Save a sprite document to disk as .pixic.json or .ase/.aseprite.',
    inputSchema: {
      type: 'object',
      properties: {
        doc_id: { type: 'integer' },
        path: { type: 'string' },
      },
    },
  },
  {
    name: 'workspace_attach_gui',
    description:
      'Attach this MCP session to a running pixic GUI instance, moving any open headless documents into the GUI by default.',
    inputSchema: {
      type: 'object',
      properties: {
        move_local_docs: { type: 'boolean', default: true },
      },
      additionalProperties: false,
    },
  },
  {
    name: 'sprite_get_info',
    description: 'Get canvas dimensions, palette table (index -> hex), ramps, layers, frames, and tags.',
    inputSchema: {
      type: 'object',
      properties: { doc_id: { type: 'integer' } },
    },
  },
  {
    name: 'sprite_inspect',
    description:
      'Inspect a layer/frame region as an ASCII-art grid + single-char legend (or RLE rows for large canvases).',
    inputSchema: {
      type: 'object',
      properties: {
        doc_id: { type: 'integer' },
        layer_id: { type: 'integer' },
        frame: { type: 'integer', minimum: 0 },
        rect: {
          type: 'object',
          properties: {
            x: { type: 'integer' },
            y: { type: 'integer' },
            w: { type: 'integer', minimum: 1 },
            h: { type: 'integer', minimum: 1 },
          },
          required: ['x', 'y', 'w', 'h'],
        },
        rle: { type: 'boolean' },
      },
    },
  },
  {
    name: 'sprite_draw_ascii',
    description:
      "Write an ASCII sprite block into a cel as a single atomic undoable command ('.' and ' ' default to 0/transparent if omitted from legend).",
    inputSchema: {
      type: 'object',
      properties: {
        doc_id: { type: 'integer' },
        layer_id: { type: 'integer' },
        frame: { type: 'integer', minimum: 0 },
        x: { type: 'integer', default: 0 },
        y: { type: 'integer', default: 0 },
        legend: {
          type: 'object',
          additionalProperties: { type: 'integer', minimum: 0, maximum: 255 },
        },
        rows: { type: 'array', items: { type: 'string' }, minItems: 1 },
      },
      required: ['legend', 'rows'],
    },
  },
  {
    name: 'sprite_draw_ops',
    description:
      'Execute a batch of integer pixel primitives (pixel, line, rect, ellipse, flood_fill, replace_index, shade) in one undo transaction.',
    inputSchema: {
      type: 'object',
      properties: {
        doc_id: { type: 'integer' },
        layer_id: { type: 'integer' },
        frame: { type: 'integer', minimum: 0 },
        ops: { type: 'array', items: { type: 'object' } },
      },
      required: ['ops'],
    },
  },
  {
    name: 'sprite_fx_outline',
    description: 'Generate a 1px pixel-art outline around non-zero pixels in the target cel.',
    inputSchema: {
      type: 'object',
      properties: {
        doc_id: { type: 'integer' },
        layer_id: { type: 'integer' },
        frame: { type: 'integer', minimum: 0 },
        color_index: { type: 'integer', minimum: 1, maximum: 255 },
        connectivity: { type: 'integer', enum: [4, 8] },
      },
      required: ['color_index'],
    },
  },
  {
    name: 'sprite_manage_anim',
    description: 'Insert, duplicate, or delete frames, link cels across frames, or manage loop tags.',
    inputSchema: {
      type: 'object',
      properties: {
        doc_id: { type: 'integer' },
        action: {
          type: 'string',
          enum: [
            'insert_frame',
            'duplicate_frame',
            'delete_frame',
            'link_cel',
            'set_frame_duration',
            'add_tag',
            'remove_tag',
          ],
        },
      },
      required: ['action'],
    },
  },
  {
    name: 'sprite_render_png',
    description:
      'Composite visible layers, nearest-neighbor upscale by 1..16, optionally overlay grid, and return a base64 PNG.',
    inputSchema: {
      type: 'object',
      properties: {
        doc_id: { type: 'integer' },
        frame: { type: 'integer', minimum: 0 },
        scale: { type: 'integer', minimum: 1, maximum: 16 },
        show_grid: { type: 'boolean' },
      },
    },
  },
  {
    name: 'sprite_undo',
    description: 'Undo the last command batch on the target document.',
    inputSchema: {
      type: 'object',
      properties: { doc_id: { type: 'integer' } },
    },
  },
  {
    name: 'sprite_redo',
    description: 'Redo the last undone command batch on the target document.',
    inputSchema: {
      type: 'object',
      properties: { doc_id: { type: 'integer' } },
    },
  },
  {
    name: 'sprite_begin_batch',
    description: 'Open an undo transaction batch so multiple tool calls collapse into one undo step.',
    inputSchema: {
      type: 'object',
      properties: {
        doc_id: { type: 'integer' },
        label: { type: 'string' },
      },
    },
  },
  {
    name: 'sprite_commit_batch',
    description: 'Commit the open undo transaction batch.',
    inputSchema: {
      type: 'object',
      properties: { doc_id: { type: 'integer' } },
    },
  },
  {
    name: 'sprite_fx_rotate',
    description: 'Rotate a cel using RotSprite (8x Scale2x/EPX upscale + nearest-neighbor rotation).',
    inputSchema: {
      type: 'object',
      properties: {
        doc_id: { type: 'integer' },
        layer_id: { type: 'integer' },
        frame: { type: 'integer', minimum: 0 },
        angle_deg: { type: 'number' },
      },
      required: ['angle_deg'],
    },
  },
  {
    name: 'sprite_export_sheet',
    description: 'Export all frames to a packed PNG sprite sheet and Aseprite-style JSON metadata.',
    inputSchema: {
      type: 'object',
      properties: {
        doc_id: { type: 'integer' },
        png_path: { type: 'string' },
        json_path: { type: 'string' },
        columns: { type: 'integer', minimum: 1 },
        padding: { type: 'integer', minimum: 0, maximum: 64 },
        scale: { type: 'integer', minimum: 1, maximum: 16 },
      },
    },
  },
]

export function createLocalExecutor(engine = new WorkspaceEngine()): ToolExecutor {
  return (name, args) => {
    const json = engine.callMcpTool(name, JSON.stringify(args ?? {}))
    return JSON.parse(json)
  }
}

interface JsonRpcRequest {
  jsonrpc?: string
  id?: string | number | null
  method: string
  params?: Record<string, unknown>
}

function makeError(id: string | number | null, code: number, message: string) {
  return { jsonrpc: '2.0', id, error: { code, message } }
}

export async function handleJsonRpcLine(
  rawLine: string,
  execute: ToolExecutor,
): Promise<string | null> {
  const trimmed = rawLine.trim()
  if (!trimmed) return null

  let req: JsonRpcRequest
  try {
    req = JSON.parse(trimmed)
  } catch (err) {
    return JSON.stringify(makeError(null, -32700, `Parse error: ${String(err)}`))
  }

  const hasId = req.id !== undefined && req.id !== null
  const id = req.id ?? null

  // Notifications have no id and expect no response.
  if (!hasId && req.method?.startsWith('notifications/')) {
    return null
  }

  try {
    switch (req.method) {
      case 'initialize':
        return JSON.stringify({
          jsonrpc: '2.0',
          id,
          result: {
            protocolVersion: '2024-11-05',
            capabilities: { tools: {} },
            serverInfo: { name: 'pixic', version: '0.1.0' },
          },
        })

      case 'ping':
        return JSON.stringify({ jsonrpc: '2.0', id, result: {} })

      case 'tools/list':
        return JSON.stringify({
          jsonrpc: '2.0',
          id,
          result: { tools: MCP_TOOLS },
        })

      case 'tools/call': {
        const params = (req.params ?? {}) as {
          name?: unknown
          arguments?: Record<string, unknown>
        }
        if (typeof params.name !== 'string' || !params.name) {
          return JSON.stringify(makeError(id, -32602, 'tools/call requires string params.name'))
        }
        try {
          const result = (await execute(params.name, params.arguments ?? {})) as Record<
            string,
            unknown
          >
          if (params.name === 'sprite_render_png' && typeof result?.base64 === 'string') {
            const { base64, mime_type, ...meta } = result
            return JSON.stringify({
              jsonrpc: '2.0',
              id,
              result: {
                content: [
                  {
                    type: 'image',
                    data: base64,
                    mimeType: typeof mime_type === 'string' ? mime_type : 'image/png',
                  },
                  {
                    type: 'text',
                    text: JSON.stringify(meta),
                  },
                ],
              },
            })
          }
          return JSON.stringify({
            jsonrpc: '2.0',
            id,
            result: {
              content: [{ type: 'text', text: JSON.stringify(result) }],
            },
          })
        } catch (err) {
          const message = err instanceof Error ? err.message : String(err)
          return JSON.stringify({
            jsonrpc: '2.0',
            id,
            result: {
              content: [{ type: 'text', text: message }],
              isError: true,
            },
          })
        }
      }

      default:
        if (!hasId) return null
        return JSON.stringify(makeError(id, -32601, `Method not found: ${req.method}`))
    }
  } catch (err) {
    if (!hasId) return null
    const message = err instanceof Error ? err.message : String(err)
    return JSON.stringify(makeError(id, -32603, message))
  }
}

interface LocalDocSummary {
  doc_id: number
  name: string
  file_path: string | null
  dirty: boolean
  focused: boolean
}

export async function createAutoExecutor(
  socketPath = getDefaultIpcSocketPath(),
  localEngine = new WorkspaceEngine(),
): Promise<{ execute: ToolExecutor; close: () => void; mode: 'ipc' | 'local' }> {
  let ipc: ConnectedIpcExecutor | null = await tryConnectIpcExecutor(socketPath)
  let attachedToIpc = ipc !== null

  const getLocalDocs = (): LocalDocSummary[] => {
    return JSON.parse(localEngine.listDocsJson()) as LocalDocSummary[]
  }

  const ensureIpc = async (): Promise<ConnectedIpcExecutor | null> => {
    if (ipc && ipc.isConnected()) return ipc
    ipc = await tryConnectIpcExecutor(socketPath)
    return ipc
  }

  const executeLocal = (name: string, args: Record<string, unknown>) => {
    const json = localEngine.callMcpTool(name, JSON.stringify(args ?? {}))
    return JSON.parse(json)
  }

  const attachGui = async (moveLocalDocs: boolean) => {
    if (attachedToIpc) {
      const conn = await ensureIpc()
      if (!conn) {
        throw new Error('No running pixic GUI found on IPC socket (relaunch pixic to reconnect)')
      }
      const list = (await conn.executor('workspace_list_docs', {})) as {
        docs: Array<{ doc_id: number; focused: boolean }>
      }
      const activeDoc = list.docs.find((d) => d.focused)
      return {
        mode: 'ipc' as const,
        attached: true,
        moved_docs: [] as Array<{ local_doc_id: number; gui_doc_id: number; name: string }>,
        active_doc_id: activeDoc?.doc_id ?? null,
        docs: list.docs,
      }
    }

    const localDocs = getLocalDocs()
    if (localDocs.length > 0 && !moveLocalDocs) {
      throw new Error(
        'Local headless documents are open; close them or pass move_local_docs: true to move them to the GUI',
      )
    }

    const conn = await ensureIpc()
    if (!conn) {
      throw new Error('No running pixic GUI found on IPC socket (launch pixic first)')
    }

    const movedDocs: Array<{ local_doc_id: number; gui_doc_id: number; name: string }> = []
    let focusedGuiDocId: number | null = null

    for (const localDoc of localDocs) {
      const json = localEngine.exportDocJson(localDoc.doc_id)
      const imported = (await conn.executor('workspace_import_json', {
        json,
        file_path: localDoc.file_path ?? undefined,
        dirty: localDoc.dirty,
      })) as { doc_id: number; name: string }
      movedDocs.push({
        local_doc_id: localDoc.doc_id,
        gui_doc_id: imported.doc_id,
        name: imported.name,
      })
      if (localDoc.focused) {
        focusedGuiDocId = imported.doc_id
      }
    }

    if (focusedGuiDocId !== null) {
      await conn.executor('workspace_select_doc', { doc_id: focusedGuiDocId })
    }

    // Only clear local docs and commit the mode switch once every import succeeds.
    for (const moved of movedDocs) {
      localEngine.closeDoc(moved.local_doc_id)
    }
    attachedToIpc = true

    const list = (await conn.executor('workspace_list_docs', {})) as {
      docs: Array<{ doc_id: number; focused: boolean }>
    }
    const activeDoc = list.docs.find((d) => d.focused)
    return {
      mode: 'ipc' as const,
      attached: true,
      moved_docs: movedDocs,
      active_doc_id: activeDoc?.doc_id ?? null,
      docs: list.docs,
    }
  }

  const execute: ToolExecutor = async (name, args) => {
    if (name === 'workspace_attach_gui') {
      return await attachGui(args?.move_local_docs !== false)
    }

    if (attachedToIpc) {
      const conn = await ensureIpc()
      if (!conn) {
        throw new Error('Disconnected from pixic GUI IPC socket (relaunch pixic to reconnect)')
      }
      return await conn.executor(name, args)
    }

    if (getLocalDocs().length === 0) {
      const conn = await ensureIpc()
      if (conn) {
        attachedToIpc = true
        return await conn.executor(name, args)
      }
    }

    return executeLocal(name, args)
  }

  return {
    execute,
    close: () => {
      ipc?.close()
      ipc = null
    },
    mode: attachedToIpc ? 'ipc' : 'local',
  }
}

export async function runMcpStdio(execute?: ToolExecutor): Promise<void> {
  const resolved = execute ? { execute, close: () => {} } : await createAutoExecutor()
  const decoder = new TextDecoder()
  let buffer = ''

  try {
    for await (const chunk of Bun.stdin.stream()) {
      buffer += decoder.decode(chunk, { stream: true })
      let newlineIndex = buffer.indexOf('\n')
      while (newlineIndex !== -1) {
        const line = buffer.slice(0, newlineIndex)
        buffer = buffer.slice(newlineIndex + 1)
        const response = await handleJsonRpcLine(line, resolved.execute)
        if (response !== null) {
          process.stdout.write(`${response}\n`)
        }
        newlineIndex = buffer.indexOf('\n')
      }
    }

    if (buffer.trim().length > 0) {
      const response = await handleJsonRpcLine(buffer, resolved.execute)
      if (response !== null) {
        process.stdout.write(`${response}\n`)
      }
    }
  } finally {
    resolved.close()
  }
}

if (import.meta.main) {
  await runMcpStdio()
}
