# pixic

an API controllable pixel art editor for macOS

## Install (Homebrew, Apple Silicon)

```bash
brew install --cask izumoe/tap/pixic
```

This installs `/Applications/pixic.app` and links the `pixic` CLI on your `PATH`.

## MCP Server

Run `pixic --mcp` over stdio, or register it in `mcp.json`:

```json
{
  "mcpServers": {
    "pixic": {
      "command": "pixic",
      "args": ["--mcp"]
    }
  }
}
```

When the `pixic` desktop app is running, MCP calls automatically attach to the live GUI over its local Unix socket (or you can call `workspace_attach_gui` after launching the app).

## Development & Packaging

```bash
bun install
bun run build:native
bun run dev
```

Build the standalone binary and `dist/pixic.app` bundle (plus release zip):

```bash
bun run package:mac
```
