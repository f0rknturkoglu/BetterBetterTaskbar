use crate::config::{
    AppSettings, DockContentAlignment, DockEdge, DockGapUnit, DockHeightMode, DockLayout,
    DockPosition, DockSize, DockWidthMode,
};

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct RectF {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl RectF {
    pub const fn new(x: f32, y: f32, width: f32, height: f32) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    pub fn right(self) -> f32 {
        self.x + self.width
    }

    pub fn bottom(self) -> f32 {
        self.y + self.height
    }

    /// Multiplies every component (DIP <-> physical pixel conversion).
    pub fn scaled(self, s: f32) -> Self {
        Self::new(self.x * s, self.y * s, self.width * s, self.height * s)
    }

    pub fn contains(self, px: f32, py: f32) -> bool {
        px >= self.x && px <= self.right() && py >= self.y && py <= self.bottom()
    }
}

#[derive(Debug, Clone)]
pub struct DockGeometry {
    pub bar_rect: RectF,
    pub window_rect: RectF,
    pub icon_size: f32,
    pub slot_step: f32,
    pub corner_radius: f32,
    pub bar_thickness: f32,
    pub is_vertical: bool,
    pub top_gap: f32,
    pub bottom_gap: f32,
    pub max_bar_length: f32,
}

pub struct DockMetrics;

/// Horizontal transparent padding around a floating bar reserved for its drop shadow.
pub const SHADOW_PAD: f32 = 10.0;

impl DockMetrics {
    pub fn base_slot_height(size: DockSize) -> f32 {
        match size {
            DockSize::Compact => 48.0,
            DockSize::Medium => 58.0,
            DockSize::Large => 66.0,
        }
    }

    pub fn icon_size_for(settings: &AppSettings) -> f32 {
        let base = match settings.size {
            DockSize::Compact => 32.0,
            DockSize::Medium => 38.0,
            DockSize::Large => 44.0,
        };
        (base * settings.dock_scale as f32).round()
    }

    pub fn corner_radius_for(settings: &AppSettings, bar_thickness: f32) -> f32 {
        if let Some(custom) = settings.dock_corner_radius {
            return (custom as f32).clamp(0.0, bar_thickness * 0.5);
        }
        // A full-width bar is a taskbar: square, edge to edge (custom radius still wins).
        if settings.layout == DockLayout::FullWidth {
            return 0.0;
        }
        match settings.size {
            DockSize::Compact => 16.0,
            DockSize::Medium => 18.0,
            DockSize::Large => 20.0,
        }
    }

    pub fn resolve_gap(unit: DockGapUnit, px: i32, pct: i32, screen_dim: f32) -> f32 {
        match unit {
            DockGapUnit::Pixels => px.max(0) as f32,
            DockGapUnit::Percent => (screen_dim * (pct.clamp(0, 20) as f32 / 100.0)).round(),
        }
    }

    pub fn compute_bar_thickness(settings: &AppSettings, monitor_h: f32) -> f32 {
        let natural = Self::base_slot_height(settings.size) * settings.dock_scale as f32 + 12.0;
        match settings.dock_height_mode {
            DockHeightMode::Auto => natural.round(),
            DockHeightMode::Pixels => (settings.dock_height_pixels as f32).clamp(36.0, 140.0),
            DockHeightMode::Percent => {
                (monitor_h * (settings.dock_height_percent as f32 / 100.0)).clamp(36.0, 160.0)
            }
            DockHeightMode::Fill => natural.round(),
        }
    }

    pub fn compute_geometry(
        settings: &AppSettings,
        monitor_rect: RectF,
        content_length: f32,
    ) -> DockGeometry {
        let is_vertical = matches!(settings.edge, DockEdge::Left | DockEdge::Right);
        let icon_size = Self::icon_size_for(settings);
        let slot_step = icon_size + 12.0 + settings.dock_icon_padding as f32;
        let bar_thickness = Self::compute_bar_thickness(settings, monitor_rect.height);
        let corner_radius = Self::corner_radius_for(settings, bar_thickness);

        // A full-width taskbar sits flush on the screen edge, like the native one.
        let flush = settings.dock_height_mode == DockHeightMode::Fill
            || settings.layout == DockLayout::FullWidth;
        let top_gap = if flush {
            0.0
        } else {
            Self::resolve_gap(
                settings.dock_top_gap_unit,
                settings.dock_top_gap_pixels,
                settings.dock_top_gap_percent,
                if is_vertical {
                    monitor_rect.width
                } else {
                    monitor_rect.height
                },
            )
        };
        let bottom_gap = if flush {
            0.0
        } else {
            Self::resolve_gap(
                settings.dock_bottom_gap_unit,
                settings.dock_bottom_gap_pixels,
                settings.dock_bottom_gap_percent,
                if is_vertical {
                    monitor_rect.width
                } else {
                    monitor_rect.height
                },
            )
        };

        let axis_total = if is_vertical {
            monitor_rect.height
        } else {
            monitor_rect.width
        };
        let side_margin = if settings.layout == DockLayout::FullWidth
            || settings.dock_width_mode == DockWidthMode::Fill
        {
            0.0
        } else {
            12.0
        };
        let max_bar_length = (axis_total - side_margin * 2.0).max(200.0);

        let bar_length = if settings.layout == DockLayout::FullWidth {
            axis_total
        } else {
            match settings.dock_width_mode {
                DockWidthMode::Auto => (content_length + 20.0).clamp(160.0, max_bar_length),
                DockWidthMode::Pixels => {
                    (settings.dock_width_pixels as f32).clamp(200.0, max_bar_length)
                }
                DockWidthMode::Percent => (axis_total
                    * (settings.dock_width_percent as f32 / 100.0))
                    .clamp(200.0, max_bar_length),
                DockWidthMode::Fill => max_bar_length,
            }
        };

        let headroom = if settings.magnification_enabled {
            (icon_size * 0.45 + 8.0).ceil()
        } else {
            2.0
        };

        let bar_rect = match settings.edge {
            DockEdge::Bottom => {
                let x = match settings.position {
                    DockPosition::Left => monitor_rect.x + side_margin,
                    DockPosition::Right => monitor_rect.right() - side_margin - bar_length,
                    DockPosition::Center => {
                        monitor_rect.x + (monitor_rect.width - bar_length) * 0.5
                    }
                };
                let y = monitor_rect.bottom() - bottom_gap - bar_thickness;
                RectF::new(
                    x.round(),
                    y.round(),
                    bar_length.round(),
                    bar_thickness.round(),
                )
            }
            DockEdge::Top => {
                let x = match settings.position {
                    DockPosition::Left => monitor_rect.x + side_margin,
                    DockPosition::Right => monitor_rect.right() - side_margin - bar_length,
                    DockPosition::Center => {
                        monitor_rect.x + (monitor_rect.width - bar_length) * 0.5
                    }
                };
                let y = monitor_rect.y + bottom_gap;
                RectF::new(
                    x.round(),
                    y.round(),
                    bar_length.round(),
                    bar_thickness.round(),
                )
            }
            DockEdge::Left => {
                let y = match settings.position {
                    DockPosition::Left => monitor_rect.y + side_margin,
                    DockPosition::Right => monitor_rect.bottom() - side_margin - bar_length,
                    DockPosition::Center => {
                        monitor_rect.y + (monitor_rect.height - bar_length) * 0.5
                    }
                };
                let x = monitor_rect.x + bottom_gap;
                RectF::new(
                    x.round(),
                    y.round(),
                    bar_thickness.round(),
                    bar_length.round(),
                )
            }
            DockEdge::Right => {
                let y = match settings.position {
                    DockPosition::Left => monitor_rect.y + side_margin,
                    DockPosition::Right => monitor_rect.bottom() - side_margin - bar_length,
                    DockPosition::Center => {
                        monitor_rect.y + (monitor_rect.height - bar_length) * 0.5
                    }
                };
                let x = monitor_rect.right() - bottom_gap - bar_thickness;
                RectF::new(
                    x.round(),
                    y.round(),
                    bar_thickness.round(),
                    bar_length.round(),
                )
            }
        };

        // Transparent breathing room on both ends of a floating bar so its soft drop
        // shadow is not sliced off by the window edge.
        let shadow_pad = if side_margin > 0.0 {
            SHADOW_PAD.min(side_margin)
        } else {
            0.0
        };
        let window_rect = match settings.edge {
            DockEdge::Bottom => RectF::new(
                bar_rect.x - shadow_pad,
                (bar_rect.y - headroom - top_gap).max(monitor_rect.y),
                bar_rect.width + shadow_pad * 2.0,
                bar_rect.height + headroom + top_gap + bottom_gap,
            ),
            DockEdge::Top => RectF::new(
                bar_rect.x - shadow_pad,
                monitor_rect.y,
                bar_rect.width + shadow_pad * 2.0,
                bar_rect.height + headroom + top_gap + bottom_gap,
            ),
            DockEdge::Left => RectF::new(
                monitor_rect.x,
                bar_rect.y - shadow_pad,
                bar_rect.width + headroom + top_gap + bottom_gap,
                bar_rect.height + shadow_pad * 2.0,
            ),
            DockEdge::Right => RectF::new(
                (bar_rect.x - headroom - top_gap).max(monitor_rect.x),
                bar_rect.y - shadow_pad,
                bar_rect.width + headroom + top_gap + bottom_gap,
                bar_rect.height + shadow_pad * 2.0,
            ),
        };

        DockGeometry {
            bar_rect,
            window_rect,
            icon_size,
            slot_step,
            corner_radius,
            bar_thickness,
            is_vertical,
            top_gap,
            bottom_gap,
            max_bar_length,
        }
    }

    pub fn align_offset(
        alignment: DockContentAlignment,
        container_length: f32,
        content_length: f32,
    ) -> f32 {
        if content_length >= container_length {
            return 0.0;
        }
        match alignment {
            DockContentAlignment::Left => 0.0,
            DockContentAlignment::Center => (container_length - content_length) * 0.5,
            DockContentAlignment::Right => container_length - content_length,
        }
    }

    /// Computes new fixed width when dragging either outer border symmetrically.
    pub fn compute_resized_width(
        start_width: f32,
        delta_px: f32,
        dragging_left_edge: bool,
        min_width: f32,
        max_width: f32,
    ) -> i32 {
        let delta = if dragging_left_edge {
            -delta_px * 2.0
        } else {
            delta_px * 2.0
        };
        (start_width + delta).clamp(min_width, max_width).round() as i32
    }

    pub fn clamp_scroll(scroll_offset: f32, content_len: f32, viewport_len: f32) -> f32 {
        let max_scroll = (content_len - viewport_len).max(0.0);
        scroll_offset.clamp(0.0, max_scroll)
    }

    /// Computes non-overlapping top status bar, bottom dock, and remaining center work area
    /// rectangles for a single monitor when Dual Bars (`top_bar.enabled`) are active.
    pub fn compute_dual_bar_work_areas(
        monitor_bounds: RectF,
        top_bar_h: f32,
        bottom_dock_h: f32,
    ) -> (RectF, RectF, RectF) {
        let top_h = top_bar_h.clamp(0.0, monitor_bounds.height * 0.25);
        let bot_h = bottom_dock_h.clamp(0.0, (monitor_bounds.height - top_h) * 0.35);
        let top_rect = RectF::new(
            monitor_bounds.x,
            monitor_bounds.y,
            monitor_bounds.width,
            top_h,
        );
        let bot_rect = RectF::new(
            monitor_bounds.x,
            monitor_bounds.bottom() - bot_h,
            monitor_bounds.width,
            bot_h,
        );
        let work_rect = RectF::new(
            monitor_bounds.x,
            monitor_bounds.y + top_h,
            monitor_bounds.width,
            (monitor_bounds.height - top_h - bot_h).max(120.0),
        );
        (top_rect, bot_rect, work_rect)
    }
}
