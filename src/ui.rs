use crate::config::{Action, Config, MenuItem, Rgba};
use cairo::{Context, Format, ImageSurface, Operator};
use pango::FontDescription;
use smithay_client_toolkit::{
    compositor::{CompositorHandler, CompositorState, Region},
    delegate_compositor, delegate_keyboard, delegate_layer, delegate_output, delegate_pointer,
    delegate_registry, delegate_seat, delegate_shm, delegate_subcompositor,
    output::{OutputHandler, OutputState},
    registry::{ProvidesRegistryState, RegistryState},
    registry_handlers,
    seat::{
        Capability, SeatHandler, SeatState,
        keyboard::{KeyEvent, KeyboardHandler, Keysym, Modifiers},
        pointer::{BTN_LEFT, BTN_MIDDLE, BTN_RIGHT, PointerEvent, PointerEventKind, PointerHandler},
    },
    shell::{
        WaylandSurface,
        wlr_layer::{
            Anchor, KeyboardInteractivity, Layer, LayerShell, LayerShellHandler, LayerSurface,
            LayerSurfaceConfigure,
        },
    },
    shm::{Shm, ShmHandler, slot::SlotPool},
    subcompositor::SubcompositorState,
};
use std::f64::consts::PI;
use wayland_client::{
    Connection, Dispatch, QueueHandle,
    globals::registry_queue_init,
    protocol::{
        wl_keyboard, wl_output, wl_pointer, wl_seat, wl_shm, wl_subsurface::WlSubsurface,
        wl_surface::{self, WlSurface},
    },
};
use wayland_protocols::wp::{
    fractional_scale::v1::client::{
        wp_fractional_scale_manager_v1::WpFractionalScaleManagerV1,
        wp_fractional_scale_v1::{self, WpFractionalScaleV1},
    },
    viewporter::client::{wp_viewport::WpViewport, wp_viewporter::WpViewporter},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum HitZone {
    Center,
    Slice(usize),
    Outside,
}

struct Palette {
    bg: Rgba,
    border: Rgba,
    text: Rgba,
    segments: Vec<Rgba>,
}

impl Palette {
    fn from_config(cfg: &Config) -> Self {
        let a = &cfg.appearance;
        let default_hexes = [
            "#f7dc6f", "#9ab16c", "#f7b7d2", "#b9cef2", "#f6b88e", "#8fd3c8", "#c5b3f6", "#e8958f",
        ];
        let fallback = Rgba {
            r: 0.96,
            g: 0.86,
            b: 0.44,
            a: 1.0,
        };
        let segments: Vec<Rgba> = if a.palette.is_empty() {
            default_hexes
                .iter()
                .map(|h| Rgba::parse_hex(h, fallback))
                .collect()
        } else {
            a.palette
                .iter()
                .map(|h| Rgba::parse_hex(h, fallback))
                .collect()
        };

        Self {
            bg: Rgba::parse_hex(
                &a.background_color,
                Rgba {
                    r: 0.09,
                    g: 0.09,
                    b: 0.12,
                    a: 0.93,
                },
            ),
            border: Rgba::parse_hex(
                &a.border_color,
                Rgba {
                    r: 1.0,
                    g: 1.0,
                    b: 1.0,
                    a: 0.15,
                },
            ),
            text: Rgba::parse_hex(
                &a.text_color,
                Rgba {
                    r: 0.96,
                    g: 0.95,
                    b: 0.93,
                    a: 1.0,
                },
            ),
            segments,
        }
    }

    fn segment_color(&self, idx: usize, item: &MenuItem) -> Rgba {
        let base = self.segments[idx % self.segments.len()];
        item.color
            .as_deref()
            .map(|h| Rgba::parse_hex(h, base))
            .unwrap_or(base)
    }
}

fn luminance(c: Rgba) -> f64 {
    0.299 * c.r + 0.587 * c.g + 0.114 * c.b
}

fn contrasting_ink(bg: Rgba) -> Rgba {
    if luminance(bg) > 0.55 {
        Rgba {
            r: 0.08,
            g: 0.09,
            b: 0.12,
            a: 0.94,
        }
    } else {
        Rgba {
            r: 0.97,
            g: 0.97,
            b: 0.98,
            a: 0.98,
        }
    }
}

/// Compact Wayland rendering path:
/// - Parent fullscreen `LayerSurface` attaches a 1×1 single-pixel SHM buffer (4 bytes!) stretched
///   via `wp_viewport` for zero-CPU GPU backdrop dimming and fullscreen pointer hit capture.
/// - Child `wl_subsurface` covers only the tight bounding box around the radial ring (~400×400 px),
///   cutting SHM memory by ~20–40× on 4K/HiDPI monitors and making hover redraws sub-millisecond.
struct CompactOverlay {
    _viewporter: WpViewporter,
    _subcompositor: SubcompositorState,
    parent_viewport: WpViewport,
    backdrop_pool: SlotPool,
    backdrop_size: (u32, u32),
    menu_subsurface: WlSubsurface,
    menu_surface: WlSurface,
    menu_viewport: WpViewport,
    subsurface_pos: Option<(i32, i32)>,
}

struct RingLayout {
    ring_r: f64,
    thickness: f64,
    gap_px: f64,
    cx: f64,
    cy: f64,
    is_arc_style: bool,
    is_donut_style: bool,
}

struct RadialApp {
    registry_state: RegistryState,
    seat_state: SeatState,
    output_state: OutputState,
    shm: Shm,
    pool: SlotPool,
    layer: LayerSurface,
    compact: Option<CompactOverlay>,
    _fractional_scale_mgr: Option<WpFractionalScaleManagerV1>,
    _fractional_scale: Option<WpFractionalScaleV1>,

    keyboard: Option<wl_keyboard::WlKeyboard>,
    pointer: Option<wl_pointer::WlPointer>,

    config: Config,
    palette: Palette,
    icon_font: FontDescription,
    label_font: FontDescription,
    small_font: FontDescription,

    width: u32,
    height: u32,
    scale: i32,
    fractional_scale_120: Option<u32>,
    configured: bool,

    /// Menu origin in logical surface coordinates; locked on first pointer enter/motion.
    origin: Option<(f64, f64)>,
    /// Computed collision-free orbit radius for the current menu level.
    effective_orbit_r: f64,
    pointer_pos: Option<(f64, f64)>,
    hit: HitZone,
    /// Stack of submenu indices from root.
    path: Vec<usize>,
    /// If true, forces menu to center of screen instead of waiting for cursor.
    force_center: bool,

    exit: bool,
    selected_action: Option<Action>,
}

impl RadialApp {
    fn current_items(&self) -> &[MenuItem] {
        let mut items = self.config.items.as_slice();
        for &idx in &self.path {
            if let Some(item) = items.get(idx)
                && !item.submenu.is_empty()
            {
                items = item.submenu.as_slice();
            } else {
                break;
            }
        }
        items
    }

    fn current_breadcrumb(&self) -> Option<String> {
        if self.path.is_empty() {
            return None;
        }
        let mut names = Vec::with_capacity(self.path.len());
        let mut items = self.config.items.as_slice();
        for &idx in &self.path {
            if let Some(item) = items.get(idx) {
                names.push(item.label.as_str());
                items = item.submenu.as_slice();
            }
        }
        if names.is_empty() {
            None
        } else {
            Some(names.join(" › "))
        }
    }

    fn ui_scale(&self) -> f64 {
        self.config.appearance.scale.clamp(0.65, 2.2)
    }

    fn effective_inner_radius(&self) -> f64 {
        (self.config.appearance.inner_radius * self.ui_scale()).max(28.0)
    }

    fn effective_pixel_scale(&self) -> f64 {
        if let Some(s120) = self.fractional_scale_120 {
            (s120 as f64 / 120.0).max(1.0)
        } else {
            self.scale.max(1) as f64
        }
    }

    fn clamp_origin(&self, x: f64, y: f64) -> (f64, f64) {
        let s = self.ui_scale();
        let pad = self.effective_orbit_r + 36.0 * s;
        let w = self.width as f64;
        let h = self.height as f64;
        let cx = if w > pad * 2.0 {
            x.clamp(pad, w - pad)
        } else {
            w * 0.5
        };
        let cy = if h > pad * 2.0 {
            y.clamp(pad, h - pad)
        } else {
            h * 0.5
        };
        (cx, cy)
    }

    fn compute_ring_layout(&self, cx: f64, cy: f64) -> RingLayout {
        let app = &self.config.appearance;
        let n = self.current_items().len();
        let s = self.ui_scale();
        let is_arc_style = app.shape.eq_ignore_ascii_case("arc");
        let is_donut_style = app.shape.eq_ignore_ascii_case("donut");

        let thickness = if is_donut_style { 34.0 * s } else { 28.0 * s };
        let gap_px = if is_donut_style { 0.0 } else { 7.0 * s };

        let r_in_req = self.effective_inner_radius();
        let min_r_for_count = compute_ring_min_radius(n, thickness, gap_px);
        let min_r_for_center = r_in_req + thickness * 0.5 + 8.0 * s;
        let ring_r = (app.radius * s).max(min_r_for_count).max(min_r_for_center);

        let outer_extent = ring_r + thickness * 0.5 + 16.0 * s;
        let w_screen = self.width as f64;
        let h_screen = self.height as f64;
        let clamped_cx = if w_screen > outer_extent * 2.0 {
            cx.clamp(outer_extent, w_screen - outer_extent)
        } else {
            w_screen * 0.5
        };
        let clamped_cy = if h_screen > outer_extent * 2.0 {
            cy.clamp(outer_extent, h_screen - outer_extent)
        } else {
            h_screen * 0.5
        };

        RingLayout {
            ring_r,
            thickness,
            gap_px,
            cx: clamped_cx,
            cy: clamped_cy,
            is_arc_style,
            is_donut_style,
        }
    }

    fn compute_hit(&self, px: f64, py: f64) -> HitZone {
        let Some((cx, cy)) = self.origin else {
            return HitZone::Outside;
        };
        let n = self.current_items().len();
        if n == 0 {
            return HitZone::Outside;
        }
        let s = self.ui_scale();
        let center_hit_r = (self.effective_orbit_r - 22.0 * s)
            .min(self.effective_inner_radius())
            .max(26.0 * s);
        hit_test_radial(
            px - cx,
            py - cy,
            center_hit_r,
            self.effective_orbit_r + 28.0 * s,
            n,
        )
    }

    fn activate_slice(&mut self, idx: usize) {
        let Some(item) = self.current_items().get(idx).cloned() else {
            return;
        };
        if item.is_submenu() {
            self.path.push(idx);
            if let Some((px, py)) = self.pointer_pos {
                self.hit = self.compute_hit(px, py);
            }
        } else {
            self.selected_action = item.action;
            self.exit = true;
        }
    }

    fn go_back_or_open_config(&mut self) {
        if self.path.pop().is_some() {
            if let Some((px, py)) = self.pointer_pos {
                self.hit = self.compute_hit(px, py);
            }
        } else {
            self.selected_action = Some(Action::OpenConfig);
            self.exit = true;
        }
    }

    fn go_back_or_close(&mut self) {
        if self.path.pop().is_some() {
            if let Some((px, py)) = self.pointer_pos {
                self.hit = self.compute_hit(px, py);
            }
        } else {
            self.exit = true;
        }
    }

    fn commit_compact_backdrop(&mut self) {
        let Some(compact) = self.compact.as_mut() else {
            return;
        };
        if compact.backdrop_size == (self.width, self.height) {
            return;
        }

        let Ok((buffer, canvas)) =
            compact
                .backdrop_pool
                .create_buffer(1, 1, 4, wl_shm::Format::Argb8888)
        else {
            return;
        };

        let dim = self.config.appearance.dim_screen;
        if dim > 0.001 {
            let a = (dim.clamp(0.0, 0.85) * 255.0).round() as u8;
            // Premultiplied dark tint (0.02, 0.03, 0.05) in little-endian ARGB8888 [B, G, R, A]
            let r = ((0.02 * a as f64).round() as u8).min(a);
            let g = ((0.03 * a as f64).round() as u8).min(a);
            let b = ((0.05 * a as f64).round() as u8).min(a);
            canvas[0] = b;
            canvas[1] = g;
            canvas[2] = r;
            canvas[3] = a;
        } else {
            canvas[0..4].fill(0);
        }

        let wl_surf = self.layer.wl_surface();
        compact
            .parent_viewport
            .set_destination(self.width as i32, self.height as i32);
        wl_surf.set_buffer_scale(1);
        wl_surf.damage_buffer(0, 0, 1, 1);
        if buffer.attach_to(wl_surf).is_ok() {
            wl_surf.commit();
            compact.backdrop_size = (self.width, self.height);
        }
    }

    fn draw(&mut self, _qh: &QueueHandle<Self>) {
        if !self.configured || self.width == 0 || self.height == 0 {
            return;
        }

        if self.compact.is_some() {
            self.draw_compact();
        } else {
            self.draw_fullscreen_fallback();
        }
    }

    fn draw_compact(&mut self) {
        // 1) Ensure the 1×1 fullscreen backdrop is committed (4 bytes SHM, GPU-stretched).
        self.commit_compact_backdrop();

        let Some((raw_cx, raw_cy)) = self.origin else {
            return;
        };

        let layout = self.compute_ring_layout(raw_cx, raw_cy);
        self.effective_orbit_r = layout.ring_r;
        self.origin = Some((layout.cx, layout.cy));

        let s = self.ui_scale();
        let has_crumb = !self.path.is_empty();
        let outer_r = layout.ring_r + layout.thickness * 0.5 + 16.0 * s;
        let half_w = outer_r
            .max(if has_crumb { 170.0 * s } else { 0.0 })
            .ceil() as i32;
        let top_pad = (outer_r + if has_crumb { 34.0 * s } else { 4.0 * s }).ceil() as i32;
        let bot_pad = (outer_r + 6.0 * s).ceil() as i32;

        let box_w = (half_w * 2).max(2);
        let box_h = (top_pad + bot_pad).max(2);

        let sub_x = (layout.cx - half_w as f64).round() as i32;
        let sub_y = (layout.cy - top_pad as f64).round() as i32;
        let local_cx = layout.cx - sub_x as f64;
        let local_cy = layout.cy - sub_y as f64;

        let pix_scale = self.effective_pixel_scale();
        let buf_w = ((box_w as f64 * pix_scale).round() as i32).max(1);
        let buf_h = ((box_h as f64 * pix_scale).round() as i32).max(1);
        let stride = buf_w * 4;

        let Ok((buffer, canvas)) =
            self.pool
                .create_buffer(buf_w, buf_h, stride, wl_shm::Format::Argb8888)
        else {
            return;
        };

        canvas.fill(0);

        // SAFETY: `canvas` lives for the entire lifetime of `surface` and `cr`,
        // which are dropped before `buffer.attach_to(...)`.
        let surface_res = unsafe {
            ImageSurface::create_for_data_unsafe(
                canvas.as_mut_ptr(),
                Format::ARgb32,
                buf_w,
                buf_h,
                stride,
            )
        };

        if let Ok(surface) = surface_res {
            if let Ok(cr) = Context::new(&surface) {
                cr.scale(buf_w as f64 / box_w as f64, buf_h as f64 / box_h as f64);
                self.render_menu(&cr, &layout, local_cx, local_cy, false);
            }
            surface.flush();
        }

        let Some(compact) = self.compact.as_mut() else {
            return;
        };
        let menu_surf = &compact.menu_surface;
        compact.menu_viewport.set_destination(box_w, box_h);
        menu_surf.set_buffer_scale(1);
        menu_surf.damage_buffer(0, 0, buf_w, buf_h);
        if buffer.attach_to(menu_surf).is_ok() {
            menu_surf.commit();
        }

        if compact.subsurface_pos != Some((sub_x, sub_y)) {
            compact.menu_subsurface.set_position(sub_x, sub_y);
            compact.subsurface_pos = Some((sub_x, sub_y));
            // Per Wayland spec, wl_subsurface.set_position is applied on parent surface commit.
            self.layer.wl_surface().commit();
        }
    }

    fn draw_fullscreen_fallback(&mut self) {
        let scale = self.scale.max(1);
        let buf_w = (self.width as i32) * scale;
        let buf_h = (self.height as i32) * scale;
        let stride = buf_w * 4;

        let layout = self.origin.map(|(raw_cx, raw_cy)| {
            let l = self.compute_ring_layout(raw_cx, raw_cy);
            self.effective_orbit_r = l.ring_r;
            self.origin = Some((l.cx, l.cy));
            l
        });

        let Ok((buffer, canvas)) =
            self.pool
                .create_buffer(buf_w, buf_h, stride, wl_shm::Format::Argb8888)
        else {
            return;
        };

        canvas.fill(0);

        if let Some(layout) = layout {
            // SAFETY: `canvas` lives for the entire lifetime of `surface` and `cr`,
            // which are dropped before `buffer.attach_to(...)`.
            let surface_res = unsafe {
                ImageSurface::create_for_data_unsafe(
                    canvas.as_mut_ptr(),
                    Format::ARgb32,
                    buf_w,
                    buf_h,
                    stride,
                )
            };

            if let Ok(surface) = surface_res {
                if let Ok(cr) = Context::new(&surface) {
                    cr.scale(scale as f64, scale as f64);
                    self.render_menu(&cr, &layout, layout.cx, layout.cy, true);
                }
                surface.flush();
            }
        }

        let wl_surf = self.layer.wl_surface();
        wl_surf.set_buffer_scale(scale);
        wl_surf.damage_buffer(0, 0, buf_w, buf_h);
        if buffer.attach_to(wl_surf).is_ok() {
            wl_surf.commit();
        }
    }

    fn render_menu(
        &self,
        cr: &Context,
        layout: &RingLayout,
        cx: f64,
        cy: f64,
        paint_backdrop: bool,
    ) {
        let app = &self.config.appearance;
        let items = self.current_items();
        let n = items.len();
        let s = self.ui_scale();
        if n == 0 {
            return;
        }

        if paint_backdrop && app.dim_screen > 0.001 {
            cr.set_operator(Operator::Source);
            cr.set_source_rgba(0.02, 0.03, 0.05, app.dim_screen.clamp(0.0, 0.85));
            let _ = cr.paint();
            cr.set_operator(Operator::Over);
        }

        let ring_r = layout.ring_r;
        let thickness = layout.thickness;
        let gap_px = layout.gap_px;
        let is_arc_style = layout.is_arc_style;
        let is_donut_style = layout.is_donut_style;
        let step = 2.0 * PI / (n as f64);
        let r_in_req = self.effective_inner_radius();

        // Optional subtle guide ring behind segments
        if app.show_orbit_ring {
            cr.arc(cx, cy, ring_r, 0.0, 2.0 * PI);
            cr.set_source_rgba(
                self.palette.border.r,
                self.palette.border.g,
                self.palette.border.b,
                (self.palette.border.a * 0.7).clamp(0.08, 0.35),
            );
            cr.set_line_width(1.0);
            let _ = cr.stroke();
        }

        let cap_plus_gap_angle = if is_donut_style {
            0.0
        } else {
            (thickness + gap_px) / ring_r
        };
        let half_span = ((step - cap_plus_gap_angle) * 0.5).max(0.001);

        // 1) Draw inactive segments first, hovered segment last so it pops cleanly above.
        let hovered_idx = match self.hit {
            HitZone::Slice(active) if active < n => Some(active),
            _ => None,
        };

        for pass in 0..2 {
            for (i, item) in items.iter().enumerate() {
                let is_hovered = hovered_idx == Some(i);
                if (pass == 0 && is_hovered) || (pass == 1 && !is_hovered) {
                    continue;
                }

                let seg_color = self.palette.segment_color(i, item);
                let mid = -PI / 2.0 + (i as f64) * step;
                let (sin_m, cos_m) = mid.sin_cos();

                let a0 = mid - half_span;
                let a1 = mid + half_span;

                let r_draw = if is_hovered {
                    ring_r + 3.5 * s
                } else {
                    ring_r
                };

                if is_arc_style {
                    let cushion_r = r_draw - 3.0 * s;
                    let cushion_w = thickness * 0.76;
                    let outer_r = r_draw + thickness * 0.36;
                    let outer_w = if is_hovered { 5.5 * s } else { 4.2 * s };

                    cr.new_path();
                    cr.arc(cx, cy, cushion_r, a0, a1);
                    cr.set_line_cap(cairo::LineCap::Round);
                    cr.set_line_width(cushion_w);
                    cr.set_source_rgba(
                        seg_color.r,
                        seg_color.g,
                        seg_color.b,
                        if is_hovered { 0.34 } else { 0.20 },
                    );
                    let _ = cr.stroke();

                    cr.new_path();
                    cr.arc(cx, cy, outer_r, a0, a1);
                    cr.set_line_cap(cairo::LineCap::Round);
                    cr.set_line_width(outer_w);
                    cr.set_source_rgba(
                        seg_color.r,
                        seg_color.g,
                        seg_color.b,
                        if is_hovered { 1.0 } else { 0.90 },
                    );
                    let _ = cr.stroke();

                    let ix = cx + cushion_r * cos_m;
                    let iy = cy + cushion_r * sin_m;
                    let sym = item_symbol(item);
                    let icon_col = if is_hovered {
                        self.palette.text
                    } else {
                        Rgba {
                            r: self.palette.text.r,
                            g: self.palette.text.g,
                            b: self.palette.text.b,
                            a: 0.85,
                        }
                    };
                    draw_centered_desc(cr, &sym, &self.icon_font, ix, iy, icon_col);
                } else {
                    let w_draw = if is_hovered {
                        thickness + 4.0 * s
                    } else {
                        thickness
                    };

                    // Soft subtle shadow under each capsule
                    cr.new_path();
                    cr.arc(cx, cy + 2.5 * s, r_draw, a0, a1);
                    cr.set_line_cap(cairo::LineCap::Round);
                    cr.set_line_width(w_draw);
                    cr.set_source_rgba(0.0, 0.0, 0.0, if is_hovered { 0.30 } else { 0.18 });
                    let _ = cr.stroke();

                    // Main curved capsule stroke
                    cr.new_path();
                    cr.arc(cx, cy, r_draw, a0, a1);
                    cr.set_line_cap(cairo::LineCap::Round);
                    cr.set_line_width(w_draw);
                    let alpha = if is_hovered { 1.0 } else { 0.92 };
                    cr.set_source_rgba(seg_color.r, seg_color.g, seg_color.b, alpha);
                    let _ = cr.stroke();

                    // Crisp highlight rim when hovered
                    if is_hovered && !is_donut_style {
                        cr.new_path();
                        cr.arc(cx, cy, r_draw + w_draw * 0.5 + 2.0 * s, a0, a1);
                        cr.set_line_cap(cairo::LineCap::Round);
                        cr.set_line_width(2.0 * s);
                        cr.set_source_rgba(seg_color.r, seg_color.g, seg_color.b, 0.75);
                        let _ = cr.stroke();
                    }

                    // Clean contrasting icon inside the capsule
                    let ix = cx + r_draw * cos_m;
                    let iy = cy + r_draw * sin_m;
                    let sym = item_symbol(item);
                    let ink = contrasting_ink(seg_color);
                    draw_centered_desc(cr, &sym, &self.icon_font, ix, iy, ink);

                    // Subtle submenu dot near the outer edge of the capsule
                    if item.is_submenu() {
                        let dot_r = r_draw + w_draw * 0.30;
                        cr.arc(cx + dot_r * cos_m, cy + dot_r * sin_m, 2.1 * s, 0.0, 2.0 * PI);
                        cr.set_source_rgba(ink.r, ink.g, ink.b, 0.65);
                        let _ = cr.fill();
                    }
                }
            }
        }

        // 2) Clean center readout disc
        let center_r = (ring_r - thickness * 0.5 - 8.0 * s)
            .min(r_in_req + 10.0 * s)
            .max(34.0 * s);
        let center_hovered = self.hit == HitZone::Center;

        cr.arc(cx, cy + 2.0 * s, center_r, 0.0, 2.0 * PI);
        cr.set_source_rgba(0.0, 0.0, 0.0, 0.28);
        let _ = cr.fill();

        cr.arc(cx, cy, center_r, 0.0, 2.0 * PI);
        cr.set_source_rgba(
            self.palette.bg.r,
            self.palette.bg.g,
            self.palette.bg.b,
            self.palette.bg.a.max(0.92),
        );
        let _ = cr.fill_preserve();
        cr.set_source_rgba(
            self.palette.border.r,
            self.palette.border.g,
            self.palette.border.b,
            if center_hovered {
                0.65
            } else {
                self.palette.border.a.max(0.18)
            },
        );
        cr.set_line_width(1.2);
        let _ = cr.stroke();

        // Center readout content
        let max_center_w = ((center_r * 1.65) as i32).max(40);
        match self.hit {
            HitZone::Slice(idx) => {
                if let Some(item) = items.get(idx) {
                    let seg_col = self.palette.segment_color(idx, item);
                    cr.arc(cx, cy - 13.0 * s, 4.0 * s, 0.0, 2.0 * PI);
                    cr.set_source_rgba(seg_col.r, seg_col.g, seg_col.b, 1.0);
                    let _ = cr.fill();

                    draw_centered_clamped(
                        cr,
                        &item.label,
                        &self.label_font,
                        cx,
                        cy + 2.0 * s,
                        max_center_w,
                        self.palette.text,
                    );

                    if item.is_submenu() {
                        let sub_col = Rgba {
                            r: self.palette.text.r,
                            g: self.palette.text.g,
                            b: self.palette.text.b,
                            a: 0.55,
                        };
                        draw_centered_clamped(
                            cr,
                            "submenú ›",
                            &self.small_font,
                            cx,
                            cy + 17.0 * s,
                            max_center_w,
                            sub_col,
                        );
                    }
                }
            }
            HitZone::Center => {
                if !self.path.is_empty() {
                    draw_centered_desc(
                        cr,
                        "←",
                        &self.icon_font,
                        cx,
                        cy - 6.0 * s,
                        self.palette.text,
                    );
                    let muted = Rgba {
                        r: self.palette.text.r,
                        g: self.palette.text.g,
                        b: self.palette.text.b,
                        a: 0.65,
                    };
                    draw_centered_clamped(
                        cr,
                        "Volver",
                        &self.small_font,
                        cx,
                        cy + 12.0 * s,
                        max_center_w,
                        muted,
                    );
                } else {
                    draw_centered_desc(
                        cr,
                        "⚙",
                        &self.icon_font,
                        cx,
                        cy - 6.0 * s,
                        self.palette.text,
                    );
                    let muted = Rgba {
                        r: self.palette.text.r,
                        g: self.palette.text.g,
                        b: self.palette.text.b,
                        a: 0.65,
                    };
                    draw_centered_clamped(
                        cr,
                        "Config",
                        &self.small_font,
                        cx,
                        cy + 12.0 * s,
                        max_center_w,
                        muted,
                    );
                }
            }
            HitZone::Outside => {
                let muted = Rgba {
                    r: self.palette.text.r,
                    g: self.palette.text.g,
                    b: self.palette.text.b,
                    a: 0.45,
                };
                draw_centered_desc(cr, "✕", &self.icon_font, cx, cy, muted);
            }
        }

        // Subtle breadcrumb pill above ring when inside a submenu
        if let Some(crumb) = self.current_breadcrumb() {
            let pill_y = cy - ring_r - thickness * 0.5 - 18.0 * s;
            if pill_y > 14.0 {
                draw_pill_desc(cr, &crumb, &self.small_font, cx, pill_y, &self.palette);
            }
        }
    }
}

fn item_symbol(item: &MenuItem) -> String {
    if let Some(ic) = item.icon.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        return ic.to_string();
    }
    item.label
        .chars()
        .next()
        .map(|c| c.to_uppercase().to_string())
        .unwrap_or_else(|| "•".to_string())
}

fn compute_ring_min_radius(n: usize, thickness: f64, gap_px: f64) -> f64 {
    if n <= 1 {
        return thickness * 1.8;
    }
    let min_circ = (n as f64) * (thickness + gap_px);
    min_circ / (2.0 * PI)
}

fn draw_centered_clamped(
    cr: &Context,
    text: &str,
    desc: &FontDescription,
    x: f64,
    y: f64,
    max_w: i32,
    color: Rgba,
) {
    let layout = pangocairo::functions::create_layout(cr);
    layout.set_font_description(Some(desc));
    layout.set_ellipsize(pango::EllipsizeMode::End);
    layout.set_width(max_w * pango::SCALE);
    layout.set_alignment(pango::Alignment::Center);
    layout.set_text(text);
    let (_w, h) = layout.pixel_size();
    let _ = cr.save();
    cr.set_source_rgba(color.r, color.g, color.b, color.a);
    cr.move_to(x - (max_w as f64) * 0.5, y - (h as f64) * 0.5);
    pangocairo::functions::show_layout(cr, &layout);
    let _ = cr.restore();
}

fn scaled_font_description(font_str: &str, scale: f64) -> FontDescription {
    let mut desc = FontDescription::from_string(font_str);
    let base_size = if desc.size() > 0 {
        desc.size() as f64
    } else {
        10.0 * (pango::SCALE as f64)
    };
    desc.set_size((base_size * scale).round() as i32);
    desc
}

fn draw_centered_desc(
    cr: &Context,
    text: &str,
    desc: &FontDescription,
    x: f64,
    y: f64,
    color: Rgba,
) {
    let layout = pangocairo::functions::create_layout(cr);
    layout.set_font_description(Some(desc));
    layout.set_text(text);
    let (w, h) = layout.pixel_size();
    let _ = cr.save();
    cr.set_source_rgba(color.r, color.g, color.b, color.a);
    cr.move_to(x - (w as f64) * 0.5, y - (h as f64) * 0.5);
    pangocairo::functions::show_layout(cr, &layout);
    let _ = cr.restore();
}

fn draw_pill_desc(
    cr: &Context,
    text: &str,
    desc: &FontDescription,
    cx: f64,
    cy: f64,
    pal: &Palette,
) {
    let layout = pangocairo::functions::create_layout(cr);
    layout.set_font_description(Some(desc));
    layout.set_text(text);
    let (tw, th) = layout.pixel_size();
    let w = (tw as f64) + 22.0;
    let h = (th as f64) + 10.0;
    let r = h * 0.5;
    let x = cx - w * 0.5;
    let y = cy - h * 0.5;

    cr.new_path();
    cr.arc(x + r, y + r, r, PI * 0.5, PI * 1.5);
    cr.arc(x + w - r, y + r, r, -PI * 0.5, PI * 0.5);
    cr.close_path();

    cr.set_source_rgba(pal.bg.r, pal.bg.g, pal.bg.b, 0.90);
    let _ = cr.fill_preserve();
    cr.set_source_rgba(pal.border.r, pal.border.g, pal.border.b, 0.85);
    cr.set_line_width(1.0);
    let _ = cr.stroke();

    cr.set_source_rgba(pal.text.r, pal.text.g, pal.text.b, pal.text.a);
    cr.move_to(cx - (tw as f64) * 0.5, cy - (th as f64) * 0.5);
    pangocairo::functions::show_layout(cr, &layout);
}

fn hit_test_radial(dx: f64, dy: f64, inner_radius: f64, outer_radius: f64, count: usize) -> HitZone {
    let dist = dx.hypot(dy);
    if dist < inner_radius {
        return HitZone::Center;
    }
    if dist > outer_radius + 76.0 {
        return HitZone::Outside;
    }
    let step = 2.0 * PI / (count as f64);
    let mut angle = dy.atan2(dx) + PI / 2.0 + step * 0.5;
    while angle < 0.0 {
        angle += 2.0 * PI;
    }
    while angle >= 2.0 * PI {
        angle -= 2.0 * PI;
    }
    let idx = ((angle / step).floor() as usize).min(count - 1);
    HitZone::Slice(idx)
}

pub fn run_menu(config: Config, force_center: bool) -> Result<Option<Action>, String> {
    let conn = Connection::connect_to_env()
        .map_err(|e| format!("No se pudo conectar al servidor Wayland: {e}"))?;
    let (globals, mut event_queue) = registry_queue_init(&conn)
        .map_err(|e| format!("Error inicializando Wayland registry: {e}"))?;
    let qh = event_queue.handle();

    let compositor = CompositorState::bind(&globals, &qh)
        .map_err(|e| format!("wl_compositor no disponible: {e}"))?;
    let layer_shell = LayerShell::bind(&globals, &qh)
        .map_err(|e| format!("wlr-layer-shell no disponible en este compositor: {e}"))?;
    let shm = Shm::bind(&globals, &qh).map_err(|e| format!("wl_shm no disponible: {e}"))?;

    let surface = compositor.create_surface(&qh);
    let layer = layer_shell.create_layer_surface(
        &qh,
        surface,
        Layer::Overlay,
        Some("pengdol"),
        None,
    );
    layer.set_anchor(Anchor::TOP | Anchor::BOTTOM | Anchor::LEFT | Anchor::RIGHT);
    layer.set_exclusive_zone(-1);
    layer.set_keyboard_interactivity(KeyboardInteractivity::Exclusive);
    layer.set_size(0, 0);

    // Optional ultra-lightweight compact subsurface + viewport path (supported by KWin 6 & wlroots)
    let compact = if let (Ok(viewporter), Ok(subcompositor)) = (
        globals.bind::<WpViewporter, _, _>(&qh, 1..=1, ()),
        SubcompositorState::bind(compositor.wl_compositor().clone(), &globals, &qh),
    ) {
        if let Ok(backdrop_pool) = SlotPool::new(4096, &shm) {
            let parent_viewport = viewporter.get_viewport(layer.wl_surface(), &qh, ());
            let (menu_subsurface, menu_surface) =
                subcompositor.create_subsurface(layer.wl_surface().clone(), &qh);
            menu_subsurface.set_desync();
            // Empty input region keeps all pointer coordinates unified on the fullscreen parent surface.
            if let Ok(empty_region) = Region::new(&compositor) {
                menu_surface.set_input_region(Some(empty_region.wl_region()));
                empty_region.wl_region().destroy();
            }
            let menu_viewport = viewporter.get_viewport(&menu_surface, &qh, ());
            Some(CompactOverlay {
                _viewporter: viewporter,
                _subcompositor: subcompositor,
                parent_viewport,
                backdrop_pool,
                backdrop_size: (0, 0),
                menu_subsurface,
                menu_surface,
                menu_viewport,
                subsurface_pos: None,
            })
        } else {
            None
        }
    } else {
        None
    };

    // Optional native fractional scaling for crisp 1:1 HiDPI buffers with minimal RAM
    let fractional_scale_mgr = globals
        .bind::<WpFractionalScaleManagerV1, _, _>(&qh, 1..=1, ())
        .ok();
    let fractional_scale = fractional_scale_mgr
        .as_ref()
        .map(|mgr| mgr.get_fractional_scale(layer.wl_surface(), &qh, ()));

    layer.commit();

    // Compact path only ever needs ~1–3 MB; fallback path resizes automatically if needed.
    let initial_pool_bytes = if compact.is_some() {
        512 * 512 * 4
    } else {
        256 * 256 * 4
    };
    let pool = SlotPool::new(initial_pool_bytes, &shm)
        .map_err(|e| format!("Error creando SHM pool: {e}"))?;

    let palette = Palette::from_config(&config);
    let ui_scale = config.appearance.scale.clamp(0.65, 2.2);
    let icon_font = scaled_font_description(&config.appearance.icon_font, ui_scale);
    let label_font = scaled_font_description(&config.appearance.font, ui_scale);
    let small_font = scaled_font_description(&config.appearance.font, ui_scale * 0.80);
    let initial_orbit = config.appearance.radius * ui_scale;

    let mut app = RadialApp {
        registry_state: RegistryState::new(&globals),
        seat_state: SeatState::new(&globals, &qh),
        output_state: OutputState::new(&globals, &qh),
        shm,
        pool,
        layer,
        compact,
        _fractional_scale_mgr: fractional_scale_mgr,
        _fractional_scale: fractional_scale,
        keyboard: None,
        pointer: None,
        config,
        palette,
        icon_font,
        label_font,
        small_font,
        width: 0,
        height: 0,
        scale: 1,
        fractional_scale_120: None,
        configured: false,
        origin: None,
        effective_orbit_r: initial_orbit,
        pointer_pos: None,
        hit: HitZone::Center,
        path: Vec::new(),
        force_center,
        exit: false,
        selected_action: None,
    };

    while !app.exit {
        event_queue
            .blocking_dispatch(&mut app)
            .map_err(|e| format!("Error en loop de eventos Wayland: {e}"))?;
    }

    let action = app.selected_action.take();
    drop(app);
    let _ = conn.flush();
    Ok(action)
}

impl Dispatch<WpViewporter, ()> for RadialApp {
    fn event(
        _: &mut Self,
        _: &WpViewporter,
        _: <WpViewporter as wayland_client::Proxy>::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<WpViewport, ()> for RadialApp {
    fn event(
        _: &mut Self,
        _: &WpViewport,
        _: <WpViewport as wayland_client::Proxy>::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<WpFractionalScaleManagerV1, ()> for RadialApp {
    fn event(
        _: &mut Self,
        _: &WpFractionalScaleManagerV1,
        _: <WpFractionalScaleManagerV1 as wayland_client::Proxy>::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<WpFractionalScaleV1, ()> for RadialApp {
    fn event(
        state: &mut Self,
        _: &WpFractionalScaleV1,
        event: wp_fractional_scale_v1::Event,
        _: &(),
        _: &Connection,
        qh: &QueueHandle<Self>,
    ) {
        if let wp_fractional_scale_v1::Event::PreferredScale { scale } = event {
            let clamped = scale.max(120);
            if state.fractional_scale_120 != Some(clamped) {
                state.fractional_scale_120 = Some(clamped);
                if state.configured && state.origin.is_some() {
                    state.draw(qh);
                }
            }
        }
    }
}

impl CompositorHandler for RadialApp {
    fn scale_factor_changed(
        &mut self,
        _conn: &Connection,
        qh: &QueueHandle<Self>,
        _surface: &wl_surface::WlSurface,
        new_factor: i32,
    ) {
        let factor = new_factor.max(1);
        if self.scale != factor {
            self.scale = factor;
            if self.fractional_scale_120.is_none() && self.configured && self.origin.is_some() {
                self.draw(qh);
            }
        }
    }

    fn transform_changed(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        _surface: &wl_surface::WlSurface,
        _new_transform: wl_output::Transform,
    ) {
    }

    fn frame(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        _surface: &wl_surface::WlSurface,
        _time: u32,
    ) {
    }

    fn surface_enter(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        _surface: &wl_surface::WlSurface,
        _output: &wl_output::WlOutput,
    ) {
    }

    fn surface_leave(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        _surface: &wl_surface::WlSurface,
        _output: &wl_output::WlOutput,
    ) {
    }
}

impl OutputHandler for RadialApp {
    fn output_state(&mut self) -> &mut OutputState {
        &mut self.output_state
    }
    fn new_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {}
    fn update_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {}
    fn output_destroyed(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {}
}

impl LayerShellHandler for RadialApp {
    fn closed(&mut self, _conn: &Connection, _qh: &QueueHandle<Self>, _layer: &LayerSurface) {
        self.exit = true;
    }

    fn configure(
        &mut self,
        _conn: &Connection,
        qh: &QueueHandle<Self>,
        _layer: &LayerSurface,
        configure: LayerSurfaceConfigure,
        _serial: u32,
    ) {
        self.width = configure.new_size.0.max(1);
        self.height = configure.new_size.1.max(1);
        self.configured = true;

        if self.force_center && self.origin.is_none() {
            self.origin = Some((self.width as f64 * 0.5, self.height as f64 * 0.5));
        }

        self.draw(qh);
    }
}

impl SeatHandler for RadialApp {
    fn seat_state(&mut self) -> &mut SeatState {
        &mut self.seat_state
    }

    fn new_seat(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_seat::WlSeat) {}

    fn new_capability(
        &mut self,
        _conn: &Connection,
        qh: &QueueHandle<Self>,
        seat: wl_seat::WlSeat,
        capability: Capability,
    ) {
        if capability == Capability::Keyboard && self.keyboard.is_none() {
            self.keyboard = self.seat_state.get_keyboard(qh, &seat, None).ok();
        }
        if capability == Capability::Pointer && self.pointer.is_none() {
            self.pointer = self.seat_state.get_pointer(qh, &seat).ok();
        }
    }

    fn remove_capability(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        _seat: wl_seat::WlSeat,
        capability: Capability,
    ) {
        if capability == Capability::Keyboard
            && let Some(kbd) = self.keyboard.take()
        {
            kbd.release();
        }
        if capability == Capability::Pointer
            && let Some(ptr) = self.pointer.take()
        {
            ptr.release();
        }
    }

    fn remove_seat(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_seat::WlSeat) {}
}

impl KeyboardHandler for RadialApp {
    fn enter(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_keyboard::WlKeyboard,
        _: &wl_surface::WlSurface,
        _: u32,
        _: &[u32],
        _: &[Keysym],
    ) {
    }

    fn leave(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_keyboard::WlKeyboard,
        _: &wl_surface::WlSurface,
        _: u32,
    ) {
    }

    fn press_key(
        &mut self,
        _conn: &Connection,
        qh: &QueueHandle<Self>,
        _keyboard: &wl_keyboard::WlKeyboard,
        _serial: u32,
        event: KeyEvent,
    ) {
        match event.keysym {
            Keysym::Escape | Keysym::q => {
                self.exit = true;
            }
            Keysym::BackSpace => {
                self.go_back_or_close();
                self.draw(qh);
            }
            Keysym::_1 => {
                self.activate_slice(0);
                self.draw(qh);
            }
            Keysym::_2 => {
                self.activate_slice(1);
                self.draw(qh);
            }
            Keysym::_3 => {
                self.activate_slice(2);
                self.draw(qh);
            }
            Keysym::_4 => {
                self.activate_slice(3);
                self.draw(qh);
            }
            Keysym::_5 => {
                self.activate_slice(4);
                self.draw(qh);
            }
            Keysym::_6 => {
                self.activate_slice(5);
                self.draw(qh);
            }
            Keysym::_7 => {
                self.activate_slice(6);
                self.draw(qh);
            }
            Keysym::_8 => {
                self.activate_slice(7);
                self.draw(qh);
            }
            Keysym::_9 => {
                self.activate_slice(8);
                self.draw(qh);
            }
            _ => {}
        }
    }

    fn release_key(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_keyboard::WlKeyboard,
        _: u32,
        _: KeyEvent,
    ) {
    }

    fn update_modifiers(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_keyboard::WlKeyboard,
        _: u32,
        _: Modifiers,
        _: u32,
    ) {
    }
}

impl PointerHandler for RadialApp {
    fn pointer_frame(
        &mut self,
        _conn: &Connection,
        qh: &QueueHandle<Self>,
        _pointer: &wl_pointer::WlPointer,
        events: &[PointerEvent],
    ) {
        let mut needs_redraw = false;

        for event in events {
            let (px, py) = event.position;
            match event.kind {
                PointerEventKind::Enter { .. } | PointerEventKind::Motion { .. } => {
                    self.pointer_pos = Some((px, py));
                    if self.origin.is_none() {
                        self.origin = Some(self.clamp_origin(px, py));
                        self.hit = self.compute_hit(px, py);
                        needs_redraw = true;
                    } else {
                        let new_hit = self.compute_hit(px, py);
                        if new_hit != self.hit {
                            self.hit = new_hit;
                            needs_redraw = true;
                        }
                    }
                }
                PointerEventKind::Press { button, .. } => {
                    self.pointer_pos = Some((px, py));
                    if self.origin.is_none() {
                        self.origin = Some(self.clamp_origin(px, py));
                    }
                    let hit = self.compute_hit(px, py);
                    if button == BTN_RIGHT {
                        self.go_back_or_close();
                        needs_redraw = true;
                    } else if button == BTN_MIDDLE {
                        self.exit = true;
                    } else if button == BTN_LEFT {
                        match hit {
                            HitZone::Slice(idx) => {
                                self.activate_slice(idx);
                                needs_redraw = true;
                            }
                            HitZone::Center => {
                                self.go_back_or_open_config();
                                needs_redraw = true;
                            }
                            HitZone::Outside => {
                                self.exit = true;
                            }
                        }
                    }
                }
                _ => {}
            }
        }

        if needs_redraw && !self.exit {
            self.draw(qh);
        }
    }
}

impl ShmHandler for RadialApp {
    fn shm_state(&mut self) -> &mut Shm {
        &mut self.shm
    }
}

impl ProvidesRegistryState for RadialApp {
    fn registry(&mut self) -> &mut RegistryState {
        &mut self.registry_state
    }
    registry_handlers![OutputState, SeatState];
}

delegate_compositor!(RadialApp);
delegate_subcompositor!(RadialApp);
delegate_output!(RadialApp);
delegate_shm!(RadialApp);
delegate_seat!(RadialApp);
delegate_keyboard!(RadialApp);
delegate_pointer!(RadialApp);
delegate_layer!(RadialApp);
delegate_registry!(RadialApp);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hit_test_cardinal_directions() {
        assert_eq!(hit_test_radial(0.0, 0.0, 45.0, 150.0, 4), HitZone::Center);
        assert_eq!(
            hit_test_radial(0.0, -90.0, 45.0, 150.0, 4),
            HitZone::Slice(0)
        );
        assert_eq!(
            hit_test_radial(90.0, 0.0, 45.0, 150.0, 4),
            HitZone::Slice(1)
        );
        assert_eq!(
            hit_test_radial(0.0, 90.0, 45.0, 150.0, 4),
            HitZone::Slice(2)
        );
        assert_eq!(
            hit_test_radial(-90.0, 0.0, 45.0, 150.0, 4),
            HitZone::Slice(3)
        );
        assert_eq!(
            hit_test_radial(260.0, 0.0, 45.0, 150.0, 4),
            HitZone::Outside
        );
    }

    #[test]
    fn ring_min_radius_prevents_cap_overlap() {
        let r = compute_ring_min_radius(10, 28.0, 7.0);
        assert!(2.0 * PI * r >= 349.9);
    }
}
