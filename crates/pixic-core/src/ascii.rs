use std::collections::{BTreeMap, HashMap};

use serde::Serialize;

use crate::error::{PixicError, Result};
use crate::model::{LayerId, PaletteIndex, Rect, SpriteDocument};

const SYMBOL_ALPHABET: &[u8] =
    b"abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789!@#$%^&*()-_=+[]{}|;:,<>?/";

#[derive(Debug, Serialize, Clone)]
pub struct InspectOutput {
    pub doc_id: u64,
    pub layer_id: LayerId,
    pub frame: usize,
    pub rect: Rect,
    /// Maps symbol char -> palette index (`'.'` is always 0 transparent).
    pub legend: BTreeMap<char, PaletteIndex>,
    /// Maps palette index -> `#RRGGBB` hex for indices present in `legend`.
    pub palette_hex: BTreeMap<PaletteIndex, String>,
    pub mode: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rows: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rle_rows: Option<Vec<String>>,
}

fn rle_encode_chars(row: &str) -> String {
    let mut chars = row.chars();
    let Some(mut cur) = chars.next() else {
        return String::new();
    };
    let mut count = 1usize;
    let mut parts = Vec::new();
    for ch in chars {
        if ch == cur {
            count += 1;
        } else {
            parts.push(format!("{count}{cur}"));
            cur = ch;
            count = 1;
        }
    }
    parts.push(format!("{count}{cur}"));
    parts.join(" ")
}

impl SpriteDocument {
    pub fn inspect_region(
        &mut self,
        layer_id: LayerId,
        frame: usize,
        rect: Option<Rect>,
        force_rle: bool,
    ) -> Result<InspectOutput> {
        self.validate_frame(frame)?;
        let _ = self.layer(layer_id)?;

        let r = rect.unwrap_or(Rect {
            x: 0,
            y: 0,
            w: self.width,
            h: self.height,
        });

        let x0 = r.x.max(0);
        let y0 = r.y.max(0);
        let x1 = (r.x + r.w as i32).min(self.width as i32);
        let y1 = (r.y + r.h as i32).min(self.height as i32);
        if x1 <= x0 || y1 <= y0 {
            return Err(PixicError::InvalidArgument(
                "inspect rect has zero overlap with canvas".to_string(),
            ));
        }

        let clipped = Rect {
            x: x0,
            y: y0,
            w: (x1 - x0) as u32,
            h: (y1 - y0) as u32,
        };
        self.last_agent_focus = Some(clipped.clone());

        let mut index_to_char: HashMap<PaletteIndex, char> = HashMap::new();
        let mut legend: BTreeMap<char, PaletteIndex> = BTreeMap::new();
        let mut palette_hex: BTreeMap<PaletteIndex, String> = BTreeMap::new();
        let mut next_sym = 0usize;

        index_to_char.insert(0, '.');
        legend.insert('.', 0);

        let mut rows = Vec::with_capacity(clipped.h as usize);
        for y in y0..y1 {
            let mut row = String::with_capacity(clipped.w as usize);
            for x in x0..x1 {
                let idx = self.get_pixel(layer_id, frame, x, y)?;
                let ch = if let Some(&existing) = index_to_char.get(&idx) {
                    existing
                } else {
                    if next_sym >= SYMBOL_ALPHABET.len() {
                        return Err(PixicError::InvalidArgument(
                            "region contains more distinct palette indices than ASCII legend alphabet"
                                .to_string(),
                        ));
                    }
                    let sym = SYMBOL_ALPHABET[next_sym] as char;
                    next_sym += 1;
                    index_to_char.insert(idx, sym);
                    legend.insert(sym, idx);
                    if let Some(rgb) = self.palette.color_of(idx) {
                        palette_hex.insert(idx, rgb.to_hex());
                    }
                    sym
                };
                row.push(ch);
            }
            rows.push(row);
        }

        let area = (clipped.w as usize) * (clipped.h as usize);
        let use_rle = force_rle || area > 4096;
        if use_rle {
            let rle_rows = rows.iter().map(|r| rle_encode_chars(r)).collect();
            Ok(InspectOutput {
                doc_id: self.id,
                layer_id,
                frame,
                rect: clipped,
                legend,
                palette_hex,
                mode: "rle",
                rows: None,
                rle_rows: Some(rle_rows),
            })
        } else {
            Ok(InspectOutput {
                doc_id: self.id,
                layer_id,
                frame,
                rect: clipped,
                legend,
                palette_hex,
                mode: "ascii",
                rows: Some(rows),
                rle_rows: None,
            })
        }
    }

    pub fn draw_ascii(
        &mut self,
        layer_id: LayerId,
        frame: usize,
        origin_x: i32,
        origin_y: i32,
        legend: &HashMap<char, PaletteIndex>,
        rows: &[String],
    ) -> Result<Rect> {
        self.validate_frame(frame)?;
        if self.layer(layer_id)?.locked {
            return Err(PixicError::LayerLocked(layer_id));
        }
        if rows.is_empty() {
            return Err(PixicError::InvalidAsciiInput(
                "rows must not be empty".to_string(),
            ));
        }
        for &idx in legend.values() {
            if !self.palette.is_valid_draw_index(idx) {
                return Err(PixicError::InvalidPaletteIndex(idx));
            }
        }

        let lookup = |ch: char| -> Option<PaletteIndex> {
            legend.get(&ch).copied().or_else(|| match ch {
                '.' | ' ' => Some(0),
                _ => None,
            })
        };

        let mut max_row_len = 0u32;
        for (ry, row) in rows.iter().enumerate() {
            let mut count = 0u32;
            for ch in row.chars() {
                if lookup(ch).is_none() {
                    return Err(PixicError::InvalidAsciiInput(format!(
                        "character '{ch}' at row {ry} missing from legend"
                    )));
                }
                count += 1;
            }
            max_row_len = max_row_len.max(count);
        }
        if max_row_len == 0 {
            return Err(PixicError::InvalidAsciiInput(
                "rows contain no characters".to_string(),
            ));
        }

        let w = self.width as i32;
        let h = self.height as i32;

        self.with_transaction("draw_ascii", |doc| {
            let cel_id = doc.snapshot_cel_before_edit(layer_id, frame)?;
            if let Some(cel) = doc.cel_pool.get_mut(&cel_id) {
                for (ry, row) in rows.iter().enumerate() {
                    let y = origin_y + ry as i32;
                    if y < 0 || y >= h {
                        continue;
                    }
                    for (rx, ch) in row.chars().enumerate() {
                        let x = origin_x + rx as i32;
                        if x < 0 || x >= w {
                            continue;
                        }
                        let color = lookup(ch).unwrap_or(0);
                        cel.set_pixel(x, y, color);
                    }
                }
            }
            let rect = Rect {
                x: origin_x.max(0),
                y: origin_y.max(0),
                w: max_row_len.min((w - origin_x.max(0)).max(0) as u32),
                h: (rows.len() as u32).min((h - origin_y.max(0)).max(0) as u32),
            };
            doc.last_agent_focus = Some(rect.clone());
            Ok(rect)
        })
    }
}
