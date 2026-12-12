use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

use base64::Engine as _;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::anim::AnimAction;
use crate::error::{PixicError, Result};
use crate::math::DrawOp;
use crate::model::{
    BlendMode, DocId, FrameMeta, FrameTag, LayerId, PaletteIndex, Rect, SpriteDocument,
};
use crate::render::{
    composite_viewport_bgra, export_sprite_sheet, render_png_bytes, ViewportRenderOptions,
};

#[derive(Debug, Serialize, Clone)]
pub struct DocSummary {
    pub doc_id: DocId,
    pub name: String,
    pub file_path: Option<String>,
    pub dirty: bool,
    pub width: u32,
    pub height: u32,
    pub active_layer_id: LayerId,
    pub active_frame: usize,
    pub frame_count: usize,
    pub revision: u64,
    pub focused: bool,
}

#[derive(Debug, Serialize, Clone)]
pub struct LayerInfo {
    pub id: LayerId,
    pub name: String,
    pub visible: bool,
    pub locked: bool,
    pub opacity: u8,
    pub blend_mode: BlendMode,
    pub cels: BTreeMap<usize, u64>,
}

#[derive(Debug, Serialize, Clone)]
pub struct DocInfo {
    pub doc_id: DocId,
    pub name: String,
    pub file_path: Option<String>,
    pub dirty: bool,
    pub width: u32,
    pub height: u32,
    pub active_layer_id: LayerId,
    pub active_frame: usize,
    pub revision: u64,
    pub can_undo: bool,
    pub can_redo: bool,
    pub palette: BTreeMap<PaletteIndex, String>,
    pub ramps: Vec<crate::model::ColorRamp>,
    pub layers: Vec<LayerInfo>,
    pub frames: Vec<FrameMeta>,
    pub tags: Vec<FrameTag>,
}

#[derive(Debug, Default)]
pub struct Workspace {
    pub docs: BTreeMap<DocId, SpriteDocument>,
    pub active_doc_id: Option<DocId>,
    next_doc_id: DocId,
}

impl Workspace {
    pub fn new() -> Self {
        Self {
            docs: BTreeMap::new(),
            active_doc_id: None,
            next_doc_id: 1,
        }
    }

    pub fn create_doc(
        &mut self,
        name: impl Into<String>,
        width: u32,
        height: u32,
    ) -> Result<DocId> {
        let id = self.next_doc_id;
        self.next_doc_id += 1;
        let doc = SpriteDocument::new(id, name, width, height)?;
        self.docs.insert(id, doc);
        self.active_doc_id = Some(id);
        Ok(id)
    }

    pub fn open_doc_json(&mut self, json: &str) -> Result<DocId> {
        let id = self.next_doc_id;
        self.next_doc_id += 1;
        let doc = SpriteDocument::from_project_json(id, json)?;
        self.docs.insert(id, doc);
        self.active_doc_id = Some(id);
        Ok(id)
    }

    pub fn open_doc_path(&mut self, path: &str) -> Result<DocId> {
        let target_norm = normalize_path(Path::new(path));
        if let Some((&existing_id, _)) = self.docs.iter().find(|(_, doc)| {
            doc.file_path
                .as_ref()
                .map(|fp| normalize_path(fp) == target_norm)
                .unwrap_or(false)
        }) {
            self.active_doc_id = Some(existing_id);
            return Ok(existing_id);
        }
        let id = self.next_doc_id;
        self.next_doc_id += 1;
        let doc = SpriteDocument::load_from_path(id, path)?;
        self.docs.insert(id, doc);
        self.active_doc_id = Some(id);
        Ok(id)
    }

    pub fn close_doc(&mut self, doc_id: DocId) -> Result<()> {
        if self.docs.remove(&doc_id).is_none() {
            return Err(PixicError::DocumentNotFound(doc_id));
        }
        if self.active_doc_id == Some(doc_id) {
            self.active_doc_id = self.docs.keys().next().copied();
        }
        Ok(())
    }

    pub fn set_active_doc(&mut self, doc_id: DocId) -> Result<()> {
        if !self.docs.contains_key(&doc_id) {
            return Err(PixicError::DocumentNotFound(doc_id));
        }
        self.active_doc_id = Some(doc_id);
        Ok(())
    }

    pub fn resolve_doc_id(&self, doc_id: Option<DocId>) -> Result<DocId> {
        let id = doc_id
            .or(self.active_doc_id)
            .ok_or(PixicError::NoActiveDocument)?;
        if !self.docs.contains_key(&id) {
            return Err(PixicError::DocumentNotFound(id));
        }
        Ok(id)
    }

    pub fn doc(&self, doc_id: Option<DocId>) -> Result<&SpriteDocument> {
        let id = self.resolve_doc_id(doc_id)?;
        self.docs.get(&id).ok_or(PixicError::DocumentNotFound(id))
    }

    pub fn doc_mut(&mut self, doc_id: Option<DocId>) -> Result<&mut SpriteDocument> {
        let id = self.resolve_doc_id(doc_id)?;
        self.docs
            .get_mut(&id)
            .ok_or(PixicError::DocumentNotFound(id))
    }

    pub fn list_docs(&self) -> Vec<DocSummary> {
        self.docs
            .values()
            .map(|d| DocSummary {
                doc_id: d.id,
                name: d.name.clone(),
                file_path: d.file_path.as_ref().map(|p| p.display().to_string()),
                dirty: d.dirty,
                width: d.width,
                height: d.height,
                active_layer_id: d.active_layer_id,
                active_frame: d.active_frame,
                frame_count: d.frames.len(),
                revision: d.revision,
                focused: self.active_doc_id == Some(d.id),
            })
            .collect()
    }

    pub fn get_info(&self, doc_id: Option<DocId>) -> Result<DocInfo> {
        let d = self.doc(doc_id)?;
        let mut palette = BTreeMap::new();
        for (idx, rgb) in d.palette.colors.iter().enumerate() {
            if idx == 0 {
                continue;
            }
            palette.insert(idx as u8, rgb.to_hex());
        }
        let layers = d
            .layers
            .iter()
            .map(|l| LayerInfo {
                id: l.id,
                name: l.name.clone(),
                visible: l.visible,
                locked: l.locked,
                opacity: l.opacity,
                blend_mode: l.blend_mode,
                cels: l.cels.clone(),
            })
            .collect();

        Ok(DocInfo {
            doc_id: d.id,
            name: d.name.clone(),
            file_path: d.file_path.as_ref().map(|p| p.display().to_string()),
            dirty: d.dirty,
            width: d.width,
            height: d.height,
            active_layer_id: d.active_layer_id,
            active_frame: d.active_frame,
            revision: d.revision,
            can_undo: !d.undo_stack.is_empty(),
            can_redo: !d.redo_stack.is_empty(),
            palette,
            ramps: d.palette.ramps.clone(),
            layers,
            frames: d.frames.clone(),
            tags: d.tags.clone(),
        })
    }

    pub fn export_doc_json(&self, doc_id: Option<DocId>) -> Result<String> {
        self.doc(doc_id)?.to_project_json()
    }

    pub fn render_viewport_bgra(
        &self,
        doc_id: Option<DocId>,
        options: &ViewportRenderOptions,
    ) -> Result<Vec<u8>> {
        let doc = self.doc(doc_id)?;
        composite_viewport_bgra(doc, options)
    }

    pub fn call_tool(&mut self, name: &str, args: Value) -> Result<Value> {
        match name {
            "workspace_list_docs" => Ok(json!({ "docs": self.list_docs() })),
            "workspace_create_doc" => {
                #[derive(Deserialize)]
                struct Args {
                    name: Option<String>,
                    width: u32,
                    height: u32,
                }
                let p: Args = serde_json::from_value(args)?;
                let doc_id = self.create_doc(
                    p.name.unwrap_or_else(|| "Untitled".to_string()),
                    p.width,
                    p.height,
                )?;
                Ok(serde_json::to_value(self.get_info(Some(doc_id))?)?)
            }
            "workspace_open_doc" => {
                #[derive(Deserialize)]
                struct Args {
                    path: String,
                }
                let p: Args = serde_json::from_value(args)?;
                let doc_id = self.open_doc_path(&p.path)?;
                Ok(serde_json::to_value(self.get_info(Some(doc_id))?)?)
            }
            "workspace_import_json" => {
                #[derive(Deserialize)]
                struct Args {
                    json: String,
                    file_path: Option<String>,
                    #[serde(default)]
                    dirty: bool,
                }
                let p: Args = serde_json::from_value(args)?;
                let doc_id = self.open_doc_json(&p.json)?;
                if let Some(doc) = self.docs.get_mut(&doc_id) {
                    doc.file_path = p.file_path.map(PathBuf::from);
                    doc.dirty = p.dirty;
                }
                Ok(serde_json::to_value(self.get_info(Some(doc_id))?)?)
            }
            "workspace_select_doc" => {
                #[derive(Deserialize)]
                struct Args {
                    doc_id: DocId,
                }
                let p: Args = serde_json::from_value(args)?;
                self.set_active_doc(p.doc_id)?;
                Ok(serde_json::to_value(self.get_info(Some(p.doc_id))?)?)
            }
            "workspace_close_doc" => {
                #[derive(Deserialize)]
                struct Args {
                    doc_id: Option<DocId>,
                }
                let p: Args = serde_json::from_value(args)?;
                let target_id = self.resolve_doc_id(p.doc_id)?;
                self.close_doc(target_id)?;
                Ok(json!({
                    "closed_doc_id": target_id,
                    "active_doc_id": self.active_doc_id,
                    "docs": self.list_docs(),
                }))
            }
            "workspace_save_doc" => {
                #[derive(Deserialize)]
                struct Args {
                    doc_id: Option<DocId>,
                    path: Option<String>,
                }
                let p: Args = serde_json::from_value(args)?;
                let doc = self.doc_mut(p.doc_id)?;
                let target = p
                    .path
                    .or_else(|| doc.file_path.as_ref().map(|fp| fp.display().to_string()))
                    .ok_or_else(|| {
                        PixicError::InvalidArgument(
                            "path is required when document has no file_path".to_string(),
                        )
                    })?;
                doc.save_to_path(&target)?;
                Ok(json!({
                    "doc_id": doc.id,
                    "path": target,
                    "dirty": doc.dirty,
                }))
            }
            "sprite_get_info" => {
                #[derive(Deserialize)]
                struct Args {
                    doc_id: Option<DocId>,
                }
                let p: Args = serde_json::from_value(args)?;
                Ok(serde_json::to_value(self.get_info(p.doc_id)?)?)
            }
            "sprite_inspect" => {
                #[derive(Deserialize)]
                struct Args {
                    doc_id: Option<DocId>,
                    layer_id: Option<LayerId>,
                    frame: Option<usize>,
                    rect: Option<Rect>,
                    #[serde(default)]
                    rle: bool,
                }
                let p: Args = serde_json::from_value(args)?;
                let doc = self.doc_mut(p.doc_id)?;
                let layer_id = p.layer_id.unwrap_or(doc.active_layer_id);
                let frame = p.frame.unwrap_or(doc.active_frame);
                let res = doc.inspect_region(layer_id, frame, p.rect, p.rle)?;
                Ok(serde_json::to_value(res)?)
            }
            "sprite_draw_ascii" => {
                #[derive(Deserialize)]
                struct Args {
                    doc_id: Option<DocId>,
                    layer_id: Option<LayerId>,
                    frame: Option<usize>,
                    #[serde(default)]
                    x: i32,
                    #[serde(default)]
                    y: i32,
                    legend: HashMap<String, PaletteIndex>,
                    rows: Vec<String>,
                }
                let p: Args = serde_json::from_value(args)?;
                let mut char_legend = HashMap::with_capacity(p.legend.len());
                for (k, v) in p.legend {
                    char_legend.insert(parse_legend_key(&k)?, v);
                }
                let doc = self.doc_mut(p.doc_id)?;
                let layer_id = p.layer_id.unwrap_or(doc.active_layer_id);
                let frame = p.frame.unwrap_or(doc.active_frame);
                let rect = doc.draw_ascii(layer_id, frame, p.x, p.y, &char_legend, &p.rows)?;
                Ok(json!({
                    "doc_id": doc.id,
                    "layer_id": layer_id,
                    "frame": frame,
                    "rect": rect,
                    "revision": doc.revision,
                }))
            }
            "sprite_draw_ops" => {
                #[derive(Deserialize)]
                struct Args {
                    doc_id: Option<DocId>,
                    layer_id: Option<LayerId>,
                    frame: Option<usize>,
                    ops: Vec<DrawOp>,
                }
                let p: Args = serde_json::from_value(args)?;
                let doc = self.doc_mut(p.doc_id)?;
                let layer_id = p.layer_id.unwrap_or(doc.active_layer_id);
                let frame = p.frame.unwrap_or(doc.active_frame);
                let rect = doc.draw_ops(layer_id, frame, &p.ops)?;
                Ok(json!({
                    "doc_id": doc.id,
                    "layer_id": layer_id,
                    "frame": frame,
                    "rect": rect,
                    "revision": doc.revision,
                }))
            }
            "sprite_fx_outline" => {
                #[derive(Deserialize)]
                struct Args {
                    doc_id: Option<DocId>,
                    layer_id: Option<LayerId>,
                    frame: Option<usize>,
                    color_index: PaletteIndex,
                    connectivity: Option<u8>,
                }
                let p: Args = serde_json::from_value(args)?;
                let doc = self.doc_mut(p.doc_id)?;
                let layer_id = p.layer_id.unwrap_or(doc.active_layer_id);
                let frame = p.frame.unwrap_or(doc.active_frame);
                let rect = doc.apply_outline_fx(
                    layer_id,
                    frame,
                    p.color_index,
                    p.connectivity.unwrap_or(4),
                )?;
                Ok(json!({
                    "doc_id": doc.id,
                    "layer_id": layer_id,
                    "frame": frame,
                    "rect": rect,
                    "revision": doc.revision,
                }))
            }
            "sprite_manage_anim" => {
                #[derive(Deserialize)]
                struct Args {
                    doc_id: Option<DocId>,
                    #[serde(flatten)]
                    action: AnimAction,
                }
                let p: Args = serde_json::from_value(args)?;
                let doc = self.doc_mut(p.doc_id)?;
                doc.manage_anim(p.action)?;
                let id = doc.id;
                Ok(serde_json::to_value(self.get_info(Some(id))?)?)
            }
            "sprite_render_png" => {
                #[derive(Deserialize)]
                struct Args {
                    doc_id: Option<DocId>,
                    frame: Option<usize>,
                    scale: Option<u32>,
                    #[serde(default)]
                    show_grid: bool,
                }
                let p: Args = serde_json::from_value(args)?;
                let doc = self.doc(p.doc_id)?;
                let frame = p.frame.unwrap_or(doc.active_frame);
                let scale = p.scale.unwrap_or(4);
                let (w, h, bytes) = render_png_bytes(doc, Some(frame), scale, p.show_grid)?;
                let b64 = base64::engine::general_purpose::STANDARD.encode(bytes);
                Ok(json!({
                    "doc_id": doc.id,
                    "frame": frame,
                    "width": w,
                    "height": h,
                    "mime_type": "image/png",
                    "base64": b64,
                }))
            }
            "sprite_undo" => {
                #[derive(Deserialize)]
                struct Args {
                    doc_id: Option<DocId>,
                }
                let p: Args = serde_json::from_value(args)?;
                let doc = self.doc_mut(p.doc_id)?;
                let undone = doc.undo();
                Ok(json!({ "undone": undone, "revision": doc.revision }))
            }
            "sprite_redo" => {
                #[derive(Deserialize)]
                struct Args {
                    doc_id: Option<DocId>,
                }
                let p: Args = serde_json::from_value(args)?;
                let doc = self.doc_mut(p.doc_id)?;
                let redone = doc.redo();
                Ok(json!({ "redone": redone, "revision": doc.revision }))
            }
            "sprite_begin_batch" => {
                #[derive(Deserialize)]
                struct Args {
                    doc_id: Option<DocId>,
                    label: Option<String>,
                }
                let p: Args = serde_json::from_value(args)?;
                let doc = self.doc_mut(p.doc_id)?;
                doc.begin_batch(p.label.unwrap_or_else(|| "mcp_batch".to_string()));
                Ok(json!({ "doc_id": doc.id, "batch_open": true }))
            }
            "sprite_commit_batch" => {
                #[derive(Deserialize)]
                struct Args {
                    doc_id: Option<DocId>,
                }
                let p: Args = serde_json::from_value(args)?;
                let doc = self.doc_mut(p.doc_id)?;
                let committed = doc.commit_batch();
                Ok(json!({
                    "doc_id": doc.id,
                    "committed": committed,
                    "revision": doc.revision,
                }))
            }
            "sprite_fx_rotate" => {
                #[derive(Deserialize)]
                struct Args {
                    doc_id: Option<DocId>,
                    layer_id: Option<LayerId>,
                    frame: Option<usize>,
                    angle_deg: f64,
                }
                let p: Args = serde_json::from_value(args)?;
                let doc = self.doc_mut(p.doc_id)?;
                let layer_id = p.layer_id.unwrap_or(doc.active_layer_id);
                let frame = p.frame.unwrap_or(doc.active_frame);
                let rect = doc.rotate_cel_rotsprite(layer_id, frame, p.angle_deg)?;
                Ok(json!({
                    "doc_id": doc.id,
                    "layer_id": layer_id,
                    "frame": frame,
                    "angle_deg": p.angle_deg,
                    "rect": rect,
                    "revision": doc.revision,
                }))
            }
            "sprite_export_sheet" => {
                #[derive(Deserialize)]
                struct Args {
                    doc_id: Option<DocId>,
                    png_path: Option<String>,
                    json_path: Option<String>,
                    columns: Option<u32>,
                    padding: Option<u32>,
                    scale: Option<u32>,
                }
                let p: Args = serde_json::from_value(args)?;
                let doc = self.doc(p.doc_id)?;
                let image_name = p
                    .png_path
                    .as_deref()
                    .and_then(|s| std::path::Path::new(s).file_name())
                    .and_then(|s| s.to_str());
                let (w, h, png_bytes, meta_str) = export_sprite_sheet(
                    doc,
                    p.columns,
                    p.padding.unwrap_or(0),
                    p.scale.unwrap_or(1),
                    image_name,
                )?;
                if let Some(ref png_path) = p.png_path {
                    if let Some(parent) = std::path::Path::new(png_path).parent() {
                        if !parent.as_os_str().is_empty() {
                            std::fs::create_dir_all(parent)?;
                        }
                    }
                    std::fs::write(png_path, &png_bytes)?;
                }
                if let Some(ref json_path) = p.json_path {
                    if let Some(parent) = std::path::Path::new(json_path).parent() {
                        if !parent.as_os_str().is_empty() {
                            std::fs::create_dir_all(parent)?;
                        }
                    }
                    std::fs::write(json_path, &meta_str)?;
                }
                let meta_val: Value = serde_json::from_str(&meta_str)?;
                let b64 = if p.png_path.is_none() {
                    Some(base64::engine::general_purpose::STANDARD.encode(&png_bytes))
                } else {
                    None
                };
                Ok(json!({
                    "doc_id": doc.id,
                    "width": w,
                    "height": h,
                    "png_path": p.png_path,
                    "json_path": p.json_path,
                    "base64": b64,
                    "meta": meta_val,
                }))
            }
            other => Err(PixicError::InvalidArgument(format!(
                "unknown mcp tool '{other}'"
            ))),
        }
    }
}

fn normalize_path(path: &Path) -> PathBuf {
    std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

fn parse_legend_key(k: &str) -> Result<char> {
    let mut chars = k.chars();
    let Some(first) = chars.next() else {
        return Err(PixicError::InvalidAsciiInput(
            "legend key cannot be empty".to_string(),
        ));
    };
    let Some(second) = chars.next() else {
        return Ok(first);
    };
    // Some tool-call serializers wrap non-alphanumeric JSON keys in extra quotes (e.g. `"\".\""`).
    if matches!(first, '"' | '\'') {
        if let Some(third) = chars.next() {
            if third == first && chars.next().is_none() {
                return Ok(second);
            }
        }
    }
    Err(PixicError::InvalidAsciiInput(format!(
        "legend key '{k}' must be a single character"
    )))
}
