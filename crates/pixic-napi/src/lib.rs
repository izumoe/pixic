use napi::bindgen_prelude::Buffer;
use napi_derive::napi;
use pixic_core::{
    render_png_bytes, BlendMode, DrawOp, PixicError, Rgb8, ViewportRenderOptions, Workspace,
};

fn to_napi_err(err: PixicError) -> napi::Error {
    napi::Error::from_reason(err.to_string())
}

#[napi(object)]
pub struct StrokePointJs {
    pub x: i32,
    pub y: i32,
}

#[napi(object)]
pub struct ViewportOptionsJs {
    pub frame: Option<u32>,
    pub viewport_width: u32,
    pub viewport_height: u32,
    pub pan_x: Option<f64>,
    pub pan_y: Option<f64>,
    pub zoom: Option<f64>,
    pub show_grid: Option<bool>,
    pub onion_skin: Option<bool>,
    pub onion_alpha: Option<u8>,
    pub symmetry_x: Option<f64>,
    pub symmetry_y: Option<f64>,
    pub show_agent_focus: Option<bool>,
}

#[napi]
pub fn core_version() -> String {
    pixic_core::core_version().to_string()
}

#[napi]
pub struct WorkspaceEngine {
    inner: Workspace,
}

#[napi]
impl WorkspaceEngine {
    #[napi(constructor)]
    pub fn new() -> Self {
        Self {
            inner: Workspace::new(),
        }
    }

    #[napi]
    pub fn create_doc(&mut self, name: String, width: u32, height: u32) -> napi::Result<u32> {
        let id = self
            .inner
            .create_doc(name, width, height)
            .map_err(to_napi_err)?;
        Ok(id as u32)
    }

    #[napi]
    pub fn open_doc_path(&mut self, path: String) -> napi::Result<u32> {
        let id = self.inner.open_doc_path(&path).map_err(to_napi_err)?;
        Ok(id as u32)
    }

    #[napi]
    pub fn export_doc_json(&self, doc_id: Option<u32>) -> napi::Result<String> {
        self.inner
            .export_doc_json(doc_id.map(u64::from))
            .map_err(to_napi_err)
    }

    #[napi]
    pub fn save_doc_path(
        &mut self,
        doc_id: Option<u32>,
        path: Option<String>,
    ) -> napi::Result<String> {
        let doc = self
            .inner
            .doc_mut(doc_id.map(u64::from))
            .map_err(to_napi_err)?;
        let target = path
            .or_else(|| doc.file_path.as_ref().map(|p| p.display().to_string()))
            .ok_or_else(|| napi::Error::from_reason("path is required to save document"))?;
        doc.save_to_path(&target).map_err(to_napi_err)?;
        Ok(target)
    }

    #[napi]
    pub fn close_doc(&mut self, doc_id: u32) -> napi::Result<()> {
        self.inner
            .close_doc(u64::from(doc_id))
            .map_err(to_napi_err)
    }

    #[napi]
    pub fn set_active_doc(&mut self, doc_id: u32) -> napi::Result<()> {
        self.inner
            .set_active_doc(u64::from(doc_id))
            .map_err(to_napi_err)
    }

    #[napi]
    pub fn list_docs_json(&self) -> napi::Result<String> {
        serde_json::to_string(&self.inner.list_docs())
            .map_err(|e| napi::Error::from_reason(e.to_string()))
    }

    #[napi]
    pub fn get_info_json(&self, doc_id: Option<u32>) -> napi::Result<String> {
        let info = self
            .inner
            .get_info(doc_id.map(u64::from))
            .map_err(to_napi_err)?;
        serde_json::to_string(&info).map_err(|e| napi::Error::from_reason(e.to_string()))
    }

    #[napi]
    pub fn begin_batch(&mut self, doc_id: Option<u32>, label: Option<String>) -> napi::Result<()> {
        let doc = self
            .inner
            .doc_mut(doc_id.map(u64::from))
            .map_err(to_napi_err)?;
        doc.begin_batch(label.unwrap_or_else(|| "ui_batch".to_string()));
        Ok(())
    }

    #[napi]
    pub fn commit_batch(&mut self, doc_id: Option<u32>) -> napi::Result<bool> {
        let doc = self
            .inner
            .doc_mut(doc_id.map(u64::from))
            .map_err(to_napi_err)?;
        Ok(doc.commit_batch())
    }

    #[napi]
    pub fn rollback_batch(&mut self, doc_id: Option<u32>) -> napi::Result<bool> {
        let doc = self
            .inner
            .doc_mut(doc_id.map(u64::from))
            .map_err(to_napi_err)?;
        Ok(doc.rollback_batch())
    }

    #[napi]
    pub fn undo(&mut self, doc_id: Option<u32>) -> napi::Result<bool> {
        let doc = self
            .inner
            .doc_mut(doc_id.map(u64::from))
            .map_err(to_napi_err)?;
        Ok(doc.undo())
    }

    #[napi]
    pub fn redo(&mut self, doc_id: Option<u32>) -> napi::Result<bool> {
        let doc = self
            .inner
            .doc_mut(doc_id.map(u64::from))
            .map_err(to_napi_err)?;
        Ok(doc.redo())
    }

    #[napi]
    pub fn add_layer(&mut self, doc_id: Option<u32>, name: String) -> napi::Result<u32> {
        let doc = self
            .inner
            .doc_mut(doc_id.map(u64::from))
            .map_err(to_napi_err)?;
        Ok(doc.add_layer(name))
    }

    #[napi]
    pub fn set_active_layer(&mut self, doc_id: Option<u32>, layer_id: u32) -> napi::Result<()> {
        let doc = self
            .inner
            .doc_mut(doc_id.map(u64::from))
            .map_err(to_napi_err)?;
        doc.set_active_layer(layer_id).map_err(to_napi_err)
    }

    #[napi]
    pub fn set_active_frame(&mut self, doc_id: Option<u32>, frame: u32) -> napi::Result<()> {
        let doc = self
            .inner
            .doc_mut(doc_id.map(u64::from))
            .map_err(to_napi_err)?;
        doc.set_active_frame(frame as usize).map_err(to_napi_err)
    }

    #[napi]
    pub fn set_layer_visible(
        &mut self,
        doc_id: Option<u32>,
        layer_id: u32,
        visible: bool,
    ) -> napi::Result<()> {
        let doc = self
            .inner
            .doc_mut(doc_id.map(u64::from))
            .map_err(to_napi_err)?;
        doc.set_layer_visible(layer_id, visible)
            .map_err(to_napi_err)
    }

    #[napi]
    pub fn set_layer_locked(
        &mut self,
        doc_id: Option<u32>,
        layer_id: u32,
        locked: bool,
    ) -> napi::Result<()> {
        let doc = self
            .inner
            .doc_mut(doc_id.map(u64::from))
            .map_err(to_napi_err)?;
        doc.set_layer_locked(layer_id, locked).map_err(to_napi_err)
    }

    #[napi]
    pub fn pick_color(
        &self,
        doc_id: Option<u32>,
        frame: Option<u32>,
        x: i32,
        y: i32,
    ) -> napi::Result<u8> {
        let doc = self.inner.doc(doc_id.map(u64::from)).map_err(to_napi_err)?;
        let f = frame.map(|v| v as usize).unwrap_or(doc.active_frame);
        doc.pick_color(f, x, y).map_err(to_napi_err)
    }

    #[napi]
    pub fn clear_agent_focus(&mut self, doc_id: Option<u32>) -> napi::Result<()> {
        let doc = self
            .inner
            .doc_mut(doc_id.map(u64::from))
            .map_err(to_napi_err)?;
        doc.last_agent_focus = None;
        Ok(())
    }

    #[napi]
    pub fn set_palette_color(
        &mut self,
        doc_id: Option<u32>,
        index: u8,
        hex: String,
    ) -> napi::Result<()> {
        let rgb = Rgb8::from_hex(&hex).map_err(to_napi_err)?;
        let doc = self
            .inner
            .doc_mut(doc_id.map(u64::from))
            .map_err(to_napi_err)?;
        doc.set_palette_color(index, rgb).map_err(to_napi_err)
    }

    #[napi]
    pub fn draw_ops_json(
        &mut self,
        doc_id: Option<u32>,
        layer_id: Option<u32>,
        frame: Option<u32>,
        ops_json: String,
    ) -> napi::Result<String> {
        let ops: Vec<DrawOp> = serde_json::from_str(&ops_json)
            .map_err(|e| napi::Error::from_reason(e.to_string()))?;
        let doc = self
            .inner
            .doc_mut(doc_id.map(u64::from))
            .map_err(to_napi_err)?;
        let lid = layer_id.unwrap_or(doc.active_layer_id);
        let f = frame.map(|v| v as usize).unwrap_or(doc.active_frame);
        let rect = doc.draw_ops(lid, f, &ops).map_err(to_napi_err)?;
        doc.last_agent_focus = None;
        serde_json::to_string(&rect).map_err(|e| napi::Error::from_reason(e.to_string()))
    }

    #[napi]
    pub fn draw_freehand_stroke(
        &mut self,
        doc_id: Option<u32>,
        layer_id: Option<u32>,
        frame: Option<u32>,
        points: Vec<StrokePointJs>,
        color: u8,
        pixel_perfect: bool,
        shading_mode: Option<bool>,
        ramp_index: Option<u32>,
        shading_highlight: Option<bool>,
        symmetry_x: Option<f64>,
        symmetry_y: Option<f64>,
    ) -> napi::Result<String> {
        let doc = self
            .inner
            .doc_mut(doc_id.map(u64::from))
            .map_err(to_napi_err)?;
        let lid = layer_id.unwrap_or(doc.active_layer_id);
        let f = frame.map(|v| v as usize).unwrap_or(doc.active_frame);
        let pts: Vec<(i32, i32)> = points.into_iter().map(|p| (p.x, p.y)).collect();
        let shading = if shading_mode.unwrap_or(false) {
            Some((ramp_index.map(|i| i as usize), shading_highlight.unwrap_or(true)))
        } else {
            None
        };
        let rect = doc
            .draw_freehand_stroke(
                lid,
                f,
                &pts,
                color,
                pixel_perfect,
                shading,
                (symmetry_x.map(|v| v as f32), symmetry_y.map(|v| v as f32)),
            )
            .map_err(to_napi_err)?;
        doc.last_agent_focus = None;
        serde_json::to_string(&rect).map_err(|e| napi::Error::from_reason(e.to_string()))
    }

    #[napi]
    pub fn rotate_cel_rotsprite(
        &mut self,
        doc_id: Option<u32>,
        layer_id: Option<u32>,
        frame: Option<u32>,
        angle_deg: f64,
    ) -> napi::Result<String> {
        let doc = self
            .inner
            .doc_mut(doc_id.map(u64::from))
            .map_err(to_napi_err)?;
        let lid = layer_id.unwrap_or(doc.active_layer_id);
        let f = frame.map(|v| v as usize).unwrap_or(doc.active_frame);
        let rect = doc
            .rotate_cel_rotsprite(lid, f, angle_deg)
            .map_err(to_napi_err)?;
        doc.last_agent_focus = None;
        serde_json::to_string(&rect).map_err(|e| napi::Error::from_reason(e.to_string()))
    }

    #[napi]
    pub fn set_layer_blend_mode(
        &mut self,
        doc_id: Option<u32>,
        layer_id: u32,
        blend_mode: String,
    ) -> napi::Result<()> {
        let mode: BlendMode = serde_json::from_str(&format!("\"{blend_mode}\""))
            .map_err(|e| napi::Error::from_reason(format!("invalid blend mode '{blend_mode}': {e}")))?;
        let doc = self
            .inner
            .doc_mut(doc_id.map(u64::from))
            .map_err(to_napi_err)?;
        doc.layer_mut(layer_id).map_err(to_napi_err)?.blend_mode = mode;
        doc.revision += 1;
        Ok(())
    }

    #[napi]
    pub fn export_sprite_sheet(
        &mut self,
        doc_id: Option<u32>,
        png_path: Option<String>,
        json_path: Option<String>,
        columns: Option<u32>,
        padding: Option<u32>,
        scale: Option<u32>,
    ) -> napi::Result<String> {
        let args = serde_json::json!({
            "doc_id": doc_id,
            "png_path": png_path,
            "json_path": json_path,
            "columns": columns,
            "padding": padding,
            "scale": scale,
        });
        let out = self
            .inner
            .call_tool("sprite_export_sheet", args)
            .map_err(to_napi_err)?;
        serde_json::to_string(&out).map_err(|e| napi::Error::from_reason(e.to_string()))
    }

    #[napi]
    pub fn render_viewport_bgra(
        &self,
        doc_id: Option<u32>,
        options: ViewportOptionsJs,
    ) -> napi::Result<Buffer> {
        let doc = self.inner.doc(doc_id.map(u64::from)).map_err(to_napi_err)?;
        let opts = ViewportRenderOptions {
            frame: options.frame.map(|v| v as usize).unwrap_or(doc.active_frame),
            viewport_width: options.viewport_width,
            viewport_height: options.viewport_height,
            pan_x: options.pan_x.unwrap_or(0.0) as f32,
            pan_y: options.pan_y.unwrap_or(0.0) as f32,
            zoom: options.zoom.unwrap_or(16.0) as f32,
            show_grid: options.show_grid.unwrap_or(true),
            onion_skin: options.onion_skin.unwrap_or(false),
            onion_alpha: options.onion_alpha.unwrap_or(96),
            symmetry_x: options.symmetry_x.map(|v| v as f32),
            symmetry_y: options.symmetry_y.map(|v| v as f32),
            show_agent_focus: options.show_agent_focus.unwrap_or(true),
        };
        let bytes = self
            .inner
            .render_viewport_bgra(doc_id.map(u64::from), &opts)
            .map_err(to_napi_err)?;
        Ok(Buffer::from(bytes))
    }

    #[napi]
    pub fn render_png(
        &self,
        doc_id: Option<u32>,
        frame: Option<u32>,
        scale: Option<u32>,
        show_grid: Option<bool>,
    ) -> napi::Result<Buffer> {
        let doc = self.inner.doc(doc_id.map(u64::from)).map_err(to_napi_err)?;
        let (_, _, bytes) = render_png_bytes(
            doc,
            frame.map(|v| v as usize),
            scale.unwrap_or(4),
            show_grid.unwrap_or(false),
        )
        .map_err(to_napi_err)?;
        Ok(Buffer::from(bytes))
    }

    #[napi]
    pub fn call_mcp_tool(&mut self, name: String, args_json: String) -> napi::Result<String> {
        let args: serde_json::Value = if args_json.trim().is_empty() {
            serde_json::json!({})
        } else {
            serde_json::from_str(&args_json)
                .map_err(|e| napi::Error::from_reason(e.to_string()))?
        };
        let out = self.inner.call_tool(&name, args).map_err(to_napi_err)?;
        serde_json::to_string(&out).map_err(|e| napi::Error::from_reason(e.to_string()))
    }
}
