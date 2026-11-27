pub mod autohide;
pub mod fisheye;
pub mod metrics;

pub use autohide::{pointer_hits_trigger_zone, rects_overlap, AutoHideController, AutoHideState};
pub use fisheye::FisheyeLayout;
pub use metrics::{DockGeometry, DockMetrics, RectF};
