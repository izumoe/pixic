pub mod anim;
pub mod ase;
pub mod ascii;
pub mod command;
pub mod error;
pub mod math;
pub mod model;
pub mod persist;
pub mod render;
pub mod workspace;

pub use anim::AnimAction;
pub use ase::is_ase_bytes;
pub use ascii::InspectOutput;
pub use error::{PixicError, Result};
pub use math::{
    bresenham_points, filter_pixel_perfect, mirror_coord, rotsprite_rotate_cel, scale2x_epx,
    shading_ink_step, symmetric_points, DrawOp,
};
pub use model::{
    BlendMode, Cel, CelId, ColorRamp, DocId, FrameMeta, FrameTag, Layer, LayerId, LoopDirection,
    Palette, PaletteIndex, Rect, Rgb8, SpriteDocument,
};
pub use render::{
    composite_frame_rgba, composite_viewport_bgra, export_sprite_sheet, render_png_bytes,
    ViewportRenderOptions,
};
pub use workspace::{DocInfo, DocSummary, LayerInfo, Workspace};

pub fn core_version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}
