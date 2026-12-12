use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::command::{CommandBatch, UndoEntry};
use crate::error::{PixicError, Result};

pub type DocId = u64;
pub type LayerId = u32;
pub type CelId = u64;
pub type PaletteIndex = u8; // 0 is always reserved for transparent

#[derive(Debug, Serialize, Deserialize, Clone, Copy, PartialEq, Eq)]
pub struct Rgb8 {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

impl Rgb8 {
    pub const fn new(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b }
    }

    pub fn to_hex(self) -> String {
        format!("#{:02X}{:02X}{:02X}", self.r, self.g, self.b)
    }

    pub fn from_hex(s: &str) -> Result<Self> {
        let hex = s.strip_prefix('#').unwrap_or(s);
        if hex.len() != 6 {
            return Err(PixicError::InvalidColorHex(s.to_string()));
        }
        let r = u8::from_str_radix(&hex[0..2], 16)
            .map_err(|_| PixicError::InvalidColorHex(s.to_string()))?;
        let g = u8::from_str_radix(&hex[2..4], 16)
            .map_err(|_| PixicError::InvalidColorHex(s.to_string()))?;
        let b = u8::from_str_radix(&hex[4..6], 16)
            .map_err(|_| PixicError::InvalidColorHex(s.to_string()))?;
        Ok(Self { r, g, b })
    }
}

#[derive(Debug, Serialize, Deserialize, Clone, PartialEq, Eq)]
pub struct ColorRamp {
    pub name: String,
    pub indices: Vec<PaletteIndex>,
}

#[derive(Debug, Serialize, Deserialize, Clone, PartialEq, Eq)]
pub struct Palette {
    /// Index 0 is transparent sentinel; indices 1..=255 are active colors.
    pub colors: Vec<Rgb8>,
    /// Named color ramps (ordered palette indices) for shading ink & MCP ramps.
    pub ramps: Vec<ColorRamp>,
}

impl Default for Palette {
    fn default() -> Self {
        Self::pico16()
    }
}

impl Palette {
    /// 16-color pixel-art starter palette (index 0 = transparent sentinel + 1..=16 active).
    pub fn pico16() -> Self {
        let colors = vec![
            Rgb8::new(0, 0, 0),       // 0: transparent sentinel
            Rgb8::new(20, 12, 28),    // 1: deep ink
            Rgb8::new(68, 36, 52),    // 2: dark plum
            Rgb8::new(48, 52, 109),   // 3: deep slate
            Rgb8::new(78, 74, 78),    // 4: charcoal
            Rgb8::new(133, 76, 48),   // 5: umber
            Rgb8::new(52, 101, 36),   // 6: forest
            Rgb8::new(208, 70, 72),   // 7: crimson
            Rgb8::new(117, 113, 97),  // 8: warm gray
            Rgb8::new(89, 125, 206),  // 9: sky blue
            Rgb8::new(210, 125, 44),  // 10: amber
            Rgb8::new(133, 149, 161), // 11: silver
            Rgb8::new(109, 170, 44),  // 12: leaf green
            Rgb8::new(210, 170, 153), // 13: skin / peach
            Rgb8::new(109, 194, 202), // 14: cyan
            Rgb8::new(218, 212, 94),  // 15: gold
            Rgb8::new(222, 238, 214), // 16: cream white
        ];
        let ramps = vec![
            ColorRamp {
                name: "gray".to_string(),
                indices: vec![1, 4, 8, 11, 16],
            },
            ColorRamp {
                name: "warm".to_string(),
                indices: vec![2, 5, 7, 10, 13, 15],
            },
            ColorRamp {
                name: "cool".to_string(),
                indices: vec![3, 9, 14, 16],
            },
            ColorRamp {
                name: "green".to_string(),
                indices: vec![6, 12, 15],
            },
        ];
        Self { colors, ramps }
    }

    pub fn color_of(&self, index: PaletteIndex) -> Option<Rgb8> {
        if index == 0 {
            return None;
        }
        self.colors.get(index as usize).copied()
    }

    pub fn is_valid_draw_index(&self, index: PaletteIndex) -> bool {
        index == 0 || (index as usize) < self.colors.len()
    }
}

#[derive(Debug, Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum BlendMode {
    #[default]
    Normal,
    Multiply,
    Screen,
    Overlay,
    Darken,
    Lighten,
}

#[derive(Debug, Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum LoopDirection {
    #[default]
    Forward,
    Reverse,
    PingPong,
}

#[derive(Debug, Serialize, Deserialize, Clone, PartialEq, Eq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: u32,
    pub h: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cel {
    pub id: CelId,
    /// Bounding box offset within canvas (sparse storage).
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    /// Raw indexed pixels (length = width * height).
    pub data: Vec<PaletteIndex>,
    pub opacity: u8,
}

impl Cel {
    pub fn empty(id: CelId, x: i32, y: i32, width: u32, height: u32) -> Self {
        let len = (width as usize).saturating_mul(height as usize);
        Self {
            id,
            x,
            y,
            width,
            height,
            data: vec![0; len],
            opacity: 255,
        }
    }

    pub fn get_pixel(&self, cx: i32, cy: i32) -> PaletteIndex {
        if cx < self.x || cy < self.y {
            return 0;
        }
        let lx = (cx - self.x) as u32;
        let ly = (cy - self.y) as u32;
        if lx >= self.width || ly >= self.height {
            return 0;
        }
        self.data[(ly as usize) * (self.width as usize) + (lx as usize)]
    }

    pub fn set_pixel(&mut self, cx: i32, cy: i32, value: PaletteIndex) {
        if self.width == 0 || self.height == 0 {
            if value == 0 {
                return;
            }
            self.x = cx;
            self.y = cy;
            self.width = 1;
            self.height = 1;
            self.data = vec![value];
            return;
        }

        let right = self.x + self.width as i32;
        let bottom = self.y + self.height as i32;

        if cx >= self.x && cx < right && cy >= self.y && cy < bottom {
            let idx = ((cy - self.y) as usize) * (self.width as usize) + ((cx - self.x) as usize);
            self.data[idx] = value;
            return;
        }

        if value == 0 {
            // Painting transparent outside existing cel bounds is a no-op.
            return;
        }

        let new_x = self.x.min(cx);
        let new_y = self.y.min(cy);
        let new_right = right.max(cx + 1);
        let new_bottom = bottom.max(cy + 1);
        let new_w = (new_right - new_x) as u32;
        let new_h = (new_bottom - new_y) as u32;
        let mut new_data = vec![0u8; (new_w as usize) * (new_h as usize)];

        let dx = (self.x - new_x) as usize;
        let dy = (self.y - new_y) as usize;
        for row in 0..(self.height as usize) {
            let src_start = row * (self.width as usize);
            let dst_start = (row + dy) * (new_w as usize) + dx;
            new_data[dst_start..dst_start + (self.width as usize)]
                .copy_from_slice(&self.data[src_start..src_start + (self.width as usize)]);
        }

        let px_idx = ((cy - new_y) as usize) * (new_w as usize) + ((cx - new_x) as usize);
        new_data[px_idx] = value;

        self.x = new_x;
        self.y = new_y;
        self.width = new_w;
        self.height = new_h;
        self.data = new_data;
    }

    /// Shrinks the cel's bounding box tightly around non-zero pixels.
    /// Returns false if the cel is completely transparent.
    pub fn trim(&mut self) -> bool {
        if self.width == 0 || self.height == 0 {
            return false;
        }
        let mut min_x = u32::MAX;
        let mut min_y = u32::MAX;
        let mut max_x = 0u32;
        let mut max_y = 0u32;
        let mut any = false;

        for row in 0..self.height {
            for col in 0..self.width {
                if self.data[(row as usize) * (self.width as usize) + (col as usize)] != 0 {
                    any = true;
                    min_x = min_x.min(col);
                    min_y = min_y.min(row);
                    max_x = max_x.max(col);
                    max_y = max_y.max(row);
                }
            }
        }

        if !any {
            self.width = 0;
            self.height = 0;
            self.data.clear();
            return false;
        }

        let new_w = max_x - min_x + 1;
        let new_h = max_y - min_y + 1;
        if new_w == self.width && new_h == self.height && min_x == 0 && min_y == 0 {
            return true;
        }

        let mut new_data = vec![0u8; (new_w as usize) * (new_h as usize)];
        for row in 0..new_h {
            let src_start = ((min_y + row) as usize) * (self.width as usize) + (min_x as usize);
            let dst_start = (row as usize) * (new_w as usize);
            new_data[dst_start..dst_start + (new_w as usize)]
                .copy_from_slice(&self.data[src_start..src_start + (new_w as usize)]);
        }

        self.x += min_x as i32;
        self.y += min_y as i32;
        self.width = new_w;
        self.height = new_h;
        self.data = new_data;
        true
    }
}

#[derive(Debug, Serialize, Deserialize, Clone, PartialEq, Eq)]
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

#[derive(Debug, Serialize, Deserialize, Clone, PartialEq, Eq)]
pub struct FrameMeta {
    pub duration_ms: u16,
}

impl Default for FrameMeta {
    fn default() -> Self {
        Self { duration_ms: 100 }
    }
}

#[derive(Debug, Serialize, Deserialize, Clone, PartialEq, Eq)]
pub struct FrameTag {
    pub name: String,
    pub from_frame: usize,
    pub to_frame: usize,
    pub direction: LoopDirection,
}

#[derive(Debug, Clone)]
pub struct SpriteDocument {
    pub id: DocId,
    pub name: String,
    pub file_path: Option<PathBuf>,
    pub dirty: bool,
    pub width: u32,
    pub height: u32,
    pub palette: Palette,
    pub layers: Vec<Layer>,
    pub cel_pool: HashMap<CelId, Cel>,
    pub frames: Vec<FrameMeta>,
    pub tags: Vec<FrameTag>,
    pub active_layer_id: LayerId,
    pub active_frame: usize,
    pub undo_stack: Vec<CommandBatch>,
    pub redo_stack: Vec<CommandBatch>,
    pub active_batch: Option<CommandBatch>,
    pub last_agent_focus: Option<Rect>,
    pub revision: u64,
    pub(crate) next_layer_id: LayerId,
    pub(crate) next_cel_id: CelId,
}

impl SpriteDocument {
    pub fn new(id: DocId, name: impl Into<String>, width: u32, height: u32) -> Result<Self> {
        if width == 0 || height == 0 || width > 4096 || height > 4096 {
            return Err(PixicError::InvalidDimensions(width, height));
        }

        let layer = Layer {
            id: 1,
            name: "Layer 1".to_string(),
            visible: true,
            locked: false,
            opacity: 255,
            blend_mode: BlendMode::Normal,
            cels: BTreeMap::new(),
        };

        Ok(Self {
            id,
            name: name.into(),
            file_path: None,
            dirty: false,
            width,
            height,
            palette: Palette::default(),
            layers: vec![layer],
            cel_pool: HashMap::new(),
            frames: vec![FrameMeta::default()],
            tags: Vec::new(),
            active_layer_id: 1,
            active_frame: 0,
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            active_batch: None,
            last_agent_focus: None,
            revision: 0,
            next_layer_id: 2,
            next_cel_id: 1,
        })
    }

    pub fn layer(&self, layer_id: LayerId) -> Result<&Layer> {
        self.layers
            .iter()
            .find(|l| l.id == layer_id)
            .ok_or(PixicError::LayerNotFound(layer_id))
    }

    pub fn layer_mut(&mut self, layer_id: LayerId) -> Result<&mut Layer> {
        self.layers
            .iter_mut()
            .find(|l| l.id == layer_id)
            .ok_or(PixicError::LayerNotFound(layer_id))
    }

    pub fn validate_frame(&self, frame: usize) -> Result<()> {
        if frame >= self.frames.len() {
            return Err(PixicError::FrameOutOfRange(frame, self.frames.len()));
        }
        Ok(())
    }

    pub fn get_cel(&self, layer_id: LayerId, frame: usize) -> Result<Option<&Cel>> {
        self.validate_frame(frame)?;
        let layer = self.layer(layer_id)?;
        Ok(layer.cels.get(&frame).and_then(|cid| self.cel_pool.get(cid)))
    }

    pub fn get_pixel(&self, layer_id: LayerId, frame: usize, x: i32, y: i32) -> Result<PaletteIndex> {
        if x < 0 || y < 0 || x >= self.width as i32 || y >= self.height as i32 {
            return Ok(0);
        }
        Ok(self
            .get_cel(layer_id, frame)?
            .map(|c| c.get_pixel(x, y))
            .unwrap_or(0))
    }

    pub fn add_layer(&mut self, name: impl Into<String>) -> LayerId {
        let prev_layers = self.layers.clone();
        let prev_active = self.active_layer_id;
        let id = self.next_layer_id;
        self.next_layer_id += 1;
        self.layers.push(Layer {
            id,
            name: name.into(),
            visible: true,
            locked: false,
            opacity: 255,
            blend_mode: BlendMode::Normal,
            cels: BTreeMap::new(),
        });
        self.active_layer_id = id;
        self.record_entry(UndoEntry::LayersSnapshot {
            before: prev_layers,
            after: self.layers.clone(),
            before_active: prev_active,
            after_active: self.active_layer_id,
        });
        id
    }

    pub fn set_palette_color(&mut self, index: PaletteIndex, color: Rgb8) -> Result<()> {
        if index == 0 {
            return Err(PixicError::InvalidPaletteIndex(index));
        }
        let before = self.palette.clone();
        if (index as usize) >= self.palette.colors.len() {
            self.palette
                .colors
                .resize(index as usize + 1, Rgb8::new(0, 0, 0));
        }
        self.palette.colors[index as usize] = color;
        let after = self.palette.clone();
        self.record_entry(UndoEntry::PaletteSnapshot { before, after });
        Ok(())
    }

    /// Ensures the target `(layer_id, frame)` has a `Cel` in `cel_pool` and returns its `CelId`.
    /// Records cel creation in the active/implicit undo batch when newly allocated.
    pub(crate) fn ensure_cel(&mut self, layer_id: LayerId, frame: usize) -> Result<CelId> {
        self.validate_frame(frame)?;
        let locked = self.layer(layer_id)?.locked;
        if locked {
            return Err(PixicError::LayerLocked(layer_id));
        }
        if let Some(&cid) = self.layer(layer_id)?.cels.get(&frame) {
            return Ok(cid);
        }

        let cid = self.next_cel_id;
        self.next_cel_id += 1;
        let cel = Cel::empty(cid, 0, 0, 0, 0);
        self.cel_pool.insert(cid, cel);
        self.layer_mut(layer_id)?.cels.insert(frame, cid);
        Ok(cid)
    }

    pub fn pick_color(&self, frame: usize, x: i32, y: i32) -> Result<PaletteIndex> {
        self.validate_frame(frame)?;
        if !self.in_bounds(x, y) {
            return Ok(0);
        }
        for layer in self.layers.iter().rev() {
            if !layer.visible || layer.opacity == 0 {
                continue;
            }
            if let Some(&cid) = layer.cels.get(&frame) {
                if let Some(cel) = self.cel_pool.get(&cid) {
                    let idx = cel.get_pixel(x, y);
                    if idx != 0 {
                        return Ok(idx);
                    }
                }
            }
        }
        Ok(0)
    }

    pub fn set_active_layer(&mut self, layer_id: LayerId) -> Result<()> {
        let _ = self.layer(layer_id)?;
        self.active_layer_id = layer_id;
        Ok(())
    }

    pub fn set_active_frame(&mut self, frame: usize) -> Result<()> {
        self.validate_frame(frame)?;
        self.active_frame = frame;
        Ok(())
    }

    pub fn set_layer_visible(&mut self, layer_id: LayerId, visible: bool) -> Result<()> {
        self.layer_mut(layer_id)?.visible = visible;
        self.revision += 1;
        Ok(())
    }

    pub fn set_layer_locked(&mut self, layer_id: LayerId, locked: bool) -> Result<()> {
        self.layer_mut(layer_id)?.locked = locked;
        Ok(())
    }

    pub fn in_bounds(&self, x: i32, y: i32) -> bool {
        x >= 0 && y >= 0 && x < self.width as i32 && y < self.height as i32
    }
}
