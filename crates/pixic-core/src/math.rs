use std::collections::{HashSet, VecDeque};

use serde::{Deserialize, Serialize};

use crate::error::{PixicError, Result};
use crate::model::{Cel, LayerId, Palette, PaletteIndex, Rect, SpriteDocument};

#[derive(Debug, Serialize, Deserialize, Clone)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum DrawOp {
    Pixel {
        x: i32,
        y: i32,
        color: PaletteIndex,
    },
    Line {
        x0: i32,
        y0: i32,
        x1: i32,
        y1: i32,
        color: PaletteIndex,
    },
    Rect {
        x: i32,
        y: i32,
        w: u32,
        h: u32,
        color: PaletteIndex,
        #[serde(default)]
        filled: bool,
    },
    Ellipse {
        cx: i32,
        cy: i32,
        rx: u32,
        ry: u32,
        color: PaletteIndex,
        #[serde(default)]
        filled: bool,
    },
    FloodFill {
        x: i32,
        y: i32,
        color: PaletteIndex,
    },
    ReplaceIndex {
        from: PaletteIndex,
        to: PaletteIndex,
    },
    Shade {
        x: i32,
        y: i32,
        #[serde(default)]
        ramp_index: Option<usize>,
        #[serde(default = "default_true")]
        highlight: bool,
    },
}

fn default_true() -> bool {
    true
}

struct BoundsTracker {
    min_x: i32,
    min_y: i32,
    max_x: i32,
    max_y: i32,
    any: bool,
}

impl BoundsTracker {
    fn new() -> Self {
        Self {
            min_x: i32::MAX,
            min_y: i32::MAX,
            max_x: i32::MIN,
            max_y: i32::MIN,
            any: false,
        }
    }

    fn include(&mut self, x: i32, y: i32) {
        self.any = true;
        self.min_x = self.min_x.min(x);
        self.min_y = self.min_y.min(y);
        self.max_x = self.max_x.max(x);
        self.max_y = self.max_y.max(y);
    }

    fn finish(self) -> Option<Rect> {
        if !self.any {
            return None;
        }
        Some(Rect {
            x: self.min_x,
            y: self.min_y,
            w: (self.max_x - self.min_x + 1) as u32,
            h: (self.max_y - self.min_y + 1) as u32,
        })
    }
}

/// 3-point sliding-window L-corner removal for pixel-perfect freehand strokes.
pub fn filter_pixel_perfect(points: &[(i32, i32)]) -> Vec<(i32, i32)> {
    if points.len() <= 2 {
        return points.to_vec();
    }
    // Deduplicate consecutive identical points first.
    let mut deduped: Vec<(i32, i32)> = Vec::with_capacity(points.len());
    for &p in points {
        if deduped.last().copied() != Some(p) {
            deduped.push(p);
        }
    }
    if deduped.len() <= 2 {
        return deduped;
    }

    let mut out = Vec::with_capacity(deduped.len());
    out.push(deduped[0]);
    let mut i = 1;
    while i + 1 < deduped.len() {
        let p0 = *out.last().unwrap();
        let p1 = deduped[i];
        let p2 = deduped[i + 1];
        let is_l_corner = (p0.0 - p2.0).abs() == 1
            && (p0.1 - p2.1).abs() == 1
            && ((p0.0 == p1.0 && p1.1 == p2.1) || (p0.1 == p1.1 && p1.0 == p2.0));
        if is_l_corner {
            // Drop p1 so p0 steps cleanly into p2.
            i += 1;
            continue;
        }
        out.push(p1);
        i += 1;
    }
    out.push(*deduped.last().unwrap());
    out
}

/// Steps `current` along `ramp` toward highlight (`+1`) or shade (`-1`).
pub fn shading_ink_step(
    current: PaletteIndex,
    ramp: &[PaletteIndex],
    highlight: bool,
) -> Option<PaletteIndex> {
    let pos = ramp.iter().position(|&c| c == current)?;
    if highlight {
        ramp.get(pos + 1).copied().or(Some(current))
    } else if pos > 0 {
        ramp.get(pos - 1).copied()
    } else {
        Some(current)
    }
}

#[inline]
pub fn mirror_coord(coord: i32, axis: f32) -> i32 {
    (2.0 * axis).round() as i32 - 1 - coord
}

pub fn symmetric_points(
    x: i32,
    y: i32,
    symmetry_x: Option<f32>,
    symmetry_y: Option<f32>,
) -> Vec<(i32, i32)> {
    let mut pts = Vec::with_capacity(4);
    pts.push((x, y));
    let mx = symmetry_x.map(|sx| mirror_coord(x, sx));
    let my = symmetry_y.map(|sy| mirror_coord(y, sy));
    if let Some(mx) = mx {
        if mx != x {
            pts.push((mx, y));
        }
    }
    if let Some(my) = my {
        if my != y {
            pts.push((x, my));
            if let Some(mx) = mx {
                if mx != x {
                    pts.push((mx, my));
                }
            }
        }
    }
    pts
}

pub fn bresenham_points(x0: i32, y0: i32, x1: i32, y1: i32) -> Vec<(i32, i32)> {
    let mut pts = Vec::new();
    let dx = (x1 - x0).abs();
    let sx = if x0 < x1 { 1 } else { -1 };
    let dy = -(y1 - y0).abs();
    let sy = if y0 < y1 { 1 } else { -1 };
    let mut err = dx + dy;
    let mut x = x0;
    let mut y = y0;

    loop {
        pts.push((x, y));
        if x == x1 && y == y1 {
            break;
        }
        let e2 = 2 * err;
        if e2 >= dy {
            err += dy;
            x += sx;
        }
        if e2 <= dx {
            err += dx;
            y += sy;
        }
    }
    pts
}

impl SpriteDocument {
    fn validate_color(&self, color: PaletteIndex) -> Result<()> {
        if !self.palette.is_valid_draw_index(color) {
            return Err(PixicError::InvalidPaletteIndex(color));
        }
        Ok(())
    }

    pub fn draw_ops(
        &mut self,
        layer_id: LayerId,
        frame: usize,
        ops: &[DrawOp],
    ) -> Result<Option<Rect>> {
        self.validate_frame(frame)?;
        if self.layer(layer_id)?.locked {
            return Err(PixicError::LayerLocked(layer_id));
        }

        for op in ops {
            match op {
                DrawOp::Pixel { color, .. }
                | DrawOp::Line { color, .. }
                | DrawOp::Rect { color, .. }
                | DrawOp::Ellipse { color, .. }
                | DrawOp::FloodFill { color, .. } => self.validate_color(*color)?,
                DrawOp::ReplaceIndex { from, to } => {
                    self.validate_color(*from)?;
                    self.validate_color(*to)?;
                }
                DrawOp::Shade { ramp_index, .. } => {
                    if let Some(ri) = ramp_index {
                        if *ri >= self.palette.ramps.len() {
                            return Err(PixicError::InvalidArgument(format!(
                                "ramp index {ri} out of range (count: {})",
                                self.palette.ramps.len()
                            )));
                        }
                    }
                }
            }
        }

        let w = self.width as i32;
        let h = self.height as i32;

        self.with_transaction("draw_ops", |doc| {
            let cel_id = doc.snapshot_cel_before_edit(layer_id, frame)?;
            let mut tracker = BoundsTracker::new();

            fn plot(
                doc: &mut SpriteDocument,
                cel_id: u64,
                w: i32,
                h: i32,
                x: i32,
                y: i32,
                color: PaletteIndex,
                tracker: &mut BoundsTracker,
            ) {
                if x < 0 || y < 0 || x >= w || y >= h {
                    return;
                }
                if let Some(cel) = doc.cel_pool.get_mut(&cel_id) {
                    cel.set_pixel(x, y, color);
                    tracker.include(x, y);
                }
            }

            for op in ops {
                match *op {
                    DrawOp::Pixel { x, y, color } => {
                        plot(doc, cel_id, w, h, x, y, color, &mut tracker);
                    }
                    DrawOp::Line {
                        x0,
                        y0,
                        x1,
                        y1,
                        color,
                    } => {
                        for (px, py) in bresenham_points(x0, y0, x1, y1) {
                            plot(doc, cel_id, w, h, px, py, color, &mut tracker);
                        }
                    }
                    DrawOp::Rect {
                        x,
                        y,
                        w: rw,
                        h: rh,
                        color,
                        filled,
                    } => {
                        if rw == 0 || rh == 0 {
                            continue;
                        }
                        let x_end = x + rw as i32 - 1;
                        let y_end = y + rh as i32 - 1;
                        if filled {
                            for py in y..=y_end {
                                for px in x..=x_end {
                                    plot(doc, cel_id, w, h, px, py, color, &mut tracker);
                                }
                            }
                        } else {
                            for px in x..=x_end {
                                plot(doc, cel_id, w, h, px, y, color, &mut tracker);
                                plot(doc, cel_id, w, h, px, y_end, color, &mut tracker);
                            }
                            for py in (y + 1)..y_end {
                                plot(doc, cel_id, w, h, x, py, color, &mut tracker);
                                plot(doc, cel_id, w, h, x_end, py, color, &mut tracker);
                            }
                        }
                    }
                    DrawOp::Ellipse {
                        cx,
                        cy,
                        rx,
                        ry,
                        color,
                        filled,
                    } => {
                        let rx_i = rx as i64;
                        let ry_i = ry as i64;
                        if rx_i == 0 && ry_i == 0 {
                            plot(doc, cel_id, w, h, cx, cy, color, &mut tracker);
                            continue;
                        }
                        if rx_i == 0 {
                            for dy in -ry_i..=ry_i {
                                plot(doc, cel_id, w, h, cx, cy + dy as i32, color, &mut tracker);
                            }
                            continue;
                        }
                        if ry_i == 0 {
                            for dx in -rx_i..=rx_i {
                                plot(doc, cel_id, w, h, cx + dx as i32, cy, color, &mut tracker);
                            }
                            continue;
                        }

                        // Integer scanline / boundary sampling within [-rx..=rx, -ry..=ry].
                        let rx2 = rx_i * rx_i;
                        let ry2 = ry_i * ry_i;
                        let rhs = rx2 * ry2;
                        for dy in -ry_i..=ry_i {
                            for dx in -rx_i..=rx_i {
                                let lhs = dx * dx * ry2 + dy * dy * rx2;
                                if lhs <= rhs {
                                    if filled {
                                        plot(
                                            doc,
                                            cel_id,
                                            w,
                                            h,
                                            cx + dx as i32,
                                            cy + dy as i32,
                                            color,
                                            &mut tracker,
                                        );
                                    } else {
                                        // Boundary pixel: at least one 4-neighbor lies outside.
                                        let on_edge = ((dx + 1) * (dx + 1) * ry2 + dy * dy * rx2
                                            > rhs)
                                            || ((dx - 1) * (dx - 1) * ry2 + dy * dy * rx2 > rhs)
                                            || (dx * dx * ry2 + (dy + 1) * (dy + 1) * rx2 > rhs)
                                            || (dx * dx * ry2 + (dy - 1) * (dy - 1) * rx2 > rhs);
                                        if on_edge {
                                            plot(
                                                doc,
                                                cel_id,
                                                w,
                                                h,
                                                cx + dx as i32,
                                                cy + dy as i32,
                                                color,
                                                &mut tracker,
                                            );
                                        }
                                    }
                                }
                            }
                        }
                    }
                    DrawOp::FloodFill { x, y, color } => {
                        if x < 0 || y < 0 || x >= w || y >= h {
                            continue;
                        }
                        let target = doc
                            .cel_pool
                            .get(&cel_id)
                            .map(|c| c.get_pixel(x, y))
                            .unwrap_or(0);
                        if target == color {
                            continue;
                        }
                        let total = (w as usize) * (h as usize);
                        let mut visited = vec![false; total];
                        let mut queue = VecDeque::new();
                        queue.push_back((x, y));
                        visited[(y as usize) * (w as usize) + (x as usize)] = true;

                        while let Some((px, py)) = queue.pop_front() {
                            let cur = doc
                                .cel_pool
                                .get(&cel_id)
                                .map(|c| c.get_pixel(px, py))
                                .unwrap_or(0);
                            if cur != target {
                                continue;
                            }
                            plot(doc, cel_id, w, h, px, py, color, &mut tracker);

                            for (nx, ny) in [(px + 1, py), (px - 1, py), (px, py + 1), (px, py - 1)]
                            {
                                if nx >= 0 && ny >= 0 && nx < w && ny < h {
                                    let idx = (ny as usize) * (w as usize) + (nx as usize);
                                    if !visited[idx] {
                                        visited[idx] = true;
                                        queue.push_back((nx, ny));
                                    }
                                }
                            }
                        }
                    }
                    DrawOp::ReplaceIndex { from, to } => {
                        if from == to {
                            continue;
                        }
                        if from == 0 {
                            for py in 0..h {
                                for px in 0..w {
                                    let cur = doc
                                        .cel_pool
                                        .get(&cel_id)
                                        .map(|c| c.get_pixel(px, py))
                                        .unwrap_or(0);
                                    if cur == 0 {
                                        plot(doc, cel_id, w, h, px, py, to, &mut tracker);
                                    }
                                }
                            }
                        } else if let Some(cel) = doc.cel_pool.get_mut(&cel_id) {
                            let cx = cel.x;
                            let cy = cel.y;
                            let cw = cel.width as i32;
                            let ch = cel.height as i32;
                            for ly in 0..ch {
                                for lx in 0..cw {
                                    let idx = (ly as usize) * (cw as usize) + (lx as usize);
                                    if cel.data[idx] == from {
                                        cel.data[idx] = to;
                                        tracker.include(cx + lx, cy + ly);
                                    }
                                }
                            }
                        }
                    }
                    DrawOp::Shade {
                        x,
                        y,
                        ramp_index,
                        highlight,
                    } => {
                        if x >= 0 && y >= 0 && x < w && y < h {
                            let cur = doc
                                .cel_pool
                                .get(&cel_id)
                                .map(|c| c.get_pixel(x, y))
                                .unwrap_or(0);
                            if cur != 0 {
                                if let Some(next) =
                                    shade_pixel_in_palette(&doc.palette, cur, ramp_index, highlight)
                                {
                                    if next != cur {
                                        plot(doc, cel_id, w, h, x, y, next, &mut tracker);
                                    }
                                }
                            }
                        }
                    }
                }
            }

            let rect = tracker.finish();
            if rect.is_some() {
                doc.last_agent_focus = rect.clone();
            }
            Ok(rect)
        })
    }

    pub fn apply_outline_fx(
        &mut self,
        layer_id: LayerId,
        frame: usize,
        color_index: PaletteIndex,
        connectivity: u8,
    ) -> Result<Option<Rect>> {
        self.validate_frame(frame)?;
        if self.layer(layer_id)?.locked {
            return Err(PixicError::LayerLocked(layer_id));
        }
        if color_index == 0 || !self.palette.is_valid_draw_index(color_index) {
            return Err(PixicError::InvalidPaletteIndex(color_index));
        }
        if connectivity != 4 && connectivity != 8 {
            return Err(PixicError::InvalidArgument(format!(
                "connectivity must be 4 or 8, got {connectivity}"
            )));
        }

        let w = self.width as i32;
        let h = self.height as i32;
        let neighbors: &[(i32, i32)] = if connectivity == 4 {
            &[(1, 0), (-1, 0), (0, 1), (0, -1)]
        } else {
            &[
                (1, 0),
                (-1, 0),
                (0, 1),
                (0, -1),
                (1, 1),
                (1, -1),
                (-1, 1),
                (-1, -1),
            ]
        };

        self.with_transaction("fx_outline", |doc| {
            let mut to_paint = Vec::new();
            let Some(cel_id) = doc.layer(layer_id)?.cels.get(&frame).copied() else {
                return Ok(None);
            };
            let Some(cel) = doc.cel_pool.get(&cel_id) else {
                return Ok(None);
            };

            let x0 = (cel.x - 1).max(0);
            let y0 = (cel.y - 1).max(0);
            let x1 = (cel.x + cel.width as i32 + 1).min(w);
            let y1 = (cel.y + cel.height as i32 + 1).min(h);

            for y in y0..y1 {
                for x in x0..x1 {
                    if cel.get_pixel(x, y) != 0 {
                        continue;
                    }
                    let touches = neighbors
                        .iter()
                        .any(|&(dx, dy)| cel.get_pixel(x + dx, y + dy) != 0);
                    if touches {
                        to_paint.push((x, y));
                    }
                }
            }

            if to_paint.is_empty() {
                return Ok(None);
            }

            let cel_id = doc.snapshot_cel_before_edit(layer_id, frame)?;
            let mut tracker = BoundsTracker::new();
            if let Some(cel) = doc.cel_pool.get_mut(&cel_id) {
                for (x, y) in to_paint {
                    cel.set_pixel(x, y, color_index);
                    tracker.include(x, y);
                }
            }
            let rect = tracker.finish();
            if rect.is_some() {
                doc.last_agent_focus = rect.clone();
            }
            Ok(rect)
        })
    }

    /// Rasterizes a live freehand stroke (with optional 3-point pixel-perfect L-corner removal,
    /// optional ColorRamp shading ink, and optional X/Y symmetry axes) from the pre-batch snapshot
    /// when a batch is open.
    pub fn draw_freehand_stroke(
        &mut self,
        layer_id: LayerId,
        frame: usize,
        points: &[(i32, i32)],
        color: PaletteIndex,
        pixel_perfect: bool,
        shading: Option<(Option<usize>, bool)>,
        symmetry: (Option<f32>, Option<f32>),
    ) -> Result<Option<Rect>> {
        self.validate_frame(frame)?;
        if self.layer(layer_id)?.locked {
            return Err(PixicError::LayerLocked(layer_id));
        }
        if shading.is_none() {
            self.validate_color(color)?;
        } else if let Some((Some(ri), _)) = shading {
            if ri >= self.palette.ramps.len() {
                return Err(PixicError::InvalidArgument(format!(
                    "ramp index {ri} out of range (count: {})",
                    self.palette.ramps.len()
                )));
            }
        }
        if points.is_empty() {
            return Ok(None);
        }

        // Expand drag samples into a 1px connected path via Bresenham before filtering.
        let mut expanded: Vec<(i32, i32)> = Vec::with_capacity(points.len() * 2);
        for (idx, &pt) in points.iter().enumerate() {
            if idx == 0 {
                expanded.push(pt);
            } else {
                let prev = points[idx - 1];
                for (bx, by) in bresenham_points(prev.0, prev.1, pt.0, pt.1) {
                    if expanded.last().copied() != Some((bx, by)) {
                        expanded.push((bx, by));
                    }
                }
            }
        }

        let path = if pixel_perfect {
            filter_pixel_perfect(&expanded)
        } else {
            expanded
        };

        let w = self.width as i32;
        let h = self.height as i32;
        let (symmetry_x, symmetry_y) = symmetry;

        self.with_transaction("freehand_stroke", |doc| {
            let cel_id = doc.snapshot_cel_before_edit(layer_id, frame)?;
            doc.restore_cel_in_batch(cel_id);

            let mut tracker = BoundsTracker::new();
            let mut seen = HashSet::with_capacity(path.len() * 4);

            for (px, py) in path {
                for (sx_pt, sy_pt) in symmetric_points(px, py, symmetry_x, symmetry_y) {
                    if sx_pt < 0 || sy_pt < 0 || sx_pt >= w || sy_pt >= h || !seen.insert((sx_pt, sy_pt)) {
                        continue;
                    }
                    if let Some((ramp_index, highlight)) = shading {
                        let cur = doc
                            .cel_pool
                            .get(&cel_id)
                            .map(|c| c.get_pixel(sx_pt, sy_pt))
                            .unwrap_or(0);
                        if cur != 0 {
                            if let Some(next) =
                                shade_pixel_in_palette(&doc.palette, cur, ramp_index, highlight)
                            {
                                if next != cur {
                                    if let Some(cel) = doc.cel_pool.get_mut(&cel_id) {
                                        cel.set_pixel(sx_pt, sy_pt, next);
                                        tracker.include(sx_pt, sy_pt);
                                    }
                                }
                            }
                        }
                    } else if let Some(cel) = doc.cel_pool.get_mut(&cel_id) {
                        cel.set_pixel(sx_pt, sy_pt, color);
                        tracker.include(sx_pt, sy_pt);
                    }
                }
            }

            Ok(tracker.finish())
        })
    }

    /// Rotates the cel at `(layer_id, frame)` by `angle_deg` using RotSprite
    /// (8x Scale2x/EPX upscale -> inverse nearest-neighbor rotation -> center-pixel sample).
    pub fn rotate_cel_rotsprite(
        &mut self,
        layer_id: LayerId,
        frame: usize,
        angle_deg: f64,
    ) -> Result<Option<Rect>> {
        self.validate_frame(frame)?;
        if self.layer(layer_id)?.locked {
            return Err(PixicError::LayerLocked(layer_id));
        }

        let w = self.width;
        let h = self.height;

        self.with_transaction("fx_rotate", |doc| {
            let Some(cel_id) = doc.layer(layer_id)?.cels.get(&frame).copied() else {
                return Ok(None);
            };
            let Some(orig) = doc.cel_pool.get(&cel_id).cloned() else {
                return Ok(None);
            };
            if orig.width == 0 || orig.height == 0 {
                return Ok(None);
            }

            let cel_id = doc.snapshot_cel_before_edit(layer_id, frame)?;
            let mut rotated = rotsprite_rotate_cel(&orig, angle_deg, w, h);
            rotated.id = cel_id;
            let has_pixels = rotated.trim();
            let rect = if has_pixels {
                Some(Rect {
                    x: rotated.x,
                    y: rotated.y,
                    w: rotated.width,
                    h: rotated.height,
                })
            } else {
                None
            };
            doc.cel_pool.insert(cel_id, rotated);
            if rect.is_some() {
                doc.last_agent_focus = rect.clone();
            }
            Ok(rect)
        })
    }
}

fn shade_pixel_in_palette(
    palette: &Palette,
    current: PaletteIndex,
    ramp_index: Option<usize>,
    highlight: bool,
) -> Option<PaletteIndex> {
    if let Some(ri) = ramp_index {
        let ramp = palette.ramps.get(ri)?;
        return shading_ink_step(current, &ramp.indices, highlight);
    }
    for ramp in &palette.ramps {
        if let Some(next) = shading_ink_step(current, &ramp.indices, highlight) {
            return Some(next);
        }
    }
    None
}

/// 2x Scale2x/EPX upscale for crisp pixel-art diagonals without color blending.
pub fn scale2x_epx(w: u32, h: u32, src: &[PaletteIndex]) -> (u32, u32, Vec<PaletteIndex>) {
    if w == 0 || h == 0 || src.is_empty() {
        return (0, 0, Vec::new());
    }
    let dw = w * 2;
    let dh = h * 2;
    let mut dst = vec![0u8; (dw as usize) * (dh as usize)];

    let get = |x: i32, y: i32| -> PaletteIndex {
        if x < 0 || y < 0 || x >= w as i32 || y >= h as i32 {
            0
        } else {
            src[(y as usize) * (w as usize) + (x as usize)]
        }
    };

    for y in 0..h as i32 {
        for x in 0..w as i32 {
            let p = get(x, y);
            let a = get(x, y - 1);
            let b = get(x + 1, y);
            let c = get(x - 1, y);
            let d = get(x, y + 1);

            let (p0, p1, p2, p3) = if c != b && a != d {
                (
                    if c == a { c } else { p },
                    if a == b { b } else { p },
                    if d == c { c } else { p },
                    if b == d { d } else { p },
                )
            } else {
                (p, p, p, p)
            };

            let dx = (x as usize) * 2;
            let dy = (y as usize) * 2;
            let stride = dw as usize;
            dst[dy * stride + dx] = p0;
            dst[dy * stride + dx + 1] = p1;
            dst[(dy + 1) * stride + dx] = p2;
            dst[(dy + 1) * stride + dx + 1] = p3;
        }
    }

    (dw, dh, dst)
}

/// RotSprite rotation: 8x Scale2x/EPX upscale -> inverse nearest-neighbor rotation -> 8x center-pixel sample.
pub fn rotsprite_rotate_cel(cel: &Cel, angle_deg: f64, canvas_w: u32, canvas_h: u32) -> Cel {
    if cel.width == 0 || cel.height == 0 {
        return Cel::empty(cel.id, 0, 0, 0, 0);
    }
    let norm = angle_deg.rem_euclid(360.0);
    if norm.abs() < 1e-6 || (360.0 - norm).abs() < 1e-6 {
        return cel.clone();
    }

    // Pad 1 transparent pixel around the cel so outer diagonal corners expand cleanly under Scale2x.
    let pad_w = cel.width + 2;
    let pad_h = cel.height + 2;
    let pad_x = cel.x - 1;
    let pad_y = cel.y - 1;
    let mut padded = vec![0u8; (pad_w as usize) * (pad_h as usize)];
    for row in 0..cel.height as usize {
        let src_start = row * (cel.width as usize);
        let dst_start = (row + 1) * (pad_w as usize) + 1;
        padded[dst_start..dst_start + (cel.width as usize)]
            .copy_from_slice(&cel.data[src_start..src_start + (cel.width as usize)]);
    }

    let (w2, h2, buf2) = scale2x_epx(pad_w, pad_h, &padded);
    let (w4, h4, buf4) = scale2x_epx(w2, h2, &buf2);
    let (w8, h8, buf8) = scale2x_epx(w4, h4, &buf4);

    let piv_x = cel.x as f64 + (cel.width as f64) * 0.5;
    let piv_y = cel.y as f64 + (cel.height as f64) * 0.5;
    let rad = angle_deg.to_radians();
    let cos_t = rad.cos();
    let sin_t = rad.sin();

    // Rotate the padded source box corners forward to find tight destination bounds.
    let corners = [
        (pad_x as f64, pad_y as f64),
        ((pad_x + pad_w as i32) as f64, pad_y as f64),
        (pad_x as f64, (pad_y + pad_h as i32) as f64),
        ((pad_x + pad_w as i32) as f64, (pad_y + pad_h as i32) as f64),
    ];
    let mut min_x = f64::INFINITY;
    let mut min_y = f64::INFINITY;
    let mut max_x = f64::NEG_INFINITY;
    let mut max_y = f64::NEG_INFINITY;
    for (cx, cy) in corners {
        let dx = cx - piv_x;
        let dy = cy - piv_y;
        let rx = piv_x + dx * cos_t - dy * sin_t;
        let ry = piv_y + dx * sin_t + dy * cos_t;
        min_x = min_x.min(rx);
        min_y = min_y.min(ry);
        max_x = max_x.max(rx);
        max_y = max_y.max(ry);
    }

    let out_x0 = (min_x.floor() as i32).max(0);
    let out_y0 = (min_y.floor() as i32).max(0);
    let out_x1 = (max_x.ceil() as i32).min(canvas_w as i32);
    let out_y1 = (max_y.ceil() as i32).min(canvas_h as i32);

    let mut out = Cel::empty(cel.id, 0, 0, 0, 0);
    out.opacity = cel.opacity;
    if out_x1 <= out_x0 || out_y1 <= out_y0 {
        return out;
    }

    for oy in out_y0..out_y1 {
        for ox in out_x0..out_x1 {
            let dx = (ox as f64 + 0.5) - piv_x;
            let dy = (oy as f64 + 0.5) - piv_y;
            let sx = piv_x + dx * cos_t + dy * sin_t;
            let sy = piv_y - dx * sin_t + dy * cos_t;
            let ux = ((sx - pad_x as f64) * 8.0).floor() as i32;
            let uy = ((sy - pad_y as f64) * 8.0).floor() as i32;
            if ux >= 0 && uy >= 0 && ux < w8 as i32 && uy < h8 as i32 {
                let idx = buf8[(uy as usize) * (w8 as usize) + (ux as usize)];
                if idx != 0 {
                    out.set_pixel(ox, oy, idx);
                }
            }
        }
    }

    out.trim();
    out
}
