use std::collections::BTreeMap;

use crate::error::Result;
use crate::model::{
    Cel, CelId, FrameMeta, FrameTag, Layer, LayerId, Palette, SpriteDocument,
};

#[derive(Debug, Clone)]
pub enum UndoEntry {
    CelData {
        cel_id: CelId,
        before: Option<Cel>,
        after: Option<Cel>,
    },
    CelLink {
        layer_id: LayerId,
        frame: usize,
        before: Option<CelId>,
        after: Option<CelId>,
    },
    LayersSnapshot {
        before: Vec<Layer>,
        after: Vec<Layer>,
        before_active: LayerId,
        after_active: LayerId,
    },
    PaletteSnapshot {
        before: Palette,
        after: Palette,
    },
    AnimSnapshot {
        before_layers: Vec<Layer>,
        after_layers: Vec<Layer>,
        before_frames: Vec<FrameMeta>,
        after_frames: Vec<FrameMeta>,
        before_tags: Vec<FrameTag>,
        after_tags: Vec<FrameTag>,
        before_active_frame: usize,
        after_active_frame: usize,
    },
}

impl UndoEntry {
    fn apply_undo(&self, doc: &mut SpriteDocument) {
        match self {
            UndoEntry::CelData { cel_id, before, .. } => {
                if let Some(cel) = before {
                    doc.cel_pool.insert(*cel_id, cel.clone());
                } else {
                    doc.cel_pool.remove(cel_id);
                }
            }
            UndoEntry::CelLink {
                layer_id,
                frame,
                before,
                ..
            } => {
                if let Some(layer) = doc.layers.iter_mut().find(|l| l.id == *layer_id) {
                    match before {
                        Some(cid) => {
                            layer.cels.insert(*frame, *cid);
                        }
                        None => {
                            layer.cels.remove(frame);
                        }
                    }
                }
            }
            UndoEntry::LayersSnapshot {
                before,
                before_active,
                ..
            } => {
                doc.layers = before.clone();
                doc.active_layer_id = *before_active;
            }
            UndoEntry::PaletteSnapshot { before, .. } => {
                doc.palette = before.clone();
            }
            UndoEntry::AnimSnapshot {
                before_layers,
                before_frames,
                before_tags,
                before_active_frame,
                ..
            } => {
                doc.layers = before_layers.clone();
                doc.frames = before_frames.clone();
                doc.tags = before_tags.clone();
                doc.active_frame = *before_active_frame;
            }
        }
    }

    fn apply_redo(&self, doc: &mut SpriteDocument) {
        match self {
            UndoEntry::CelData { cel_id, after, .. } => {
                if let Some(cel) = after {
                    doc.cel_pool.insert(*cel_id, cel.clone());
                } else {
                    doc.cel_pool.remove(cel_id);
                }
            }
            UndoEntry::CelLink {
                layer_id,
                frame,
                after,
                ..
            } => {
                if let Some(layer) = doc.layers.iter_mut().find(|l| l.id == *layer_id) {
                    match after {
                        Some(cid) => {
                            layer.cels.insert(*frame, *cid);
                        }
                        None => {
                            layer.cels.remove(frame);
                        }
                    }
                }
            }
            UndoEntry::LayersSnapshot {
                after,
                after_active,
                ..
            } => {
                doc.layers = after.clone();
                doc.active_layer_id = *after_active;
            }
            UndoEntry::PaletteSnapshot { after, .. } => {
                doc.palette = after.clone();
            }
            UndoEntry::AnimSnapshot {
                after_layers,
                after_frames,
                after_tags,
                after_active_frame,
                ..
            } => {
                doc.layers = after_layers.clone();
                doc.frames = after_frames.clone();
                doc.tags = after_tags.clone();
                doc.active_frame = *after_active_frame;
            }
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct CommandBatch {
    pub label: String,
    pub entries: Vec<UndoEntry>,
    pending_cels: BTreeMap<CelId, Option<Cel>>,
    pending_links: BTreeMap<(LayerId, usize), Option<CelId>>,
}

impl CommandBatch {
    pub fn new(label: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            entries: Vec::new(),
            pending_cels: BTreeMap::new(),
            pending_links: BTreeMap::new(),
        }
    }
}

impl SpriteDocument {
    pub fn begin_batch(&mut self, label: impl Into<String>) {
        if self.active_batch.is_none() {
            self.active_batch = Some(CommandBatch::new(label));
        }
    }

    pub fn commit_batch(&mut self) -> bool {
        let Some(mut batch) = self.active_batch.take() else {
            return false;
        };

        let pending_cels = std::mem::take(&mut batch.pending_cels);
        let pending_links = std::mem::take(&mut batch.pending_links);

        // Trim empty cels and drop dangling links to completely empty cels.
        let mut emptied_cels = Vec::new();
        for &cel_id in pending_cels.keys() {
            if let Some(cel) = self.cel_pool.get_mut(&cel_id) {
                if !cel.trim() {
                    self.cel_pool.remove(&cel_id);
                    emptied_cels.push(cel_id);
                }
            }
        }
        if !emptied_cels.is_empty() {
            for layer in &mut self.layers {
                layer.cels.retain(|_, cid| !emptied_cels.contains(cid));
            }
        }

        for (cel_id, before) in pending_cels {
            let after = self.cel_pool.get(&cel_id).cloned();
            if before != after {
                batch.entries.push(UndoEntry::CelData {
                    cel_id,
                    before,
                    after,
                });
            }
        }

        for ((layer_id, frame), before) in pending_links {
            let after = self
                .layers
                .iter()
                .find(|l| l.id == layer_id)
                .and_then(|l| l.cels.get(&frame).copied());
            if before != after {
                batch.entries.push(UndoEntry::CelLink {
                    layer_id,
                    frame,
                    before,
                    after,
                });
            }
        }

        if batch.entries.is_empty() {
            return false;
        }

        self.undo_stack.push(batch);
        self.redo_stack.clear();
        self.dirty = true;
        self.revision += 1;
        true
    }

    pub fn rollback_batch(&mut self) -> bool {
        let Some(batch) = self.active_batch.take() else {
            return false;
        };

        for (cel_id, before) in batch.pending_cels {
            if let Some(cel) = before {
                self.cel_pool.insert(cel_id, cel);
            } else {
                self.cel_pool.remove(&cel_id);
            }
        }
        for ((layer_id, frame), before) in batch.pending_links {
            if let Some(layer) = self.layers.iter_mut().find(|l| l.id == layer_id) {
                match before {
                    Some(cid) => {
                        layer.cels.insert(frame, cid);
                    }
                    None => {
                        layer.cels.remove(&frame);
                    }
                }
            }
        }

        for entry in batch.entries.iter().rev() {
            entry.apply_undo(self);
        }
        true
    }

    /// Runs `f` inside an explicit batch if one is already open, or an implicit single-step batch.
    pub fn with_transaction<T>(
        &mut self,
        label: impl Into<String>,
        f: impl FnOnce(&mut Self) -> Result<T>,
    ) -> Result<T> {
        let had_batch = self.active_batch.is_some();
        if !had_batch {
            self.begin_batch(label);
        }
        match f(self) {
            Ok(val) => {
                if !had_batch {
                    self.commit_batch();
                } else {
                    self.dirty = true;
                    self.revision += 1;
                }
                Ok(val)
            }
            Err(err) => {
                if !had_batch {
                    self.rollback_batch();
                }
                Err(err)
            }
        }
    }

    /// Captures the before-state of `(layer_id, frame)`'s cel before mutating it.
    pub(crate) fn snapshot_cel_before_edit(&mut self, layer_id: LayerId, frame: usize) -> Result<CelId> {
        let before_link = self.layer(layer_id)?.cels.get(&frame).copied();
        let cel_id = self.ensure_cel(layer_id, frame)?;

        if let Some(batch) = self.active_batch.as_mut() {
            batch
                .pending_links
                .entry((layer_id, frame))
                .or_insert(before_link);
            batch.pending_cels.entry(cel_id).or_insert_with(|| {
                before_link.and_then(|cid| self.cel_pool.get(&cid).cloned())
            });
        }
        Ok(cel_id)
    }

    /// Restores `cel_id` to its pre-batch snapshot so live freehand strokes can re-rasterize
    /// cleanly (e.g. after L-corner removal in pixel-perfect mode or deduplicated shading ink).
    pub(crate) fn restore_cel_in_batch(&mut self, cel_id: CelId) {
        let Some(batch) = self.active_batch.as_ref() else {
            return;
        };
        if let Some(before) = batch.pending_cels.get(&cel_id) {
            let restored = before
                .clone()
                .unwrap_or_else(|| Cel::empty(cel_id, 0, 0, 0, 0));
            self.cel_pool.insert(cel_id, restored);
        }
    }

    pub(crate) fn record_entry(&mut self, entry: UndoEntry) {
        if let Some(batch) = self.active_batch.as_mut() {
            batch.entries.push(entry);
        } else {
            let mut batch = CommandBatch::new("edit");
            batch.entries.push(entry);
            self.undo_stack.push(batch);
            self.redo_stack.clear();
            self.dirty = true;
            self.revision += 1;
        }
    }

    pub fn undo(&mut self) -> bool {
        if self.active_batch.is_some() {
            self.commit_batch();
        }
        let Some(batch) = self.undo_stack.pop() else {
            return false;
        };
        for entry in batch.entries.iter().rev() {
            entry.apply_undo(self);
        }
        self.redo_stack.push(batch);
        self.dirty = true;
        self.revision += 1;
        true
    }

    pub fn redo(&mut self) -> bool {
        if self.active_batch.is_some() {
            return false;
        }
        let Some(batch) = self.redo_stack.pop() else {
            return false;
        };
        for entry in &batch.entries {
            entry.apply_redo(self);
        }
        self.undo_stack.push(batch);
        self.dirty = true;
        self.revision += 1;
        true
    }
}
