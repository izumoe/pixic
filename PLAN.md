# project spec: mcp-native pixel editor (pixic)

desktop-only pixel art editor with strict indexed color, multi-tab documents, a rust core via `napi-rs`, and a `@gpuix/solid` + `@gpuix/native` ui.

---

## 1. stack & ownership (what goes where)

```text
External Agent (mew / Claude Code / Cursor)
   │  JSON-RPC 2.0 (stdio)
   ▼
pixic --mcp (Bun CLI entrypoint)
   ├── if GUI socket is live ──► Unix domain socket ──► Running pixic GUI (Bun)
   └── if no GUI is running  ─────────────────────────► Local pixic-napi instance
                                                              │
                                                              ▼
┌─────────────────────────────────────────────────────────────────────────┐
│ Bun Desktop Process (dist/pixic)                                        │
│                                                                         │
│  @gpuix/solid UI (tabs, tools, palette, timeline, shortcuts)            │
│    ├── <img> viewport ◄── setImagePixels(w, h, bgraBuf, {format:'bgra'})│
│    └── pointer/key/command dispatch ──► pixic-napi (WorkspaceEngine)    │
│                                              │                          │
│                                              ▼                          │
│                                    crates/pixic-core (Rust)             │
│                                     - Workspace & SpriteDocuments       │
│                                     - Undo/redo CommandBatch stack      │
│                                     - Pixel math & BGRA compositor      │
│                                     - Project JSON / PNG codec (.ase M3)│
│                                     - MCP tool handlers & ASCII codec   │
└─────────────────────────────────────────────────────────────────────────┘
```

### boundary decisions

* **desktop only (`@gpuix/solid` + `@gpuix/native`):** targets macOS/desktop via Bun (`bun run dev` and `bun run build` -> `dist/pixic`). browser Wasm (`web.ts` / `index.html`) is out of scope for the editor.
* **rust core via `napi-rs` (`crates/pixic-core` + `crates/pixic-napi`):**
  * `pixic-core` is a pure Rust library crate (testable directly with `cargo test`) that owns all document state, indexed pixel buffers, undo/redo history, pixel math, BGRA viewport compositing, PNG encoding, and MCP tool semantics.
  * `pixic-napi` is a thin `napi-rs` cdylib exposing `WorkspaceEngine` to Bun as a native `.node` addon, bundled into `dist/pixic` by `build.ts` alongside `@gpuix/native`.
* **viewport rendering (`<img>` + `setImagePixels`):** `@gpuix/native` does not expose custom GPU shaders to JS, so `pixic-core` composites the visible viewport (checkerboard, nearest-neighbor zoom, onion skinning, 1px pixel grid above 400% zoom, symmetry guides, and agent focus border) directly into a viewport-sized `BGRA` `Buffer` (`bgra` skips GPUI's per-pixel swizzle) and pushes it to an `<img>` element via `setImagePixels`.
* **ipc & mcp framing in bun (`src/mcp/`):** Bun runs both the `--mcp` stdio JSON-RPC 2.0 loop and the GUI's local Unix domain socket listener (`Bun.listen` / `Bun.connect`). this keeps `pixic-core` synchronous and single-threaded without embedding a second async runtime (`tokio`) alongside GPUI's AppKit main-thread loop.
* **transaction grouping (human + agent co-editing):**
  * UI drags open a batch on `pointerdown` and commit on `pointerup`, collapsing pointer moves into one undo step.
  * MCP tools execute as atomic undoable transactions (`begin_batch` / `commit_batch` or single-call op arrays) so `cmd+z` / `ctrl+z` reverts an agent turn cleanly.
  * whenever an MCP call mutates the active tab over the socket, the GUI updates its Solid signals and repaints the `<img>` viewport immediately.

---

## 2. rust core data schema (`.ase`-ready)

strict indexed color keeps memory small (1 byte per pixel), makes LLM ASCII/RLE inspection exact, and matches `.ase` / `.aseprite` semantics so `.ase` import/export drops in cleanly in M3.

```rust
pub type DocId = u64;
pub type LayerId = u32;
pub type CelId = u64;
pub type PaletteIndex = u8; // 0 is always reserved for transparent

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq)]
pub struct Rgb8 {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

#[derive(Serialize, Deserialize, Clone)]
pub struct Palette {
    /// Index 0 is transparent; indices 1..=255 are active colors (stored with alpha in RGBA8 if needed later)
    pub colors: Vec<Rgb8>,
    /// Named color ramps (ordered palette indices) for shading ink & MCP ramps
    pub ramps: Vec<ColorRamp>,
}

#[derive(Serialize, Deserialize, Clone)]
pub struct ColorRamp {
    pub name: String,
    pub indices: Vec<PaletteIndex>,
}

#[derive(Clone)]
pub struct Cel {
    pub id: CelId,
    /// Bounding box offset within canvas (sparse storage)
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    /// Raw indexed pixels (length = width * height)
    pub data: Vec<PaletteIndex>,
    pub opacity: u8,
}

#[derive(Serialize, Deserialize, Clone)]
pub struct Layer {
    pub id: LayerId,
    pub name: String,
    pub visible: bool,
    pub locked: bool,
    pub opacity: u8,
    pub blend_mode: BlendMode,
    /// Maps frame_index -> CelId. Multiple frames sharing a CelId = Linked Cels.
    pub cels: BTreeMap<usize, CelId>,
}

#[derive(Serialize, Deserialize, Clone)]
pub struct FrameMeta {
    pub duration_ms: u16,
}

#[derive(Serialize, Deserialize, Clone)]
pub struct FrameTag {
    pub name: String,
    pub from_frame: usize,
    pub to_frame: usize,
    pub direction: LoopDirection, // Forward | Reverse | PingPong
}

pub struct SpriteDocument {
    pub id: DocId,
    pub file_path: Option<PathBuf>,
    pub dirty: bool,
    pub width: u32,
    pub height: u32,
    pub palette: Palette,
    pub layers: Vec<Layer>,
    pub cel_pool: HashMap<CelId, Cel>,
    pub frames: Vec<FrameMeta>,
    pub tags: Vec<FrameTag>,
    pub undo_stack: Vec<CommandBatch>,
    pub redo_stack: Vec<CommandBatch>,
}
```

### persistence roadmap

* **M1 / M2:** native `.pixic.json` project format (metadata + RLE/base64 cel payloads) and PNG export/import via the Rust `png` crate.
* **M3:** `.ase` / `.aseprite` binary reader/writer (header `0xA5E0`, layer chunk `0x2004`, zlib cel chunk `0x2005`, tags `0x2018`, palette `0x2019`) mapping directly onto `SpriteDocument` without schema changes.

---

## 3. viewport compositor (`pixic-core` -> `<img>` `BGRA`)

`pixic-core` renders a viewport buffer sized to the `<img>` panel (or logical pixel scale) and returns raw `BGRA` bytes over N-API:

1. **palette lookup:** index `0` falls through to procedural checkerboard; `1..=255` resolve through `palette.colors` with layer opacity and blend mode.
2. **nearest-neighbor zoom:** integer/fractional zoom maps screen `(px, py)` directly to canvas `(cx, cy)` for hard pixel edges at `100%` to `6400%`.
3. **onion skinning:** optional `prev_frame` (red tint) and `next_frame` (blue tint) composited at configurable alpha behind the active frame.
4. **overlays in the same pass:**
   * `1px` hairline pixel grid once zoom exceeds `400%`
   * symmetry guide lines (horizontal / vertical mirror axes)
   * **agent focus indicator:** highlighted border around the bounding rect of the most recent `mcp` `inspect` or `draw` call.

---

## 4. pixel-math algorithms (`pixic-core`)

* **pixel-perfect freehand:** 3-point sliding window `(p0, p1, p2)` during pointer drags; whenever `p0` and `p2` are 4-connected neighbors forming an L-corner with `p1`, drop `p1` before committing.
* **integer primitives:** Bresenham line, filled/stroked rect and ellipse, scanline flood fill, and `replace_index`.
* **shading ink:** given an active `ColorRamp` `[i_0, ..., i_n]`, painting over a pixel in that ramp steps to `i_{k+1}` (highlight) or `i_{k-1}` (shade).
* **1px outline fx (`sprite_fx_outline`):** adds a 1px outline of `color_index` around non-zero pixels (4- or 8-connected).
* **rotsprite (M3):** `8x` Scale2x/EPX upscale -> nearest-neighbor rotation around pivot -> `8x` center-pixel downsample.

---

## 5. mcp tool specifications

all tools accept an optional `doc_id` (defaulting to the currently focused tab).

| tool name | parameters | behavior & output |
| --- | --- | --- |
| `workspace_list_docs` | none | returns open tabs (`doc_id`, filename, dimensions, active layer/frame). |
| `sprite_get_info` | `doc_id?` | returns canvas size, full palette table (`index -> hex`), color ramps, layer tree, frame count, and tags. |
| `sprite_inspect` | `doc_id?`, `layer_id`, `frame`, `rect?: {x,y,w,h}` | returns an ASCII-art grid + single-char legend for the region (or RLE rows for large canvases) so an agent can read exact pixels without token bloat. |
| `sprite_draw_ascii` | `doc_id?`, `layer_id`, `frame`, `x`, `y`, `legend: Record<char, u8>`, `rows: string[]` | writes a multi-line ASCII sprite block into the target cel in one atomic undoable command. |
| `sprite_draw_ops` | `doc_id?`, `layer_id`, `frame`, `ops: DrawOp[]` | executes a batch of integer primitives (`pixel`, `line`, `rect`, `ellipse`, `flood_fill`, `replace_index`) inside a single undo transaction. |
| `sprite_fx_outline` | `doc_id?`, `layer_id`, `frame`, `color_index`, `connectivity: 4 \| 8` | generates a 1px pixel-art outline around non-zero pixels in the cel. |
| `sprite_manage_anim` | `doc_id?`, `action`, `frame?`, `tag?` | inserts/duplicates/deletes frames, links cels across frames, or defines named loop tags. |
| `sprite_render_png` | `doc_id?`, `frame?`, `scale: 1..16`, `show_grid: bool` | composites visible layers, nearest-neighbor upscales by `scale`, overlays optional grid/ruler, and returns base64 PNG for vision self-check. |

---

## 6. repo layout & milestones

```text
pixic/
├── Cargo.toml                 # Rust workspace (pixic-core + pixic-napi)
├── crates/
│   ├── pixic-core/            # Pure Rust engine (documents, undo, math, compositor, PNG, ASCII/MCP)
│   └── pixic-napi/            # napi-rs binding exposing WorkspaceEngine + Buffer outputs
├── native/                    # Built .node addon + JS/TS loader wrapper
├── src/
│   ├── mcp/
│   │   ├── server.ts          # Stdio JSON-RPC 2.0 MCP server (--mcp)
│   │   └── ipc.ts             # Local Unix domain socket host/client bridge
│   └── ui/                    # SolidJS components (App, Viewport, Tabs, Palette, Timeline, Tools)
├── app.tsx                    # Desktop entrypoint (GUI mode vs --mcp mode)
├── app.test.tsx               # @gpuix/solid/testing + bun test suite
├── build.ts                   # Bundles app.tsx + @gpuix/native + pixic-napi into dist/pixic
├── bunfig.toml                # @gpuix/solid/preload for bun & bun test
├── screenshot.ts              # Automation screenshot check
└── PLAN.md
```

### milestones

1. **m1 — rust core + napi bridge + headless mcp cli**
   * scaffold Cargo workspace (`crates/pixic-core`, `crates/pixic-napi`) and wire `napi-rs` build script.
   * implement `SpriteDocument`, undo/redo `CommandBatch`, pixel primitives, ASCII inspect/draw, `BGRA` compositor, `.pixic.json` save/load, and `sprite_render_png`.
   * implement `src/mcp/server.ts` (`--mcp` stdio) and verify with `cargo test` + a headless `bun test` where an MCP client draws, inspects, undoes, and renders a 16x16 sprite.
2. **m2 — `@gpuix/solid` editor shell + live gui/mcp sync**
   * replace the starter todo UI in `app.tsx` with multi-tab editor shell, `<img>` `setImagePixels` viewport (zoom/pan, checkerboard, pixel grid, agent focus rect), brush/eraser/fill/eyedropper tools, palette swatch grid, layer list, and undo/redo shortcuts.
   * wire `src/mcp/ipc.ts` Unix socket so `pixic --mcp` attaches to the running GUI and repaints the live canvas as an agent edits.
   * verify via `app.test.tsx` (`createTestRoot` + `connectTest`), `bun run build` (`dist/pixic`), and `screenshot.ts`.
3. **m3 — animation, advanced pixel math & `.ase` parity**
   * timeline matrix UI (frames x layers, linked cel badges, loop tags), shader-free compositor onion skinning, pixel-perfect freehand toggle, shading ink over `ColorRamp`, and RotSprite rotation.
   * `.ase` / `.aseprite` binary import/export + PNG sprite sheet & JSON metadata export.
