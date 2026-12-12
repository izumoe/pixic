use serde_json::json;

use crate::error::{PixicError, Result};
use crate::model::{BlendMode, Rect, SpriteDocument};

#[derive(Debug, Clone)]
pub struct ViewportRenderOptions {
    pub frame: usize,
    pub viewport_width: u32,
    pub viewport_height: u32,
    pub pan_x: f32,
    pub pan_y: f32,
    pub zoom: f32,
    pub show_grid: bool,
    pub onion_skin: bool,
    pub onion_alpha: u8,
    pub symmetry_x: Option<f32>,
    pub symmetry_y: Option<f32>,
    pub show_agent_focus: bool,
}

impl Default for ViewportRenderOptions {
    fn default() -> Self {
        Self {
            frame: 0,
            viewport_width: 512,
            viewport_height: 512,
            pan_x: 0.0,
            pan_y: 0.0,
            zoom: 16.0,
            show_grid: true,
            onion_skin: false,
            onion_alpha: 96,
            symmetry_x: None,
            symmetry_y: None,
            show_agent_focus: true,
        }
    }
}

fn blend_channel(mode: BlendMode, dst: u8, src: u8) -> u8 {
    let d = dst as u32;
    let s = src as u32;
    let out = match mode {
        BlendMode::Normal => s,
        BlendMode::Multiply => (d * s + 127) / 255,
        BlendMode::Screen => 255 - ((255 - d) * (255 - s) + 127) / 255,
        BlendMode::Overlay => {
            if d < 128 {
                (2 * d * s + 127) / 255
            } else {
                255 - (2 * (255 - d) * (255 - s) + 127) / 255
            }
        }
        BlendMode::Darken => d.min(s),
        BlendMode::Lighten => d.max(s),
    };
    out.min(255) as u8
}

fn alpha_over_mode(dst: [u8; 4], src: [u8; 4], mode: BlendMode) -> [u8; 4] {
    let sa = src[3] as u32;
    if sa == 0 {
        return dst;
    }
    if dst[3] == 0 || mode == BlendMode::Normal {
        return alpha_over(dst, src);
    }
    let mixed = [
        blend_channel(mode, dst[0], src[0]),
        blend_channel(mode, dst[1], src[1]),
        blend_channel(mode, dst[2], src[2]),
        src[3],
    ];
    alpha_over(dst, mixed)
}

fn alpha_over(dst: [u8; 4], src: [u8; 4]) -> [u8; 4] {
    let sa = src[3] as u32;
    if sa == 0 {
        return dst;
    }
    if sa == 255 {
        return src;
    }
    let da = dst[3] as u32;
    let inv = 255 - sa;
    let out_a = sa + (da * inv + 127) / 255;
    if out_a == 0 {
        return [0, 0, 0, 0];
    }
    let blend = |sc: u8, dc: u8| -> u8 {
        let num = (sc as u32) * sa + (dc as u32) * da * inv / 255;
        (num / out_a).min(255) as u8
    };
    [
        blend(src[0], dst[0]),
        blend(src[1], dst[1]),
        blend(src[2], dst[2]),
        out_a.min(255) as u8,
    ]
}

fn blend_rgb_over_opaque(bg: [u8; 3], fg: [u8; 4]) -> [u8; 3] {
    let a = fg[3] as u32;
    if a == 0 {
        return bg;
    }
    if a == 255 {
        return [fg[0], fg[1], fg[2]];
    }
    let inv = 255 - a;
    [
        ((fg[0] as u32 * a + bg[0] as u32 * inv + 127) / 255) as u8,
        ((fg[1] as u32 * a + bg[1] as u32 * inv + 127) / 255) as u8,
        ((fg[2] as u32 * a + bg[2] as u32 * inv + 127) / 255) as u8,
    ]
}

/// Composites all visible layers of `frame` into straight-alpha RGBA8 pixels (`width * height * 4`).
pub fn composite_frame_rgba(doc: &SpriteDocument, frame: usize) -> Result<Vec<u8>> {
    doc.validate_frame(frame)?;
    let w = doc.width as usize;
    let h = doc.height as usize;
    let mut out = vec![0u8; w * h * 4];

    for layer in &doc.layers {
        if !layer.visible || layer.opacity == 0 {
            continue;
        }
        let Some(&cel_id) = layer.cels.get(&frame) else {
            continue;
        };
        let Some(cel) = doc.cel_pool.get(&cel_id) else {
            continue;
        };
        if cel.opacity == 0 || cel.width == 0 || cel.height == 0 {
            continue;
        }

        let effective_alpha = ((layer.opacity as u32 * cel.opacity as u32 + 127) / 255) as u8;
        let x_start = cel.x.max(0);
        let y_start = cel.y.max(0);
        let x_end = (cel.x + cel.width as i32).min(doc.width as i32);
        let y_end = (cel.y + cel.height as i32).min(doc.height as i32);

        for cy in y_start..y_end {
            for cx in x_start..x_end {
                let idx = cel.get_pixel(cx, cy);
                if let Some(rgb) = doc.palette.color_of(idx) {
                    let off = ((cy as usize) * w + (cx as usize)) * 4;
                    let dst = [out[off], out[off + 1], out[off + 2], out[off + 3]];
                    let src = [rgb.r, rgb.g, rgb.b, effective_alpha];
                    let blended = alpha_over_mode(dst, src, layer.blend_mode);
                    out[off..off + 4].copy_from_slice(&blended);
                }
            }
        }
    }

    Ok(out)
}

/// Composites the interactive viewport into packed `BGRA` bytes ready for `setImagePixels(..., { format: 'bgra' })`.
pub fn composite_viewport_bgra(
    doc: &SpriteDocument,
    options: &ViewportRenderOptions,
) -> Result<Vec<u8>> {
    doc.validate_frame(options.frame)?;
    let vw = options.viewport_width.max(1);
    let vh = options.viewport_height.max(1);
    let zoom = options.zoom.max(0.25);

    let active_rgba = composite_frame_rgba(doc, options.frame)?;
    let prev_rgba = if options.onion_skin && options.frame > 0 {
        Some(composite_frame_rgba(doc, options.frame - 1)?)
    } else {
        None
    };
    let next_rgba = if options.onion_skin && options.frame + 1 < doc.frames.len() {
        Some(composite_frame_rgba(doc, options.frame + 1)?)
    } else {
        None
    };

    let cw = doc.width as i32;
    let ch = doc.height as i32;

    let mut out = vec![0u8; (vw as usize) * (vh as usize) * 4];
    let bg_outside: [u8; 3] = [22, 22, 24];
    let checker_a: [u8; 3] = [44, 44, 48];
    let checker_b: [u8; 3] = [56, 56, 61];

    let show_grid = options.show_grid && zoom >= 4.0;
    let agent_focus: Option<&Rect> = if options.show_agent_focus {
        doc.last_agent_focus.as_ref()
    } else {
        None
    };

    for py in 0..vh {
        let cy_f = (py as f32 - options.pan_y) / zoom;
        let cy = cy_f.floor() as i32;
        for px in 0..vw {
            let cx_f = (px as f32 - options.pan_x) / zoom;
            let cx = cx_f.floor() as i32;
            let out_off = ((py as usize) * (vw as usize) + (px as usize)) * 4;

            if cx < 0 || cy < 0 || cx >= cw || cy >= ch {
                out[out_off] = bg_outside[2];
                out[out_off + 1] = bg_outside[1];
                out[out_off + 2] = bg_outside[0];
                out[out_off + 3] = 255;
                continue;
            }

            let checker = if ((cx + cy) & 1) == 0 {
                checker_a
            } else {
                checker_b
            };
            let mut rgb = checker;
            let c_off = ((cy as usize) * (doc.width as usize) + (cx as usize)) * 4;

            if let Some(prev) = &prev_rgba {
                let pa = prev[c_off + 3];
                if pa > 0 {
                    let a = ((pa as u32 * options.onion_alpha as u32) / 255) as u8;
                    rgb = blend_rgb_over_opaque(rgb, [235, 70, 70, a]);
                }
            }
            if let Some(next) = &next_rgba {
                let na = next[c_off + 3];
                if na > 0 {
                    let a = ((na as u32 * options.onion_alpha as u32) / 255) as u8;
                    rgb = blend_rgb_over_opaque(rgb, [70, 125, 240, a]);
                }
            }

            let active_px = [
                active_rgba[c_off],
                active_rgba[c_off + 1],
                active_rgba[c_off + 2],
                active_rgba[c_off + 3],
            ];
            rgb = blend_rgb_over_opaque(rgb, active_px);

            // 1px hairline pixel grid on cell edges.
            if show_grid {
                let prev_cx = (((px as i32 - 1) as f32 - options.pan_x) / zoom).floor() as i32;
                let prev_cy = (((py as i32 - 1) as f32 - options.pan_y) / zoom).floor() as i32;
                if px > 0 && cx != prev_cx || py > 0 && cy != prev_cy {
                    rgb = blend_rgb_over_opaque(rgb, [255, 255, 255, 28]);
                }
            }

            // Symmetry axes (dashed cyan guide lines).
            if let Some(sx) = options.symmetry_x {
                let line_x = (options.pan_x + sx * zoom).round() as i32;
                if px as i32 == line_x && (py & 7) < 5 {
                    rgb = blend_rgb_over_opaque(rgb, [90, 200, 250, 180]);
                }
            }
            if let Some(sy) = options.symmetry_y {
                let line_y = (options.pan_y + sy * zoom).round() as i32;
                if py as i32 == line_y && (px & 7) < 5 {
                    rgb = blend_rgb_over_opaque(rgb, [90, 200, 250, 180]);
                }
            }

            // Agent focus highlight border around last MCP inspect/draw rect.
            if let Some(focus) = agent_focus {
                let x0 = (options.pan_x + (focus.x as f32) * zoom).round() as i32;
                let y0 = (options.pan_y + (focus.y as f32) * zoom).round() as i32;
                let x1 = (options.pan_x + ((focus.x + focus.w as i32) as f32) * zoom).round() as i32;
                let y1 = (options.pan_y + ((focus.y + focus.h as i32) as f32) * zoom).round() as i32;
                let ix = px as i32;
                let iy = py as i32;
                let on_h = (iy == y0 || iy == y1 - 1) && ix >= x0 && ix < x1;
                let on_v = (ix == x0 || ix == x1 - 1) && iy >= y0 && iy < y1;
                if on_h || on_v {
                    rgb = [226, 121, 91];
                }
            }

            out[out_off] = rgb[2];
            out[out_off + 1] = rgb[1];
            out[out_off + 2] = rgb[0];
            out[out_off + 3] = 255;
        }
    }

    Ok(out)
}

/// Renders `frame` to nearest-neighbor upscaled RGBA PNG bytes (`scale` in `1..=16`).
pub fn render_png_bytes(
    doc: &SpriteDocument,
    frame: Option<usize>,
    scale: u32,
    show_grid: bool,
) -> Result<(u32, u32, Vec<u8>)> {
    if scale == 0 || scale > 16 {
        return Err(PixicError::InvalidArgument(format!(
            "scale must be 1..=16, got {scale}"
        )));
    }
    let frame_idx = frame.unwrap_or(doc.active_frame);
    let base = composite_frame_rgba(doc, frame_idx)?;
    let out_w = doc.width * scale;
    let out_h = doc.height * scale;
    let mut pixels = vec![0u8; (out_w as usize) * (out_h as usize) * 4];

    for y in 0..out_h {
        let cy = y / scale;
        let is_row_grid = show_grid && scale >= 4 && (y % scale == 0);
        for x in 0..out_w {
            let cx = x / scale;
            let is_col_grid = show_grid && scale >= 4 && (x % scale == 0);
            let src_off = ((cy as usize) * (doc.width as usize) + (cx as usize)) * 4;
            let dst_off = ((y as usize) * (out_w as usize) + (x as usize)) * 4;

            let src = [
                base[src_off],
                base[src_off + 1],
                base[src_off + 2],
                base[src_off + 3],
            ];

            if show_grid {
                // Composite over checkerboard so transparent outlines are unmistakable in vision checks.
                let checker = if ((cx + cy) & 1) == 0 {
                    [44u8, 44, 48]
                } else {
                    [58u8, 58, 64]
                };
                let mut rgb = blend_rgb_over_opaque(checker, src);
                if is_row_grid || is_col_grid {
                    rgb = blend_rgb_over_opaque(rgb, [255, 255, 255, 36]);
                }
                pixels[dst_off] = rgb[0];
                pixels[dst_off + 1] = rgb[1];
                pixels[dst_off + 2] = rgb[2];
                pixels[dst_off + 3] = 255;
            } else {
                pixels[dst_off..dst_off + 4].copy_from_slice(&src);
            }
        }
    }

    let mut buf = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut buf, out_w, out_h);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder
            .write_header()
            .map_err(|e| PixicError::Png(e.to_string()))?;
        writer
            .write_image_data(&pixels)
            .map_err(|e| PixicError::Png(e.to_string()))?;
    }

    Ok((out_w, out_h, buf))
}

/// Exports all frames into a packed PNG sprite sheet + Aseprite-style JSON metadata.
pub fn export_sprite_sheet(
    doc: &SpriteDocument,
    columns: Option<u32>,
    padding: u32,
    scale: u32,
    image_name: Option<&str>,
) -> Result<(u32, u32, Vec<u8>, String)> {
    if scale == 0 || scale > 16 {
        return Err(PixicError::InvalidArgument(format!(
            "scale must be 1..=16, got {scale}"
        )));
    }
    if padding > 64 {
        return Err(PixicError::InvalidArgument(format!(
            "padding must be 0..=64, got {padding}"
        )));
    }

    let frame_count = doc.frames.len().max(1);
    let cols = columns
        .map(|c| c.max(1) as usize)
        .unwrap_or(frame_count)
        .min(frame_count);
    let rows = (frame_count + cols - 1) / cols;

    let cell_w = doc.width * scale;
    let cell_h = doc.height * scale;
    let sheet_w = (cols as u32) * cell_w + ((cols as u32).saturating_sub(1)) * padding;
    let sheet_h = (rows as u32) * cell_h + ((rows as u32).saturating_sub(1)) * padding;
    let mut sheet = vec![0u8; (sheet_w as usize) * (sheet_h as usize) * 4];

    let mut frame_entries = Vec::with_capacity(frame_count);
    for (idx, meta) in doc.frames.iter().enumerate() {
        let rgba = composite_frame_rgba(doc, idx)?;
        let col = (idx % cols) as u32;
        let row = (idx / cols) as u32;
        let ox = col * (cell_w + padding);
        let oy = row * (cell_h + padding);

        for sy in 0..cell_h {
            let cy = (sy / scale) as usize;
            for sx in 0..cell_w {
                let cx = (sx / scale) as usize;
                let src_off = (cy * (doc.width as usize) + cx) * 4;
                let dst_off = (((oy + sy) as usize) * (sheet_w as usize) + ((ox + sx) as usize)) * 4;
                sheet[dst_off..dst_off + 4].copy_from_slice(&rgba[src_off..src_off + 4]);
            }
        }

        frame_entries.push(json!({
            "filename": format!("{}#{}", doc.name, idx),
            "frame": { "x": ox, "y": oy, "w": cell_w, "h": cell_h },
            "rotated": false,
            "trimmed": false,
            "spriteSourceSize": { "x": 0, "y": 0, "w": cell_w, "h": cell_h },
            "sourceSize": { "w": cell_w, "h": cell_h },
            "duration": meta.duration_ms,
        }));
    }

    let mut png_bytes = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut png_bytes, sheet_w, sheet_h);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder
            .write_header()
            .map_err(|e| PixicError::Png(e.to_string()))?;
        writer
            .write_image_data(&sheet)
            .map_err(|e| PixicError::Png(e.to_string()))?;
    }

    let frame_tags: Vec<_> = doc
        .tags
        .iter()
        .map(|t| {
            json!({
                "name": t.name,
                "from": t.from_frame,
                "to": t.to_frame,
                "direction": t.direction,
            })
        })
        .collect();

    let layers: Vec<_> = doc
        .layers
        .iter()
        .map(|l| {
            json!({
                "name": l.name,
                "opacity": l.opacity,
                "blendMode": l.blend_mode,
            })
        })
        .collect();

    let meta_json = json!({
        "frames": frame_entries,
        "meta": {
            "app": "pixic",
            "version": env!("CARGO_PKG_VERSION"),
            "image": image_name.unwrap_or(&format!("{}.png", doc.name)),
            "format": "RGBA8888",
            "size": { "w": sheet_w, "h": sheet_h },
            "scale": scale.to_string(),
            "frameTags": frame_tags,
            "layers": layers,
        }
    });

    let json_str = serde_json::to_string_pretty(&meta_json)?;
    Ok((sheet_w, sheet_h, png_bytes, json_str))
}
