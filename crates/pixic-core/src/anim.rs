use serde::{Deserialize, Serialize};

use crate::command::UndoEntry;
use crate::error::{PixicError, Result};
use crate::model::{FrameMeta, FrameTag, LayerId, LoopDirection, SpriteDocument};

#[derive(Debug, Serialize, Deserialize, Clone)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum AnimAction {
    InsertFrame {
        at: Option<usize>,
        duration_ms: Option<u16>,
    },
    DuplicateFrame {
        frame: usize,
    },
    DeleteFrame {
        frame: usize,
    },
    LinkCel {
        layer_id: LayerId,
        source_frame: usize,
        target_frame: usize,
    },
    SetFrameDuration {
        frame: usize,
        duration_ms: u16,
    },
    AddTag {
        name: String,
        from_frame: usize,
        to_frame: usize,
        #[serde(default)]
        direction: LoopDirection,
    },
    RemoveTag {
        name: String,
    },
}

fn shift_frames_insert(doc: &mut SpriteDocument, insert_at: usize) {
    for layer in &mut doc.layers {
        let existing: Vec<(usize, u64)> = layer.cels.iter().map(|(&f, &c)| (f, c)).collect();
        layer.cels.clear();
        for (f, cid) in existing {
            let nf = if f >= insert_at { f + 1 } else { f };
            layer.cels.insert(nf, cid);
        }
    }
    for tag in &mut doc.tags {
        if tag.from_frame >= insert_at {
            tag.from_frame += 1;
        }
        if tag.to_frame >= insert_at {
            tag.to_frame += 1;
        }
    }
}

impl SpriteDocument {
    pub fn manage_anim(&mut self, action: AnimAction) -> Result<()> {
        let before_layers = self.layers.clone();
        let before_frames = self.frames.clone();
        let before_tags = self.tags.clone();
        let before_active_frame = self.active_frame;

        match action {
            AnimAction::InsertFrame { at, duration_ms } => {
                let idx = at.unwrap_or(self.frames.len());
                if idx > self.frames.len() {
                    return Err(PixicError::FrameOutOfRange(idx, self.frames.len()));
                }
                shift_frames_insert(self, idx);
                self.frames.insert(
                    idx,
                    FrameMeta {
                        duration_ms: duration_ms.unwrap_or(100),
                    },
                );
                self.active_frame = idx;
            }
            AnimAction::DuplicateFrame { frame } => {
                self.validate_frame(frame)?;
                let meta = self.frames[frame].clone();
                let insert_at = frame + 1;
                shift_frames_insert(self, insert_at);
                self.frames.insert(insert_at, meta);

                // Clone each cel at `frame` into a fresh CelId at `insert_at`.
                let layer_cels: Vec<(usize, Option<u64>)> = self
                    .layers
                    .iter()
                    .enumerate()
                    .map(|(li, l)| (li, l.cels.get(&frame).copied()))
                    .collect();
                for (li, maybe_cid) in layer_cels {
                    if let Some(src_cid) = maybe_cid {
                        if let Some(src_cel) = self.cel_pool.get(&src_cid).cloned() {
                            let new_cid = self.next_cel_id;
                            self.next_cel_id += 1;
                            let mut cloned = src_cel;
                            cloned.id = new_cid;
                            self.cel_pool.insert(new_cid, cloned);
                            self.layers[li].cels.insert(insert_at, new_cid);
                        }
                    }
                }
                self.active_frame = insert_at;
            }
            AnimAction::DeleteFrame { frame } => {
                if self.frames.len() <= 1 {
                    return Err(PixicError::InvalidAnimOp(
                        "cannot delete the only remaining frame".to_string(),
                    ));
                }
                self.validate_frame(frame)?;
                self.frames.remove(frame);
                for layer in &mut self.layers {
                    let existing: Vec<(usize, u64)> =
                        layer.cels.iter().map(|(&f, &c)| (f, c)).collect();
                    layer.cels.clear();
                    for (f, cid) in existing {
                        if f < frame {
                            layer.cels.insert(f, cid);
                        } else if f > frame {
                            layer.cels.insert(f - 1, cid);
                        }
                    }
                }
                self.tags.retain_mut(|tag| {
                    if tag.from_frame == frame && tag.to_frame == frame {
                        return false;
                    }
                    if tag.from_frame > frame {
                        tag.from_frame -= 1;
                    }
                    if tag.to_frame >= frame && tag.to_frame > 0 {
                        tag.to_frame -= 1;
                    }
                    tag.from_frame <= tag.to_frame
                });
                if self.active_frame >= self.frames.len() {
                    self.active_frame = self.frames.len() - 1;
                }
            }
            AnimAction::LinkCel {
                layer_id,
                source_frame,
                target_frame,
            } => {
                self.validate_frame(source_frame)?;
                self.validate_frame(target_frame)?;
                if self.layer(layer_id)?.locked {
                    return Err(PixicError::LayerLocked(layer_id));
                }
                let src_cid = self
                    .layer(layer_id)?
                    .cels
                    .get(&source_frame)
                    .copied()
                    .ok_or_else(|| {
                        PixicError::InvalidAnimOp(format!(
                            "source frame {source_frame} on layer {layer_id} has no cel to link"
                        ))
                    })?;
                self.layer_mut(layer_id)?.cels.insert(target_frame, src_cid);
            }
            AnimAction::SetFrameDuration { frame, duration_ms } => {
                self.validate_frame(frame)?;
                self.frames[frame].duration_ms = duration_ms.max(1);
            }
            AnimAction::AddTag {
                name,
                from_frame,
                to_frame,
                direction,
            } => {
                self.validate_frame(from_frame)?;
                self.validate_frame(to_frame)?;
                if from_frame > to_frame {
                    return Err(PixicError::InvalidAnimOp(
                        "from_frame must be <= to_frame".to_string(),
                    ));
                }
                if name.trim().is_empty() {
                    return Err(PixicError::InvalidAnimOp(
                        "tag name must not be empty".to_string(),
                    ));
                }
                self.tags.retain(|t| t.name != name);
                self.tags.push(FrameTag {
                    name,
                    from_frame,
                    to_frame,
                    direction,
                });
            }
            AnimAction::RemoveTag { name } => {
                let prev_len = self.tags.len();
                self.tags.retain(|t| t.name != name);
                if self.tags.len() == prev_len {
                    return Err(PixicError::InvalidAnimOp(format!(
                        "tag '{name}' not found"
                    )));
                }
            }
        }

        self.record_entry(UndoEntry::AnimSnapshot {
            before_layers,
            after_layers: self.layers.clone(),
            before_frames,
            after_frames: self.frames.clone(),
            before_tags,
            after_tags: self.tags.clone(),
            before_active_frame,
            after_active_frame: self.active_frame,
        });
        Ok(())
    }
}
