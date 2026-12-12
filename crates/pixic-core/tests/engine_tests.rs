use std::collections::HashMap;

use pixic_core::{
    filter_pixel_perfect, shading_ink_step, AnimAction, DrawOp, LoopDirection, Rect, Rgb8,
    SpriteDocument, ViewportRenderOptions, Workspace,
};
use serde_json::json;

#[test]
fn draw_ascii_inspect_undo_redo_and_png_roundtrip() {
    let mut ws = Workspace::new();
    let created = ws
        .call_tool(
            "workspace_create_doc",
            json!({ "name": "hero", "width": 16, "height": 16 }),
        )
        .unwrap();
    let doc_id = created["doc_id"].as_u64().unwrap();

    // Draw a small 4x4 sprite via ASCII art.
    let rows = vec![
        ".aa.".to_string(),
        "abba".to_string(),
        "abba".to_string(),
        ".aa.".to_string(),
    ];
    ws.call_tool(
        "sprite_draw_ascii",
        json!({
            "doc_id": doc_id,
            "x": 6,
            "y": 6,
            "legend": { ".": 0, "a": 1, "b": 7 },
            "rows": rows,
        }),
    )
    .unwrap();

    // Outline fx should ring the non-zero pixels with index 16 (cream white).
    ws.call_tool(
        "sprite_fx_outline",
        json!({ "doc_id": doc_id, "color_index": 16, "connectivity": 4 }),
    )
    .unwrap();

    let inspected = ws
        .call_tool(
            "sprite_inspect",
            json!({
                "doc_id": doc_id,
                "rect": { "x": 5, "y": 5, "w": 6, "h": 6 },
            }),
        )
        .unwrap();
    assert_eq!(inspected["mode"], "ascii");
    let insp_rows = inspected["rows"].as_array().unwrap();
    assert_eq!(insp_rows.len(), 6);
    // (6, 5) is diagonal to (7, 6) so stays '.' under 4-connectivity; (7, 5) and (6, 6) get outlined.
    let legend = inspected["legend"].as_object().unwrap();
    let outline_sym = legend
        .iter()
        .find(|(_, v)| v.as_u64() == Some(16))
        .unwrap()
        .0
        .chars()
        .next()
        .unwrap();
    assert_eq!(insp_rows[0].as_str().unwrap().chars().nth(1).unwrap(), '.');
    assert_eq!(insp_rows[0].as_str().unwrap().chars().nth(2).unwrap(), outline_sym);
    assert_eq!(insp_rows[1].as_str().unwrap().chars().nth(1).unwrap(), outline_sym);

    // Undo the outline fx -> outline pixel (7,5) returns to transparent (0).
    ws.call_tool("sprite_undo", json!({ "doc_id": doc_id }))
        .unwrap();
    assert_eq!(ws.doc(Some(doc_id)).unwrap().get_pixel(1, 0, 7, 5).unwrap(), 0);
    assert_eq!(ws.doc(Some(doc_id)).unwrap().get_pixel(1, 0, 7, 7).unwrap(), 7);

    // Redo restores the outline.
    ws.call_tool("sprite_redo", json!({ "doc_id": doc_id }))
        .unwrap();
    assert_eq!(ws.doc(Some(doc_id)).unwrap().get_pixel(1, 0, 7, 5).unwrap(), 16);

    // Render PNG at 4x with grid and verify valid PNG signature.
    let png_res = ws
        .call_tool(
            "sprite_render_png",
            json!({ "doc_id": doc_id, "scale": 4, "show_grid": true }),
        )
        .unwrap();
    assert_eq!(png_res["width"], 64);
    assert_eq!(png_res["height"], 64);
    use base64::Engine as _;
    let png_bytes = base64::engine::general_purpose::STANDARD
        .decode(png_res["base64"].as_str().unwrap())
        .unwrap();
    assert_eq!(&png_bytes[..8], b"\x89PNG\r\n\x1a\n");
}

#[test]
fn batch_collapses_multiple_strokes_into_single_undo() {
    let mut doc = SpriteDocument::new(1, "drag", 16, 16).unwrap();
    doc.begin_batch("stroke");
    doc.draw_ops(
        1,
        0,
        &[DrawOp::Pixel {
            x: 1,
            y: 1,
            color: 7,
        }],
    )
    .unwrap();
    doc.draw_ops(
        1,
        0,
        &[DrawOp::Pixel {
            x: 2,
            y: 1,
            color: 7,
        }],
    )
    .unwrap();
    doc.draw_ops(
        1,
        0,
        &[DrawOp::Pixel {
            x: 3,
            y: 1,
            color: 7,
        }],
    )
    .unwrap();
    assert!(doc.commit_batch());
    assert_eq!(doc.undo_stack.len(), 1);
    assert_eq!(doc.get_pixel(1, 0, 3, 1).unwrap(), 7);

    assert!(doc.undo());
    assert_eq!(doc.get_pixel(1, 0, 1, 1).unwrap(), 0);
    assert_eq!(doc.get_pixel(1, 0, 2, 1).unwrap(), 0);
    assert_eq!(doc.get_pixel(1, 0, 3, 1).unwrap(), 0);
}

#[test]
fn linked_cels_and_animation_tags_undo_cleanly() {
    let mut doc = SpriteDocument::new(1, "anim", 8, 8).unwrap();
    doc.draw_ops(
        1,
        0,
        &[DrawOp::Rect {
            x: 1,
            y: 1,
            w: 3,
            h: 3,
            color: 9,
            filled: true,
        }],
    )
    .unwrap();
    doc.manage_anim(AnimAction::InsertFrame {
        at: None,
        duration_ms: Some(120),
    })
    .unwrap();
    doc.manage_anim(AnimAction::LinkCel {
        layer_id: 1,
        source_frame: 0,
        target_frame: 1,
    })
    .unwrap();
    doc.manage_anim(AnimAction::AddTag {
        name: "idle".to_string(),
        from_frame: 0,
        to_frame: 1,
        direction: LoopDirection::PingPong,
    })
    .unwrap();

    // Mutating frame 1 updates linked frame 0 too.
    doc.draw_ops(
        1,
        1,
        &[DrawOp::Pixel {
            x: 5,
            y: 5,
            color: 15,
        }],
    )
    .unwrap();
    assert_eq!(doc.get_pixel(1, 0, 5, 5).unwrap(), 15);
    assert_eq!(doc.tags.len(), 1);

    // Undo pixel edit -> restores linked cel on both frames.
    assert!(doc.undo());
    assert_eq!(doc.get_pixel(1, 0, 5, 5).unwrap(), 0);
    assert_eq!(doc.get_pixel(1, 1, 5, 5).unwrap(), 0);
}

#[test]
fn flood_fill_replace_index_and_pixel_perfect_and_shading() {
    let mut doc = SpriteDocument::new(1, "ops", 8, 8).unwrap();
    doc.draw_ops(
        1,
        0,
        &[
            DrawOp::Rect {
                x: 0,
                y: 0,
                w: 6,
                h: 6,
                color: 1,
                filled: false,
            },
            DrawOp::FloodFill {
                x: 2,
                y: 2,
                color: 7,
            },
            DrawOp::ReplaceIndex { from: 7, to: 10 },
        ],
    )
    .unwrap();
    assert_eq!(doc.get_pixel(1, 0, 2, 2).unwrap(), 10);
    assert_eq!(doc.get_pixel(1, 0, 7, 7).unwrap(), 0);

    // Pixel-perfect drops L-corner pixel (1, 0) between (0, 0) and (1, 1).
    let raw = vec![(0, 0), (1, 0), (1, 1), (2, 1), (2, 2)];
    let filtered = filter_pixel_perfect(&raw);
    assert_eq!(filtered, vec![(0, 0), (1, 1), (2, 2)]);

    // Shading ink steps along ramp.
    let ramp = &[2, 5, 7, 10, 13, 15];
    assert_eq!(shading_ink_step(7, ramp, true), Some(10));
    assert_eq!(shading_ink_step(7, ramp, false), Some(5));
}

#[test]
fn persist_project_json_and_viewport_bgra() {
    let mut doc = SpriteDocument::new(1, "persist", 16, 16).unwrap();
    let mut legend = HashMap::new();
    legend.insert('x', 14u8);
    legend.insert('.', 0u8);
    doc.draw_ascii(1, 0, 2, 2, &legend, &["xx".to_string(), "xx".to_string()])
        .unwrap();

    let json = doc.to_project_json().unwrap();
    let loaded = SpriteDocument::from_project_json(2, &json).unwrap();
    assert_eq!(loaded.get_pixel(1, 0, 2, 2).unwrap(), 14);
    assert_eq!(loaded.get_pixel(1, 0, 3, 3).unwrap(), 14);
    assert_eq!(loaded.get_pixel(1, 0, 0, 0).unwrap(), 0);

    let bgra = pixic_core::composite_viewport_bgra(
        &loaded,
        &ViewportRenderOptions {
            frame: 0,
            viewport_width: 32,
            viewport_height: 32,
            pan_x: 0.0,
            pan_y: 0.0,
            zoom: 2.0,
            show_grid: false,
            onion_skin: false,
            onion_alpha: 96,
            symmetry_x: None,
            symmetry_y: None,
            show_agent_focus: false,
        },
    )
    .unwrap();
    assert_eq!(bgra.len(), 32 * 32 * 4);
    // Canvas (2,2) at zoom 2 maps to screen (4,4). Color 14 is Rgb8(109, 194, 202) -> BGRA [202, 194, 109, 255].
    let off = (4 * 32 + 4) * 4;
    assert_eq!(&bgra[off..off + 4], &[202, 194, 109, 255]);
}

#[test]
fn inspect_switches_to_rle_for_large_regions() {
    let mut doc = SpriteDocument::new(1, "big", 100, 100).unwrap();
    doc.draw_ops(
        1,
        0,
        &[DrawOp::Pixel {
            x: 10,
            y: 10,
            color: 7,
        }],
    )
    .unwrap();
    let out = doc
        .inspect_region(
            1,
            0,
            Some(Rect {
                x: 0,
                y: 0,
                w: 100,
                h: 100,
            }),
            false,
        )
        .unwrap();
    assert_eq!(out.mode, "rle");
    assert!(out.rows.is_none());
    let rle_rows = out.rle_rows.unwrap();
    assert_eq!(rle_rows[0], "100.");
    assert_eq!(rle_rows[10], "10. 1a 89.");
    let _ = Rgb8::from_hex("#E2795B").unwrap();
}

#[test]
fn pick_color_respects_layer_order_visibility_and_lock() {
    let mut doc = SpriteDocument::new(1, "layers", 8, 8).unwrap();
    doc.draw_ops(1, 0, &[DrawOp::Pixel { x: 2, y: 2, color: 7 }])
        .unwrap();
    let layer2 = doc.add_layer("Top");
    doc.draw_ops(layer2, 0, &[DrawOp::Pixel { x: 2, y: 2, color: 14 }])
        .unwrap();
    assert_eq!(doc.pick_color(0, 2, 2).unwrap(), 14);

    doc.set_layer_visible(layer2, false).unwrap();
    assert_eq!(doc.pick_color(0, 2, 2).unwrap(), 7);

    doc.set_layer_locked(1, true).unwrap();
    assert!(doc.draw_ops(1, 0, &[DrawOp::Pixel { x: 1, y: 1, color: 5 }]).is_err());
}

#[test]
fn live_freehand_pixel_perfect_and_shading_ink() {
    let mut doc = SpriteDocument::new(1, "pp", 8, 8).unwrap();

    // Simulate incremental drag events forming an L-staircase:
    // (0,0) -> (1,0) -> (1,1) -> (2,1) -> (2,2).
    doc.begin_batch("pp_stroke");
    doc.draw_freehand_stroke(1, 0, &[(0, 0), (1, 0)], 7, true, None, (None, None))
        .unwrap();
    doc.draw_freehand_stroke(
        1,
        0,
        &[(0, 0), (1, 0), (1, 1)],
        7,
        true,
        None,
        (None, None),
    )
    .unwrap();
    doc.draw_freehand_stroke(
        1,
        0,
        &[(0, 0), (1, 0), (1, 1), (2, 1), (2, 2)],
        7,
        true,
        None,
        (None, None),
    )
    .unwrap();
    assert!(doc.commit_batch());

    // L-corner pixels (1,0) and (2,1) must be cleanly dropped.
    assert_eq!(doc.get_pixel(1, 0, 0, 0).unwrap(), 7);
    assert_eq!(doc.get_pixel(1, 0, 1, 0).unwrap(), 0);
    assert_eq!(doc.get_pixel(1, 0, 1, 1).unwrap(), 7);
    assert_eq!(doc.get_pixel(1, 0, 2, 1).unwrap(), 0);
    assert_eq!(doc.get_pixel(1, 0, 2, 2).unwrap(), 7);

    // Shading ink (highlight along warm ramp [2,5,7,10,13,15]) steps 7 -> 10 once even with duplicate points.
    doc.begin_batch("shade");
    doc.draw_freehand_stroke(
        1,
        0,
        &[(0, 0), (0, 0), (1, 1), (2, 2)],
        0,
        false,
        Some((Some(1), true)),
        (None, None),
    )
    .unwrap();
    assert!(doc.commit_batch());
    assert_eq!(doc.get_pixel(1, 0, 0, 0).unwrap(), 10);
    assert_eq!(doc.get_pixel(1, 0, 1, 1).unwrap(), 10);

    // Shade dark (-1) via DrawOp::Shade steps 10 -> 7.
    doc.draw_ops(
        1,
        0,
        &[DrawOp::Shade {
            x: 1,
            y: 1,
            ramp_index: None,
            highlight: false,
        }],
    )
    .unwrap();
    assert_eq!(doc.get_pixel(1, 0, 1, 1).unwrap(), 7);
}

#[test]
fn rotsprite_rotation_preserves_pixels_and_undoes() {
    let mut doc = SpriteDocument::new(1, "rot", 16, 16).unwrap();
    doc.draw_ops(
        1,
        0,
        &[DrawOp::Rect {
            x: 4,
            y: 6,
            w: 8,
            h: 4,
            color: 14,
            filled: true,
        }],
    )
    .unwrap();

    let rect = doc.rotate_cel_rotsprite(1, 0, 45.0).unwrap();
    assert!(rect.is_some());
    // Center pixel remains filled; newly rotated diagonal pixel (5,5) fills while (11,6) clears.
    assert_eq!(doc.get_pixel(1, 0, 8, 8).unwrap(), 14);
    assert_eq!(doc.get_pixel(1, 0, 5, 5).unwrap(), 14);
    assert_eq!(doc.get_pixel(1, 0, 11, 6).unwrap(), 0);

    assert!(doc.undo());
    assert_eq!(doc.get_pixel(1, 0, 5, 5).unwrap(), 0);
    assert_eq!(doc.get_pixel(1, 0, 11, 6).unwrap(), 14);
}

#[test]
fn ase_binary_roundtrip_preserves_layers_links_tags_palette_and_blend() {
    let mut doc = SpriteDocument::new(1, "hero", 16, 16).unwrap();
    doc.set_palette_color(17, Rgb8::new(18, 171, 52)).unwrap();
    doc.draw_ops(
        1,
        0,
        &[DrawOp::Rect {
            x: 2,
            y: 2,
            w: 4,
            h: 4,
            color: 17,
            filled: true,
        }],
    )
    .unwrap();

    let l2 = doc.add_layer("Shadow");
    doc.layer_mut(l2).unwrap().blend_mode = pixic_core::BlendMode::Multiply;
    doc.layer_mut(l2).unwrap().opacity = 180;
    doc.draw_ops(l2, 0, &[DrawOp::Pixel { x: 3, y: 3, color: 7 }])
        .unwrap();

    doc.manage_anim(AnimAction::InsertFrame {
        at: None,
        duration_ms: Some(150),
    })
    .unwrap();
    doc.manage_anim(AnimAction::InsertFrame {
        at: None,
        duration_ms: Some(220),
    })
    .unwrap();
    doc.manage_anim(AnimAction::LinkCel {
        layer_id: 1,
        source_frame: 0,
        target_frame: 2,
    })
    .unwrap();
    doc.manage_anim(AnimAction::AddTag {
        name: "walk".to_string(),
        from_frame: 0,
        to_frame: 2,
        direction: LoopDirection::PingPong,
    })
    .unwrap();

    let ase_bytes = doc.to_ase_bytes().unwrap();
    assert!(pixic_core::is_ase_bytes(&ase_bytes));

    let loaded = SpriteDocument::from_ase_bytes(2, "hero", &ase_bytes).unwrap();
    assert_eq!(loaded.width, 16);
    assert_eq!(loaded.height, 16);
    assert_eq!(loaded.palette.colors[17], Rgb8::new(18, 171, 52));
    assert_eq!(loaded.layers.len(), 2);
    assert_eq!(loaded.layers[1].name, "Shadow");
    assert_eq!(loaded.layers[1].blend_mode, pixic_core::BlendMode::Multiply);
    assert_eq!(loaded.layers[1].opacity, 180);
    assert_eq!(loaded.frames.len(), 3);
    assert_eq!(loaded.frames[1].duration_ms, 150);
    assert_eq!(loaded.frames[2].duration_ms, 220);
    assert_eq!(loaded.tags.len(), 1);
    assert_eq!(loaded.tags[0].name, "walk");
    assert_eq!(loaded.tags[0].direction, LoopDirection::PingPong);

    // Linked cel on layer 1 frame 0 & frame 2 shares the same CelId and pixels.
    assert_eq!(loaded.layers[0].cels.get(&0), loaded.layers[0].cels.get(&2));
    assert_eq!(loaded.get_pixel(loaded.layers[0].id, 2, 3, 3).unwrap(), 17);
    assert_eq!(loaded.get_pixel(loaded.layers[1].id, 0, 3, 3).unwrap(), 7);
}

#[test]
fn blend_modes_and_sprite_sheet_export() {
    let mut doc = SpriteDocument::new(1, "sheet", 8, 8).unwrap();
    doc.draw_ops(1, 0, &[DrawOp::Pixel { x: 1, y: 1, color: 16 }]) // cream white (222,238,214)
        .unwrap();
    let l2 = doc.add_layer("Tint");
    doc.layer_mut(l2).unwrap().blend_mode = pixic_core::BlendMode::Multiply;
    doc.draw_ops(l2, 0, &[DrawOp::Pixel { x: 1, y: 1, color: 7 }]) // crimson (208,70,72)
        .unwrap();

    let rgba = pixic_core::composite_frame_rgba(&doc, 0).unwrap();
    let off = (1 * 8 + 1) * 4;
    // Multiply darkens (222*208/255 = 181, 238*70/255 = 65).
    assert!(rgba[off] < 200 && rgba[off + 1] < 80);

    doc.manage_anim(AnimAction::InsertFrame {
        at: None,
        duration_ms: Some(120),
    })
    .unwrap();
    doc.manage_anim(AnimAction::AddTag {
        name: "idle".to_string(),
        from_frame: 0,
        to_frame: 1,
        direction: LoopDirection::Forward,
    })
    .unwrap();

    let (sw, sh, png_bytes, meta_json) =
        pixic_core::export_sprite_sheet(&doc, Some(2), 2, 2, Some("sheet.png")).unwrap();
    // 2 cols of (8*2)=16 + 2px padding = 34 width; 1 row of 16 height.
    assert_eq!((sw, sh), (34, 16));
    assert_eq!(&png_bytes[..8], b"\x89PNG\r\n\x1a\n");

    let meta: serde_json::Value = serde_json::from_str(&meta_json).unwrap();
    assert_eq!(meta["frames"].as_array().unwrap().len(), 2);
    assert_eq!(meta["frames"][1]["frame"]["x"], 18);
    assert_eq!(meta["frames"][1]["duration"], 120);
    assert_eq!(meta["meta"]["frameTags"][0]["name"], "idle");
    assert_eq!(meta["meta"]["layers"][1]["blendMode"], "multiply");
}

#[test]
fn open_doc_path_deduplicates_already_open_files_and_supports_select_close() {
    let dir = std::env::temp_dir().join(format!("pixic-ws-dedup-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file_path = dir.join("sprite.pixic.json");

    let mut ws = Workspace::new();
    let doc1 = ws
        .call_tool(
            "workspace_create_doc",
            json!({ "name": "one", "width": 8, "height": 8 }),
        )
        .unwrap()["doc_id"]
        .as_u64()
        .unwrap();
    ws.call_tool(
        "workspace_save_doc",
        json!({ "doc_id": doc1, "path": file_path.to_string_lossy() }),
    )
    .unwrap();

    let doc2 = ws
        .call_tool(
            "workspace_create_doc",
            json!({ "name": "two", "width": 8, "height": 8 }),
        )
        .unwrap()["doc_id"]
        .as_u64()
        .unwrap();
    assert_eq!(ws.active_doc_id, Some(doc2));

    // Reopening the same path (via a non-canonical relative/dot segment) focuses doc1 without creating a duplicate.
    let dot_path = dir.join(".").join("sprite.pixic.json");
    let reopened = ws
        .call_tool(
            "workspace_open_doc",
            json!({ "path": dot_path.to_string_lossy() }),
        )
        .unwrap();
    assert_eq!(reopened["doc_id"].as_u64().unwrap(), doc1);
    assert_eq!(ws.active_doc_id, Some(doc1));
    assert_eq!(ws.list_docs().len(), 2);

    // Select & close work via MCP tool dispatch.
    ws.call_tool("workspace_select_doc", json!({ "doc_id": doc2 }))
        .unwrap();
    assert_eq!(ws.active_doc_id, Some(doc2));
    ws.call_tool("workspace_close_doc", json!({ "doc_id": doc2 }))
        .unwrap();
    assert_eq!(ws.list_docs().len(), 1);
    assert_eq!(ws.active_doc_id, Some(doc1));

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn symmetry_mirrors_even_and_odd_axes_and_renders_guides() {
    // Even 8x8 canvas: axis at 4.0 mirrors x <-> 7 - x, y <-> 7 - y.
    assert_eq!(
        pixic_core::symmetric_points(1, 2, Some(4.0), Some(4.0)),
        vec![(1, 2), (6, 2), (1, 5), (6, 5)]
    );
    // Odd 7x7 canvas: axis at 3.5 mirrors x <-> 6 - x and deduplicates center x=3.
    assert_eq!(
        pixic_core::symmetric_points(3, 1, Some(3.5), Some(3.5)),
        vec![(3, 1), (3, 5)]
    );
    assert_eq!(
        pixic_core::symmetric_points(3, 3, Some(3.5), Some(3.5)),
        vec![(3, 3)]
    );

    // Pixel-perfect freehand + 4-way symmetry on 8x8.
    let mut doc = SpriteDocument::new(1, "sym", 8, 8).unwrap();
    doc.begin_batch("sym_pp");
    doc.draw_freehand_stroke(
        1,
        0,
        &[(0, 0), (1, 0), (1, 1)],
        14,
        true,
        None,
        (Some(4.0), Some(4.0)),
    )
    .unwrap();
    assert!(doc.commit_batch());

    // L-corner (1,0) dropped; (0,0) and (1,1) mirrored into all 4 quadrants.
    assert_eq!(doc.get_pixel(1, 0, 1, 0).unwrap(), 0);
    assert_eq!(doc.get_pixel(1, 0, 6, 0).unwrap(), 0);
    for (x, y) in [(0, 0), (7, 0), (0, 7), (7, 7), (1, 1), (6, 1), (1, 6), (6, 6)] {
        assert_eq!(doc.get_pixel(1, 0, x, y).unwrap(), 14, "expected ({x},{y}) filled");
    }

    // Odd 7x7 shading ink on the center column does not double-shade.
    let mut odd_doc = SpriteDocument::new(2, "odd", 7, 7).unwrap();
    odd_doc
        .draw_ops(1, 0, &[DrawOp::Pixel { x: 3, y: 1, color: 7 }])
        .unwrap();
    odd_doc.begin_batch("odd_shade");
    odd_doc
        .draw_freehand_stroke(
            1,
            0,
            &[(3, 1)],
            0,
            false,
            Some((Some(1), true)),
            (Some(3.5), None),
        )
        .unwrap();
    assert!(odd_doc.commit_batch());
    assert_eq!(odd_doc.get_pixel(1, 0, 3, 1).unwrap(), 10);

    // Symmetry guide renders cyan tint onto the viewport BGRA buffer at pan_x + sx * zoom.
    let plain = pixic_core::composite_viewport_bgra(
        &doc,
        &ViewportRenderOptions {
            frame: 0,
            viewport_width: 32,
            viewport_height: 32,
            pan_x: 0.0,
            pan_y: 0.0,
            zoom: 4.0,
            show_grid: false,
            onion_skin: false,
            onion_alpha: 96,
            symmetry_x: None,
            symmetry_y: None,
            show_agent_focus: false,
        },
    )
    .unwrap();
    let guided = pixic_core::composite_viewport_bgra(
        &doc,
        &ViewportRenderOptions {
            frame: 0,
            viewport_width: 32,
            viewport_height: 32,
            pan_x: 0.0,
            pan_y: 0.0,
            zoom: 4.0,
            show_grid: false,
            onion_skin: false,
            onion_alpha: 96,
            symmetry_x: Some(4.0),
            symmetry_y: Some(4.0),
            show_agent_focus: false,
        },
    )
    .unwrap();
    // At screen x = 4.0 * 4 = 16, y = 1 (dash active since 1 & 7 < 5), blue channel increases.
    let off_v = (1 * 32 + 16) * 4;
    assert!(guided[off_v] > plain[off_v]);
    // At screen y = 4.0 * 4 = 16, x = 1 (dash active), blue channel increases.
    let off_h = (16 * 32 + 1) * 4;
    assert!(guided[off_h] > plain[off_h]);
}

#[test]
fn draw_ascii_defaults_transparent_chars_and_unwraps_quoted_legend_keys() {
    let mut ws = Workspace::new();
    let created = ws
        .call_tool(
            "workspace_create_doc",
            json!({ "name": "ascii_defaults", "width": 6, "height": 4 }),
        )
        .unwrap();
    let doc_id = created["doc_id"].as_u64().unwrap();

    // '.' and ' ' default to 0 when omitted from legend; quoted 1-char keys unwrap cleanly.
    ws.call_tool(
        "sprite_draw_ascii",
        json!({
            "doc_id": doc_id,
            "legend": { "\"a\"": 7, "'b'": 14 },
            "rows": [
                ".ab .",
                " a b ",
            ],
        }),
    )
    .unwrap();

    let doc = ws.doc(Some(doc_id)).unwrap();
    assert_eq!(doc.get_pixel(1, 0, 0, 0).unwrap(), 0);
    assert_eq!(doc.get_pixel(1, 0, 1, 0).unwrap(), 7);
    assert_eq!(doc.get_pixel(1, 0, 2, 0).unwrap(), 14);
    assert_eq!(doc.get_pixel(1, 0, 3, 0).unwrap(), 0);
    assert_eq!(doc.get_pixel(1, 0, 4, 0).unwrap(), 0);
    assert_eq!(doc.get_pixel(1, 0, 0, 1).unwrap(), 0);
    assert_eq!(doc.get_pixel(1, 0, 1, 1).unwrap(), 7);

    // Explicit '.' in legend still overrides the transparent default.
    ws.call_tool(
        "sprite_draw_ascii",
        json!({
            "doc_id": doc_id,
            "legend": { "\".\"": 1, "a": 15 },
            "rows": [".a."],
        }),
    )
    .unwrap();
    let doc = ws.doc(Some(doc_id)).unwrap();
    assert_eq!(doc.get_pixel(1, 0, 0, 0).unwrap(), 1);
    assert_eq!(doc.get_pixel(1, 0, 1, 0).unwrap(), 15);
    assert_eq!(doc.get_pixel(1, 0, 2, 0).unwrap(), 1);

    // Multi-char keys and genuinely unmapped characters still fail loudly.
    assert!(ws
        .call_tool(
            "sprite_draw_ascii",
            json!({
                "doc_id": doc_id,
                "legend": { "ab": 1 },
                "rows": ["a"],
            }),
        )
        .is_err());
    assert!(ws
        .call_tool(
            "sprite_draw_ascii",
            json!({
                "doc_id": doc_id,
                "legend": { "\"ab\"": 1 },
                "rows": ["a"],
            }),
        )
        .is_err());
    assert!(ws
        .call_tool(
            "sprite_draw_ascii",
            json!({
                "doc_id": doc_id,
                "legend": { "a": 1 },
                "rows": ["a?"],
            }),
        )
        .is_err());
}

#[test]
fn export_doc_json_and_workspace_import_json_preserve_pixels_and_metadata() {
    let mut src = Workspace::new();
    let doc_id = src.create_doc("cat", 4, 4).unwrap();
    src.call_tool(
        "sprite_draw_ops",
        json!({
            "doc_id": doc_id,
            "ops": [{ "op": "pixel", "x": 1, "y": 2, "color": 10 }],
        }),
    )
    .unwrap();
    src.doc_mut(Some(doc_id)).unwrap().file_path = Some(std::path::PathBuf::from("/tmp/cat.pixic.json"));
    let exported = src.export_doc_json(Some(doc_id)).unwrap();

    let mut dst = Workspace::new();
    dst.create_doc("Untitled", 8, 8).unwrap();
    let imported = dst
        .call_tool(
            "workspace_import_json",
            json!({
                "json": exported,
                "file_path": "/tmp/cat.pixic.json",
                "dirty": true,
            }),
        )
        .unwrap();
    let imported_id = imported["doc_id"].as_u64().unwrap();
    assert_eq!(imported_id, 2);
    assert_eq!(imported["name"], "cat");
    assert_eq!(imported["dirty"], true);
    assert_eq!(imported["file_path"], "/tmp/cat.pixic.json");
    assert_eq!(dst.doc(Some(imported_id)).unwrap().get_pixel(1, 0, 1, 2).unwrap(), 10);
}
