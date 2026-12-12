/**
 * Local Unix domain socket IPC host & client bridge.
 *
 * Allows `pixic --mcp` to attach to a running GUI instance so agent tool calls
 * mutate the live GUI workspace and immediately repaint the canvas.
 */

import { existsSync, unlinkSync } from 'node:fs'
import { tmpdir } from 'node:os'
import path from 'node:path'

import type { ToolExecutor } from './server'

interface IpcRequest {
  id: number
  name: string
  args: Record<string, unknown>
}

interface IpcResponse {
  id: number
  ok: boolean
  result?: unknown
  error?: string
}

interface SocketState {
  buffer: string
  writeQueue: WriteQueue
}

const textEncoder = new TextEncoder()

interface WriteQueue {
  chunks: Uint8Array[]
  offset: number
}

function createWriteQueue(): WriteQueue {
  return { chunks: [], offset: 0 }
}

function flushWriteQueue(
  socket: { write: (data: Uint8Array) => number },
  queue: WriteQueue,
): void {
  while (queue.chunks.length > 0) {
    const head = queue.chunks[0]!
    const slice = queue.offset === 0 ? head : head.subarray(queue.offset)
    const written = socket.write(slice)
    if (written <= 0 && slice.length > 0) {
      return
    }
    if (written < slice.length) {
      queue.offset += written
      return
    }
    queue.chunks.shift()
    queue.offset = 0
  }
}

function enqueueLine(
  socket: { write: (data: Uint8Array) => number },
  queue: WriteQueue,
  line: string,
): void {
  const bytes = textEncoder.encode(line)
  if (queue.chunks.length === 0) {
    const written = socket.write(bytes)
    if (written >= bytes.length) return
    queue.chunks.push(bytes)
    queue.offset = Math.max(0, written)
    return
  }
  queue.chunks.push(bytes)
  flushWriteQueue(socket, queue)
}

export interface McpIpcServer {
  socketPath: string
  close: () => void
}

export interface ConnectedIpcExecutor {
  executor: ToolExecutor
  socketPath: string
  isConnected: () => boolean
  close: () => void
}

export function getDefaultIpcSocketPath(): string {
  const override = process.env.PIXIC_IPC_SOCKET?.trim()
  if (override) return override
  const uid = typeof process.getuid === 'function' ? process.getuid() : 'user'
  return path.join(tmpdir(), `pixic-ipc-${uid}.sock`)
}

async function isSocketAlive(socketPath: string, timeoutMs = 100): Promise<boolean> {
  if (!existsSync(socketPath)) return false
  return await new Promise<boolean>((resolve) => {
    let settled = false
    const finish = (alive: boolean) => {
      if (settled) return
      settled = true
      clearTimeout(timer)
      resolve(alive)
    }
    const timer = setTimeout(() => finish(false), timeoutMs)
    Bun.connect({
      unix: socketPath,
      socket: {
        open(socket) {
          socket.end()
          finish(true)
        },
        data() {},
        error() {
          finish(false)
        },
        connectError() {
          finish(false)
        },
      },
    }).catch(() => finish(false))
  })
}

export async function startMcpIpcServer(
  execute: ToolExecutor,
  socketPath = getDefaultIpcSocketPath(),
): Promise<McpIpcServer> {
  if (existsSync(socketPath)) {
    if (await isSocketAlive(socketPath)) {
      throw new Error(`IPC socket already active at ${socketPath}`)
    }
    try {
      unlinkSync(socketPath)
    } catch {
      // Ignore race if already removed.
    }
  }

  const decoder = new TextDecoder()
  const server = Bun.listen<SocketState>({
    unix: socketPath,
    socket: {
      open(socket) {
        socket.data = { buffer: '', writeQueue: createWriteQueue() }
      },
      data(socket, chunk) {
        socket.data.buffer += decoder.decode(chunk, { stream: true })
        let newlineIdx = socket.data.buffer.indexOf('\n')
        while (newlineIdx !== -1) {
          const line = socket.data.buffer.slice(0, newlineIdx).trim()
          socket.data.buffer = socket.data.buffer.slice(newlineIdx + 1)
          newlineIdx = socket.data.buffer.indexOf('\n')
          if (!line) continue

          void (async () => {
            let reqId = 0
            try {
              const req = JSON.parse(line) as IpcRequest
              reqId = req.id
              const result = await execute(req.name, req.args ?? {})
              const res: IpcResponse = { id: reqId, ok: true, result }
              enqueueLine(socket, socket.data.writeQueue, `${JSON.stringify(res)}\n`)
            } catch (err) {
              const message = err instanceof Error ? err.message : String(err)
              const res: IpcResponse = { id: reqId, ok: false, error: message }
              enqueueLine(socket, socket.data.writeQueue, `${JSON.stringify(res)}\n`)
            }
          })()
        }
      },
      drain(socket) {
        flushWriteQueue(socket, socket.data.writeQueue)
      },
      error(_socket, err) {
        console.error('[pixic-ipc] socket error:', err)
      },
    },
  })

  let closed = false
  return {
    socketPath,
    close() {
      if (closed) return
      closed = true
      server.stop(true)
      try {
        if (existsSync(socketPath)) unlinkSync(socketPath)
      } catch {
        // Ignore cleanup errors on shutdown.
      }
    },
  }
}

export async function tryConnectIpcExecutor(
  socketPath = getDefaultIpcSocketPath(),
  timeoutMs = 150,
): Promise<ConnectedIpcExecutor | null> {
  if (!existsSync(socketPath)) return null

  const decoder = new TextDecoder()
  let nextId = 1
  const pending = new Map<
    number,
    { resolve: (value: unknown) => void; reject: (err: Error) => void }
  >()

  return await new Promise<ConnectedIpcExecutor | null>((resolveConnect) => {
    let connected = false
    let alive = false
    let settled = false
    let buffer = ''
    const clientWriteQueue = createWriteQueue()

    const rejectAll = (err: Error) => {
      for (const entry of pending.values()) {
        entry.reject(err)
      }
      pending.clear()
    }

    const timer = setTimeout(() => {
      if (!settled) {
        settled = true
        resolveConnect(null)
      }
    }, timeoutMs)

    Bun.connect({
      unix: socketPath,
      socket: {
        open(socket) {
          connected = true
          if (settled) {
            socket.end()
            return
          }
          alive = true
          settled = true
          clearTimeout(timer)

          const executor: ToolExecutor = (name, args) => {
            return new Promise((resolve, reject) => {
              if (!alive) {
                reject(new Error('Disconnected from pixic GUI IPC socket'))
                return
              }
              const id = nextId++
              pending.set(id, { resolve, reject })
              const req: IpcRequest = { id, name, args: args ?? {} }
              try {
                enqueueLine(socket, clientWriteQueue, `${JSON.stringify(req)}\n`)
              } catch (err) {
                pending.delete(id)
                reject(err instanceof Error ? err : new Error(String(err)))
              }
            })
          }

          resolveConnect({
            executor,
            socketPath,
            isConnected: () => alive,
            close() {
              alive = false
              rejectAll(new Error('IPC client closed'))
              socket.end()
            },
          })
        },
        drain(socket) {
          flushWriteQueue(socket, clientWriteQueue)
        },
        data(_socket, chunk) {
          buffer += decoder.decode(chunk, { stream: true })
          let newlineIdx = buffer.indexOf('\n')
          while (newlineIdx !== -1) {
            const line = buffer.slice(0, newlineIdx).trim()
            buffer = buffer.slice(newlineIdx + 1)
            newlineIdx = buffer.indexOf('\n')
            if (!line) continue
            try {
              const res = JSON.parse(line) as IpcResponse
              const entry = pending.get(res.id)
              if (!entry) continue
              pending.delete(res.id)
              if (res.ok) {
                entry.resolve(res.result)
              } else {
                entry.reject(new Error(res.error ?? 'IPC tool error'))
              }
            } catch {
              // Ignore malformed response lines.
            }
          }
        },
        close() {
          alive = false
          if (!settled) {
            settled = true
            clearTimeout(timer)
            resolveConnect(null)
          }
          rejectAll(new Error('Disconnected from pixic GUI IPC socket'))
        },
        error(_socket, err) {
          alive = false
          if (!connected && !settled) {
            settled = true
            clearTimeout(timer)
            resolveConnect(null)
            return
          }
          rejectAll(err instanceof Error ? err : new Error(String(err)))
        },
        connectError() {
          alive = false
          if (!settled) {
            settled = true
            clearTimeout(timer)
            resolveConnect(null)
          }
        },
      },
    }).catch(() => {
      if (!settled) {
        settled = true
        clearTimeout(timer)
        resolveConnect(null)
      }
    })
  })
}
