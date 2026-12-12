use std::collections::{BTreeMap, HashMap};
use std::io::{Read, Write};

use flate2::read::ZlibDecoder;
use flate2::write::ZlibEncoder;
use flate2::Compression;

use crate::error::{PixicError, Result};
use crate::model::{
    BlendMode, Cel, DocId, FrameMeta, FrameTag, Layer, LayerId, LoopDirection, Palette,
    PaletteIndex, Rgb8, SpriteDocument,
};

const ASE_FILE_MAGIC: u16 = 0xA5E0;
const ASE_FRAME_MAGIC: u16 = 0xF1FA;

const CHUNK_OLD_PALETTE_4: u16 = 0x0004;
const CHUNK_OLD_PALETTE_11: u16 = 0x0011;
const CHUNK_LAYER: u16 = 0x2004;
const CHUNK_CEL: u16 = 0x2005;
const CHUNK_TAGS: u16 = 0x2018;
const CHUNK_PALETTE: u16 = 0x2019;

struct Cursor<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> Cursor<'a> {
    fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, pos: 0 }
    }

    fn remaining(&self) -> usize {
        self.bytes.len().saturating_sub(self.pos)
    }

    fn read_u8(&mut self) -> Result<u8> {
        if self.remaining() < 1 {
            return Err(PixicError::InvalidArgument("unexpected EOF reading u8".into()));
        }
        let v = self.bytes[self.pos];
        self.pos += 1;
        Ok(v)
    }

    fn read_u16(&mut self) -> Result<u16> {
        if self.remaining() < 2 {
            return Err(PixicError::InvalidArgument("unexpected EOF reading u16".into()));
        }
        let v = u16::from_le_bytes([self.bytes[self.pos], self.bytes[self.pos + 1]]);
        self.pos += 2;
        Ok(v)
    }

    fn read_i16(&mut self) -> Result<i16> {
        Ok(self.read_u16()? as i16)
    }

    fn read_u32(&mut self) -> Result<u32> {
        if self.remaining() < 4 {
            return Err(PixicError::InvalidArgument("unexpected EOF reading u32".into()));
        }
        let v = u32::from_le_bytes([
            self.bytes[self.pos],
            self.bytes[self.pos + 1],
            self.bytes[self.pos + 2],
            self.bytes[self.pos + 3],
        ]);
        self.pos += 4;
        Ok(v)
    }

    fn read_bytes(&mut self, len: usize) -> Result<&'a [u8]> {
        if self.remaining() < len {
            return Err(PixicError::InvalidArgument(format!(
                "unexpected EOF reading {len} bytes"
            )));
        }
        let slice = &self.bytes[self.pos..self.pos + len];
        self.pos += len;
        Ok(slice)
    }

    fn skip(&mut self, len: usize) -> Result<()> {
        if self.remaining() < len {
            return Err(PixicError::InvalidArgument(format!(
                "unexpected EOF skipping {len} bytes"
            )));
        }
        self.pos += len;
        Ok(())
    }

    fn read_string(&mut self) -> Result<String> {
        let len = self.read_u16()? as usize;
        let raw = self.read_bytes(len)?;
        Ok(String::from_utf8_lossy(raw).into_owned())
    }
}

fn write_string(out: &mut Vec<u8>, s: &str) {
    let bytes = s.as_bytes();
    let len = bytes.len().min(u16::MAX as usize) as u16;
    out.extend_from_slice(&len.to_le_bytes());
    out.extend_from_slice(&bytes[..len as usize]);
}

fn ase_blend_to_model(raw: u16) -> BlendMode {
    match raw {
        0 => BlendMode::Normal,
        1 => BlendMode::Multiply,
        2 => BlendMode::Screen,
        3 => BlendMode::Overlay,
        4 => BlendMode::Darken,
        5 => BlendMode::Lighten,
        _ => BlendMode::Normal,
    }
}

fn model_blend_to_ase(mode: BlendMode) -> u16 {
    match mode {
        BlendMode::Normal => 0,
        BlendMode::Multiply => 1,
        BlendMode::Screen => 2,
        BlendMode::Overlay => 3,
        BlendMode::Darken => 4,
        BlendMode::Lighten => 5,
    }
}

fn ase_dir_to_model(raw: u8) -> LoopDirection {
    match raw {
        0 => LoopDirection::Forward,
        1 => LoopDirection::Reverse,
        2 | 3 => LoopDirection::PingPong,
        _ => LoopDirection::Forward,
    }
}

fn model_dir_to_ase(dir: LoopDirection) -> u8 {
    match dir {
        LoopDirection::Forward => 0,
        LoopDirection::Reverse => 1,
        LoopDirection::PingPong => 2,
    }
}

fn quantize_rgba_to_palette(palette: &mut Palette, r: u8, g: u8, b: u8, a: u8) -> PaletteIndex {
    if a < 128 {
        return 0;
    }
    let rgb = Rgb8::new(r, g, b);
    for (idx, c) in palette.colors.iter().enumerate().skip(1) {
        if *c == rgb {
            return idx as u8;
        }
    }
    if palette.colors.len() < 256 {
        let idx = palette.colors.len() as u8;
        palette.colors.push(rgb);
        return idx;
    }
    // Nearest Euclidean color in palette[1..].
    let mut best_idx = 1u8;
    let mut best_dist = i64::MAX;
    for (idx, c) in palette.colors.iter().enumerate().skip(1) {
        let dr = (c.r as i64) - (r as i64);
        let dg = (c.g as i64) - (g as i64);
        let db = (c.b as i64) - (b as i64);
        let d = dr * dr + dg * dg + db * db;
        if d < best_dist {
            best_dist = d;
            best_idx = idx as u8;
        }
    }
    best_idx
}

pub fn is_ase_bytes(bytes: &[u8]) -> bool {
    bytes.len() >= 6 && u16::from_le_bytes([bytes[4], bytes[5]]) == ASE_FILE_MAGIC
}

impl SpriteDocument {
    pub fn to_ase_bytes(&self) -> Result<Vec<u8>> {
        let width_u16 = u16::try_from(self.width)
            .map_err(|_| PixicError::InvalidDimensions(self.width, self.height))?;
        let height_u16 = u16::try_from(self.height)
            .map_err(|_| PixicError::InvalidDimensions(self.width, self.height))?;
        let frame_count = u16::try_from(self.frames.len())
            .map_err(|_| PixicError::InvalidAnimOp("too many frames for .ase".into()))?;

        let mut out = Vec::with_capacity(4096);
        // 128-byte header; file_size at bytes 0..4 patched at the end.
        out.extend_from_slice(&0u32.to_le_bytes());
        out.extend_from_slice(&ASE_FILE_MAGIC.to_le_bytes());
        out.extend_from_slice(&frame_count.to_le_bytes());
        out.extend_from_slice(&width_u16.to_le_bytes());
        out.extend_from_slice(&height_u16.to_le_bytes());
        out.extend_from_slice(&8u16.to_le_bytes()); // 8bpp indexed
        out.extend_from_slice(&1u32.to_le_bytes()); // flags: layer opacity valid
        let speed = self.frames.first().map(|f| f.duration_ms).unwrap_or(100);
        out.extend_from_slice(&speed.to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes());
        out.push(0); // transparent color index
        out.extend_from_slice(&[0u8; 3]);
        let num_colors = self.palette.colors.len().min(256) as u16;
        out.extend_from_slice(&num_colors.to_le_bytes());
        out.push(1); // pixel width
        out.push(1); // pixel height
        out.extend_from_slice(&0i16.to_le_bytes()); // grid x
        out.extend_from_slice(&0i16.to_le_bytes()); // grid y
        out.extend_from_slice(&16u16.to_le_bytes()); // grid w
        out.extend_from_slice(&16u16.to_le_bytes()); // grid h
        out.extend_from_slice(&[0u8; 84]);
        debug_assert_eq!(out.len(), 128);

        let mut written_cels: HashMap<(usize, u64), usize> = HashMap::new();

        for (frame_idx, frame_meta) in self.frames.iter().enumerate() {
            let frame_start = out.len();
            // 16-byte frame header (patched after chunks).
            out.extend_from_slice(&0u32.to_le_bytes()); // frame bytes
            out.extend_from_slice(&ASE_FRAME_MAGIC.to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes()); // old chunk count
            out.extend_from_slice(&frame_meta.duration_ms.to_le_bytes());
            out.extend_from_slice(&[0u8; 2]);
            out.extend_from_slice(&0u32.to_le_bytes()); // new chunk count

            let mut chunks = 0u32;

            let push_chunk = |out: &mut Vec<u8>, chunk_type: u16, body: &[u8], chunks: &mut u32| {
                let total = (6 + body.len()) as u32;
                out.extend_from_slice(&total.to_le_bytes());
                out.extend_from_slice(&chunk_type.to_le_bytes());
                out.extend_from_slice(body);
                *chunks += 1;
            };

            if frame_idx == 0 {
                // Palette chunk 0x2019.
                let mut pal_body = Vec::new();
                let count = self.palette.colors.len().min(256) as u32;
                pal_body.extend_from_slice(&count.to_le_bytes());
                pal_body.extend_from_slice(&0u32.to_le_bytes());
                pal_body.extend_from_slice(&(count.saturating_sub(1)).to_le_bytes());
                pal_body.extend_from_slice(&[0u8; 8]);
                for (idx, rgb) in self.palette.colors.iter().take(256).enumerate() {
                    pal_body.extend_from_slice(&0u16.to_le_bytes()); // flags
                    pal_body.push(rgb.r);
                    pal_body.push(rgb.g);
                    pal_body.push(rgb.b);
                    pal_body.push(if idx == 0 { 0 } else { 255 });
                }
                push_chunk(&mut out, CHUNK_PALETTE, &pal_body, &mut chunks);

                // Layer chunks 0x2004.
                for layer in &self.layers {
                    let mut body = Vec::new();
                    let mut flags: u16 = 0;
                    if layer.visible {
                        flags |= 1;
                    }
                    if layer.locked {
                        flags |= 4;
                    } else {
                        flags |= 2;
                    }
                    body.extend_from_slice(&flags.to_le_bytes());
                    body.extend_from_slice(&0u16.to_le_bytes()); // normal image layer
                    body.extend_from_slice(&0u16.to_le_bytes()); // child level
                    body.extend_from_slice(&0u16.to_le_bytes()); // default width
                    body.extend_from_slice(&0u16.to_le_bytes()); // default height
                    body.extend_from_slice(&model_blend_to_ase(layer.blend_mode).to_le_bytes());
                    body.push(layer.opacity);
                    body.extend_from_slice(&[0u8; 3]);
                    write_string(&mut body, &layer.name);
                    push_chunk(&mut out, CHUNK_LAYER, &body, &mut chunks);
                }

                // Tags chunk 0x2018.
                if !self.tags.is_empty() {
                    let mut body = Vec::new();
                    let tag_count = self.tags.len().min(u16::MAX as usize) as u16;
                    body.extend_from_slice(&tag_count.to_le_bytes());
                    body.extend_from_slice(&[0u8; 8]);
                    for tag in self.tags.iter().take(tag_count as usize) {
                        body.extend_from_slice(&(tag.from_frame as u16).to_le_bytes());
                        body.extend_from_slice(&(tag.to_frame as u16).to_le_bytes());
                        body.push(model_dir_to_ase(tag.direction));
                        body.extend_from_slice(&0u16.to_le_bytes()); // repeat
                        body.extend_from_slice(&[0u8; 6]);
                        body.extend_from_slice(&[226, 121, 91, 0]); // accent tag color
                        write_string(&mut body, &tag.name);
                    }
                    push_chunk(&mut out, CHUNK_TAGS, &body, &mut chunks);
                }
            }

            // Cel chunks 0x2005 for this frame.
            for (layer_idx, layer) in self.layers.iter().enumerate() {
                let Some(&cel_id) = layer.cels.get(&frame_idx) else {
                    continue;
                };
                let Some(cel) = self.cel_pool.get(&cel_id) else {
                    continue;
                };
                if cel.width == 0 || cel.height == 0 {
                    continue;
                }

                let mut body = Vec::new();
                body.extend_from_slice(&(layer_idx as u16).to_le_bytes());
                body.extend_from_slice(&(cel.x as i16).to_le_bytes());
                body.extend_from_slice(&(cel.y as i16).to_le_bytes());
                body.push(cel.opacity);

                if let Some(&src_frame) = written_cels.get(&(layer_idx, cel_id)) {
                    body.extend_from_slice(&1u16.to_le_bytes()); // Linked cel
                    body.extend_from_slice(&[0u8; 7]);
                    body.extend_from_slice(&(src_frame as u16).to_le_bytes());
                } else {
                    written_cels.insert((layer_idx, cel_id), frame_idx);
                    body.extend_from_slice(&2u16.to_le_bytes()); // Compressed image
                    body.extend_from_slice(&[0u8; 7]);
                    body.extend_from_slice(&(cel.width as u16).to_le_bytes());
                    body.extend_from_slice(&(cel.height as u16).to_le_bytes());
                    let mut encoder = ZlibEncoder::new(Vec::new(), Compression::default());
                    encoder.write_all(&cel.data)?;
                    let compressed = encoder.finish()?;
                    body.extend_from_slice(&compressed);
                }

                push_chunk(&mut out, CHUNK_CEL, &body, &mut chunks);
            }

            let frame_len = (out.len() - frame_start) as u32;
            out[frame_start..frame_start + 4].copy_from_slice(&frame_len.to_le_bytes());
            let old_chunks = chunks.min(u16::MAX as u32) as u16;
            out[frame_start + 6..frame_start + 8].copy_from_slice(&old_chunks.to_le_bytes());
            out[frame_start + 12..frame_start + 16].copy_from_slice(&chunks.to_le_bytes());
        }

        let file_size = out.len() as u32;
        out[0..4].copy_from_slice(&file_size.to_le_bytes());
        Ok(out)
    }

    pub fn from_ase_bytes(doc_id: DocId, name: impl Into<String>, bytes: &[u8]) -> Result<Self> {
        if bytes.len() < 128 {
            return Err(PixicError::InvalidArgument(
                "invalid .ase file: smaller than 128-byte header".into(),
            ));
        }

        let mut cur = Cursor::new(bytes);
        let _file_size = cur.read_u32()?;
        let magic = cur.read_u16()?;
        if magic != ASE_FILE_MAGIC {
            return Err(PixicError::InvalidArgument(format!(
                "invalid .ase magic: 0x{magic:04X}"
            )));
        }

        let frame_count = cur.read_u16()? as usize;
        let width = cur.read_u16()? as u32;
        let height = cur.read_u16()? as u32;
        let color_depth = cur.read_u16()?;
        if !matches!(color_depth, 8 | 16 | 32) {
            return Err(PixicError::InvalidArgument(format!(
                "unsupported .ase color depth: {color_depth}"
            )));
        }
        let header_flags = cur.read_u32()?;
        let default_speed = cur.read_u16()?.max(1);
        cur.skip(8)?; // 2 DWORDs
        let transparent_idx = cur.read_u8()?;
        cur.skip(3)?;
        let old_num_colors = cur.read_u16()?;
        cur.skip(2)?; // pixel aspect
        cur.skip(8)?; // grid
        cur.skip(84)?; // reserved

        let mut doc = SpriteDocument::new(doc_id, name, width, height)?;
        doc.layers.clear();
        doc.frames.clear();
        doc.tags.clear();
        doc.cel_pool.clear();
        doc.next_layer_id = 1;
        doc.next_cel_id = 1;

        if color_depth != 8 {
            // Start with transparent sentinel so quantized colors populate 1..=255.
            doc.palette = Palette {
                colors: vec![Rgb8::new(0, 0, 0)],
                ramps: Vec::new(),
            };
        } else if old_num_colors > 0 && (old_num_colors as usize) < doc.palette.colors.len() {
            doc.palette.colors.truncate(old_num_colors as usize);
        }

        // Maps .ase layer index -> Option<LayerId> (None for non-image group layers).
        let mut ase_layer_map: Vec<Option<LayerId>> = Vec::new();
        let mut saw_new_palette = false;

        for frame_idx in 0..frame_count.max(1) {
            if frame_idx >= frame_count {
                doc.frames.push(FrameMeta {
                    duration_ms: default_speed,
                });
                break;
            }
            let frame_start = cur.pos;
            let frame_bytes = cur.read_u32()? as usize;
            let frame_magic = cur.read_u16()?;
            if frame_magic != ASE_FRAME_MAGIC {
                return Err(PixicError::InvalidArgument(format!(
                    "invalid .ase frame magic at frame {frame_idx}: 0x{frame_magic:04X}"
                )));
            }
            let old_chunks = cur.read_u16()? as u32;
            let duration_raw = cur.read_u16()?;
            cur.skip(2)?;
            let new_chunks = cur.read_u32()?;
            let chunk_count = if new_chunks == 0 { old_chunks } else { new_chunks };

            doc.frames.push(FrameMeta {
                duration_ms: if duration_raw == 0 {
                    default_speed
                } else {
                    duration_raw
                },
            });

            for _ in 0..chunk_count {
                let chunk_start = cur.pos;
                let chunk_size = cur.read_u32()? as usize;
                let chunk_type = cur.read_u16()?;
                if chunk_size < 6 {
                    return Err(PixicError::InvalidArgument("invalid .ase chunk size".into()));
                }
                let chunk_end = chunk_start + chunk_size;

                match chunk_type {
                    CHUNK_OLD_PALETTE_4 | CHUNK_OLD_PALETTE_11 if !saw_new_palette => {
                        let scale = if chunk_type == CHUNK_OLD_PALETTE_11 { 4 } else { 1 };
                        let packets = cur.read_u16()?;
                        let mut pal_idx = 0usize;
                        for _ in 0..packets {
                            let skip = cur.read_u8()? as usize;
                            pal_idx += skip;
                            let raw_cnt = cur.read_u8()? as usize;
                            let cnt = if raw_cnt == 0 { 256 } else { raw_cnt };
                            for _ in 0..cnt {
                                let r = cur.read_u8()?.saturating_mul(scale);
                                let g = cur.read_u8()?.saturating_mul(scale);
                                let b = cur.read_u8()?.saturating_mul(scale);
                                if pal_idx < 256 {
                                    if pal_idx >= doc.palette.colors.len() {
                                        doc.palette
                                            .colors
                                            .resize(pal_idx + 1, Rgb8::new(0, 0, 0));
                                    }
                                    doc.palette.colors[pal_idx] = Rgb8::new(r, g, b);
                                }
                                pal_idx += 1;
                            }
                        }
                    }
                    CHUNK_PALETTE => {
                        saw_new_palette = true;
                        let new_size = (cur.read_u32()? as usize).clamp(1, 256);
                        let first = cur.read_u32()? as usize;
                        let last = cur.read_u32()? as usize;
                        cur.skip(8)?;
                        if doc.palette.colors.len() < new_size {
                            doc.palette.colors.resize(new_size, Rgb8::new(0, 0, 0));
                        } else {
                            doc.palette.colors.truncate(new_size);
                        }
                        for idx in first..=last {
                            if cur.pos + 6 > chunk_end {
                                break;
                            }
                            let flags = cur.read_u16()?;
                            let r = cur.read_u8()?;
                            let g = cur.read_u8()?;
                            let b = cur.read_u8()?;
                            let _a = cur.read_u8()?;
                            if (flags & 1) != 0 {
                                let _ = cur.read_string()?;
                            }
                            if idx < 256 {
                                if idx >= doc.palette.colors.len() {
                                    doc.palette.colors.resize(idx + 1, Rgb8::new(0, 0, 0));
                                }
                                doc.palette.colors[idx] = Rgb8::new(r, g, b);
                            }
                        }
                    }
                    CHUNK_LAYER => {
                        let flags = cur.read_u16()?;
                        let layer_type = cur.read_u16()?;
                        let _child_level = cur.read_u16()?;
                        let _def_w = cur.read_u16()?;
                        let _def_h = cur.read_u16()?;
                        let blend_raw = cur.read_u16()?;
                        let opacity_raw = cur.read_u8()?;
                        cur.skip(3)?;
                        let layer_name = cur.read_string()?;

                        if layer_type == 0 {
                            let id = doc.next_layer_id;
                            doc.next_layer_id += 1;
                            let visible = (flags & 1) != 0;
                            let locked = (flags & 4) != 0 || (flags & 2) == 0;
                            let opacity = if (header_flags & 1) != 0 {
                                opacity_raw
                            } else {
                                255
                            };
                            doc.layers.push(Layer {
                                id,
                                name: layer_name,
                                visible,
                                locked,
                                opacity,
                                blend_mode: ase_blend_to_model(blend_raw),
                                cels: BTreeMap::new(),
                            });
                            ase_layer_map.push(Some(id));
                        } else {
                            ase_layer_map.push(None);
                        }
                    }
                    CHUNK_CEL => {
                        let layer_idx = cur.read_u16()? as usize;
                        let x = cur.read_i16()? as i32;
                        let y = cur.read_i16()? as i32;
                        let opacity = cur.read_u8()?;
                        let cel_type = cur.read_u16()?;
                        cur.skip(7)?;

                        if let Some(Some(layer_id)) = ase_layer_map.get(layer_idx).copied() {
                            match cel_type {
                                0 | 2 => {
                                    let cw = cur.read_u16()? as u32;
                                    let ch = cur.read_u16()? as u32;
                                    let payload_len = chunk_end.saturating_sub(cur.pos);
                                    let raw_bytes = cur.read_bytes(payload_len)?;
                                    let decoded = if cel_type == 2 {
                                        let mut dec = ZlibDecoder::new(raw_bytes);
                                        let mut buf = Vec::new();
                                        dec.read_to_end(&mut buf)?;
                                        buf
                                    } else {
                                        raw_bytes.to_vec()
                                    };

                                    let px_count = (cw as usize).saturating_mul(ch as usize);
                                    let mut indexed = vec![0u8; px_count];
                                    match color_depth {
                                        8 => {
                                            for (i, &b) in decoded.iter().take(px_count).enumerate()
                                            {
                                                indexed[i] = if b == transparent_idx {
                                                    0
                                                } else if b == 0 {
                                                    transparent_idx
                                                } else {
                                                    b
                                                };
                                            }
                                        }
                                        32 => {
                                            for i in 0..px_count {
                                                let off = i * 4;
                                                if off + 3 < decoded.len() {
                                                    indexed[i] = quantize_rgba_to_palette(
                                                        &mut doc.palette,
                                                        decoded[off],
                                                        decoded[off + 1],
                                                        decoded[off + 2],
                                                        decoded[off + 3],
                                                    );
                                                }
                                            }
                                        }
                                        16 => {
                                            for i in 0..px_count {
                                                let off = i * 2;
                                                if off + 1 < decoded.len() {
                                                    let v = decoded[off];
                                                    indexed[i] = quantize_rgba_to_palette(
                                                        &mut doc.palette,
                                                        v,
                                                        v,
                                                        v,
                                                        decoded[off + 1],
                                                    );
                                                }
                                            }
                                        }
                                        _ => {}
                                    }

                                    let cid = doc.next_cel_id;
                                    doc.next_cel_id += 1;
                                    let mut cel = Cel {
                                        id: cid,
                                        x,
                                        y,
                                        width: cw,
                                        height: ch,
                                        data: indexed,
                                        opacity,
                                    };
                                    if cel.trim() {
                                        doc.cel_pool.insert(cid, cel);
                                        doc.layer_mut(layer_id)?.cels.insert(frame_idx, cid);
                                    }
                                }
                                1 => {
                                    let linked_frame = cur.read_u16()? as usize;
                                    if let Some(&src_cid) =
                                        doc.layer(layer_id)?.cels.get(&linked_frame)
                                    {
                                        doc.layer_mut(layer_id)?.cels.insert(frame_idx, src_cid);
                                    }
                                }
                                _ => {}
                            }
                        }
                    }
                    CHUNK_TAGS => {
                        let count = cur.read_u16()? as usize;
                        cur.skip(8)?;
                        for _ in 0..count {
                            if cur.pos + 19 > chunk_end {
                                break;
                            }
                            let from_frame = cur.read_u16()? as usize;
                            let to_frame = cur.read_u16()? as usize;
                            let dir = ase_dir_to_model(cur.read_u8()?);
                            cur.skip(2)?; // repeat
                            cur.skip(6)?; // reserved
                            cur.skip(4)?; // rgb + extra
                            let tag_name = cur.read_string()?;
                            if from_frame <= to_frame {
                                doc.tags.push(FrameTag {
                                    name: tag_name,
                                    from_frame,
                                    to_frame,
                                    direction: dir,
                                });
                            }
                        }
                    }
                    _ => {}
                }

                cur.pos = chunk_end.min(bytes.len());
            }

            let frame_end = frame_start + frame_bytes;
            if frame_end > cur.pos {
                cur.pos = frame_end.min(bytes.len());
            }
        }

        if doc.layers.is_empty() {
            doc.layers.push(Layer {
                id: 1,
                name: "Layer 1".to_string(),
                visible: true,
                locked: false,
                opacity: 255,
                blend_mode: BlendMode::Normal,
                cels: BTreeMap::new(),
            });
            doc.next_layer_id = 2;
        }
        doc.active_layer_id = doc.layers[0].id;
        doc.active_frame = 0;

        // If palette came from .ase with transparent_idx != 0, ensure color 0 holds sentinel
        // and non-zero remapped colors sit at their swapped index.
        if color_depth == 8 && transparent_idx != 0 {
            let tidx = transparent_idx as usize;
            if tidx < doc.palette.colors.len() {
                doc.palette.colors.swap(0, tidx);
            }
        }

        Ok(doc)
    }
}
