use std::collections::{BTreeMap, HashMap};
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::error::Result;
use crate::model::{
    Cel, CelId, DocId, FrameMeta, FrameTag, Layer, LayerId, Palette, SpriteDocument,
};

#[derive(Debug, Serialize, Deserialize)]
struct SerializedCel {
    id: CelId,
    x: i32,
    y: i32,
    width: u32,
    height: u32,
    opacity: u8,
    /// RLE pairs: `[count, palette_index, ...]` flattened.
    rle: Vec<u32>,
}

#[derive(Debug, Serialize, Deserialize)]
struct ProjectFileV1 {
    version: u32,
    name: String,
    width: u32,
    height: u32,
    palette: Palette,
    layers: Vec<Layer>,
    cels: Vec<SerializedCel>,
    frames: Vec<FrameMeta>,
    tags: Vec<FrameTag>,
    active_layer_id: LayerId,
    active_frame: usize,
}

fn encode_rle(data: &[u8]) -> Vec<u32> {
    if data.is_empty() {
        return Vec::new();
    }
    let mut out = Vec::new();
    let mut cur = data[0];
    let mut run = 1u32;
    for &b in &data[1..] {
        if b == cur {
            run += 1;
        } else {
            out.push(run);
            out.push(cur as u32);
            cur = b;
            run = 1;
        }
    }
    out.push(run);
    out.push(cur as u32);
    out
}

fn decode_rle(rle: &[u32], expected_len: usize) -> Vec<u8> {
    let mut out = Vec::with_capacity(expected_len);
    for pair in rle.chunks_exact(2) {
        let count = pair[0] as usize;
        let val = pair[1] as u8;
        let remaining = expected_len.saturating_sub(out.len());
        let take = count.min(remaining);
        out.resize(out.len() + take, val);
    }
    if out.len() < expected_len {
        out.resize(expected_len, 0);
    }
    out
}

impl SpriteDocument {
    pub fn to_project_json(&self) -> Result<String> {
        let mut cels: Vec<SerializedCel> = self
            .cel_pool
            .values()
            .map(|c| SerializedCel {
                id: c.id,
                x: c.x,
                y: c.y,
                width: c.width,
                height: c.height,
                opacity: c.opacity,
                rle: encode_rle(&c.data),
            })
            .collect();
        cels.sort_by_key(|c| c.id);

        let file = ProjectFileV1 {
            version: 1,
            name: self.name.clone(),
            width: self.width,
            height: self.height,
            palette: self.palette.clone(),
            layers: self.layers.clone(),
            cels,
            frames: self.frames.clone(),
            tags: self.tags.clone(),
            active_layer_id: self.active_layer_id,
            active_frame: self.active_frame,
        };
        Ok(serde_json::to_string_pretty(&file)?)
    }

    pub fn from_project_json(doc_id: DocId, json: &str) -> Result<Self> {
        let file: ProjectFileV1 = serde_json::from_str(json)?;
        let mut doc = SpriteDocument::new(doc_id, file.name, file.width, file.height)?;
        doc.palette = file.palette;
        doc.layers = file.layers;
        doc.frames = if file.frames.is_empty() {
            vec![FrameMeta::default()]
        } else {
            file.frames
        };
        doc.tags = file.tags;
        doc.active_layer_id = file.active_layer_id;
        doc.active_frame = file.active_frame.min(doc.frames.len().saturating_sub(1));

        let mut cel_pool = HashMap::new();
        let mut max_cel_id = 0u64;
        for sc in file.cels {
            max_cel_id = max_cel_id.max(sc.id);
            let expected = (sc.width as usize).saturating_mul(sc.height as usize);
            cel_pool.insert(
                sc.id,
                Cel {
                    id: sc.id,
                    x: sc.x,
                    y: sc.y,
                    width: sc.width,
                    height: sc.height,
                    data: decode_rle(&sc.rle, expected),
                    opacity: sc.opacity,
                },
            );
        }
        doc.cel_pool = cel_pool;
        doc.next_cel_id = max_cel_id + 1;
        doc.next_layer_id = doc.layers.iter().map(|l| l.id).max().unwrap_or(0) + 1;
        if doc.layers.is_empty() {
            doc.layers.push(Layer {
                id: 1,
                name: "Layer 1".to_string(),
                visible: true,
                locked: false,
                opacity: 255,
                blend_mode: crate::model::BlendMode::Normal,
                cels: BTreeMap::new(),
            });
            doc.active_layer_id = 1;
            doc.next_layer_id = 2;
        }
        Ok(doc)
    }

    pub fn save_to_path(&mut self, path: impl AsRef<Path>) -> Result<()> {
        let path_ref = path.as_ref();
        if let Some(parent) = path_ref.parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent)?;
            }
        }
        let ext = path_ref
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_ascii_lowercase());
        if matches!(ext.as_deref(), Some("ase") | Some("aseprite")) {
            let bytes = self.to_ase_bytes()?;
            std::fs::write(path_ref, bytes)?;
        } else {
            let json = self.to_project_json()?;
            std::fs::write(path_ref, json)?;
        }
        self.file_path = Some(path_ref.to_path_buf());
        self.dirty = false;
        Ok(())
    }

    pub fn load_from_path(doc_id: DocId, path: impl AsRef<Path>) -> Result<Self> {
        let path_ref = path.as_ref();
        let bytes = std::fs::read(path_ref)?;
        let ext = path_ref
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_ascii_lowercase());
        let mut doc = if matches!(ext.as_deref(), Some("ase") | Some("aseprite"))
            || crate::ase::is_ase_bytes(&bytes)
        {
            let name = path_ref
                .file_stem()
                .and_then(|s| s.to_str())
                .filter(|s| !s.is_empty())
                .unwrap_or("sprite");
            Self::from_ase_bytes(doc_id, name, &bytes)?
        } else {
            let json = std::str::from_utf8(&bytes)
                .map_err(|e| crate::error::PixicError::InvalidArgument(e.to_string()))?;
            Self::from_project_json(doc_id, json)?
        };
        doc.file_path = Some(path_ref.to_path_buf());
        doc.dirty = false;
        Ok(doc)
    }
}
