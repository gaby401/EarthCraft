use super::App;
use super::{OVERVIEW_WARMUP_ALTITUDE_KM, PAN_SPEED_POINTS_PER_SECOND};
use earthcraft_core::{
    math::{now_unix, wrap_lon},
    placemark::Placemark,
};
use earthcraft_data::tiles::Provider;
use eframe::egui::{
    self, Align2, Color32, FontId, Key, PointerButton, Pos2, Rect, Sense, Stroke, Vec2,
};
use std::time::{Duration, Instant};
mod ruler_input;

const DRAG_HEADING_DEG_PER_POINT: f64 = 0.3;
const SCROLL_ZOOM_RATE_PER_POINT: f64 = 0.0025;
const POINT_FLY_ALTITUDE_RATIO: f64 = 0.35;
const MIN_POINT_FLY_ALTITUDE_KM: f64 = 0.3;
const AUTO_ROTATE_DEG_PER_SECOND: f64 = 6.0;
// Lower resolution while interacting; recover full resolution after the idle delay.
const IDLE_RENDER_DELAY: Duration = Duration::from_millis(250);
const TILE_REDRAW_INTERVAL: Duration = Duration::from_millis(60);
const OVERVIEW_WARMUP_POLL_INTERVAL: Duration = Duration::from_millis(100);

impl App {
    pub(super) fn globe_view(&mut self, ui: &mut egui::Ui) {
        let lg = self.lang;
        let viewport = ui.available_rect_before_wrap();
        let rect = self.renderer.displayed_rect().unwrap_or(viewport);
        let sense = if self.sidebar_animating {
            Sense::hover()
        } else {
            Sense::click_and_drag()
        };
        let resp = ui.allocate_rect(viewport, sense);
        let ppp = ui.pixels_per_point();
        let aspect = (rect.width() / rect.height()) as f64;
        let shift = ui.input(|i| i.modifiers.shift);

        let ruler_captured = self.edit_ruler(ui, &resp, rect, aspect);

        // ── input
        let mut interacting = self.controller_input(ui, rect.height());
        if !ruler_captured && resp.dragged_by(PointerButton::Primary) && !shift {
            let d =
                ui.input(|i| i.pointer.delta()) * self.settings.navigation.pan_sensitivity as f32;
            self.fly = None;
            if self.explorer.active == earthcraft_core::body::Body::Earth {
                self.pan(d.x as f64, d.y as f64, rect.height());
            } else {
                self.cam.orbit_body(d.x as f64, d.y as f64, rect.height());
            }
            interacting = true;
        } else if !ruler_captured
            && (resp.dragged_by(PointerButton::Secondary)
                || (resp.dragged_by(PointerButton::Primary) && shift))
        {
            let drag = ui.input(|i| i.pointer.delta());
            self.cam.heading = wrap_lon(
                self.cam.heading
                    - drag.x as f64
                        * DRAG_HEADING_DEG_PER_POINT
                        * self.settings.navigation.rotation_sensitivity,
            );
            interacting = true;
        }
        if resp.hovered() {
            let sc = ui.input(|i| i.smooth_scroll_delta.y) as f64;
            let zd = ui.input(|i| i.zoom_delta()) as f64;
            let cur = resp.hover_pos();
            if sc != 0.0 {
                self.fly = None;
                let direction = if self.settings.navigation.invert_scroll {
                    -1.0
                } else {
                    1.0
                };
                let factor = (-sc
                    * SCROLL_ZOOM_RATE_PER_POINT
                    * self.settings.navigation.zoom_sensitivity
                    * direction)
                    .exp();
                if self.explorer.active == earthcraft_core::body::Body::Earth {
                    self.zoom_at(factor, cur, rect, aspect);
                } else {
                    self.zoom(factor);
                }
                interacting = true;
            }
            if (zd - 1.0).abs() > 1e-4 {
                self.fly = None;
                if self.explorer.active == earthcraft_core::body::Body::Earth {
                    self.zoom_at(1.0 / zd, cur, rect, aspect);
                } else {
                    self.zoom(1.0 / zd);
                }
                interacting = true;
            }
        }
        if !ui.egui_wants_keyboard_input() {
            let dt = super::frame_timing::animation_delta_secs(ui);
            let sp = PAN_SPEED_POINTS_PER_SECOND * dt;
            let (mut dx, mut dy) = (0.0, 0.0);
            ui.input(|i| {
                if i.key_down(Key::ArrowLeft) {
                    dx += sp;
                }
                if i.key_down(Key::ArrowRight) {
                    dx -= sp;
                }
                if i.key_down(Key::ArrowUp) {
                    dy += sp;
                }
                if i.key_down(Key::ArrowDown) {
                    dy -= sp;
                }
            });
            if dx != 0.0 || dy != 0.0 {
                self.fly = None;
                if self.explorer.active == earthcraft_core::body::Body::Earth {
                    self.pan(dx, dy, rect.height());
                } else {
                    self.cam.orbit_body(dx, dy, rect.height());
                }
                interacting = true;
            }
            let (zin, zout, north) = ui.input(|i| {
                (
                    i.key_down(Key::Plus) || i.key_down(Key::Equals) || i.key_down(Key::PageUp),
                    i.key_down(Key::Minus) || i.key_down(Key::PageDown),
                    i.key_pressed(Key::N),
                )
            });
            if zin {
                self.zoom((-1.2 * dt).exp());
                interacting = true;
            }
            if zout {
                self.zoom((1.2 * dt).exp());
                interacting = true;
            }
            if north {
                self.cam.heading = 0.0;
            }
        }
        if interacting || resp.dragged() {
            self.touch();
        }

        let basis = self.cam.basis_for_model(aspect, self.active_earth_model());
        // ── rendering
        let idle = self.last_interact.elapsed() > IDLE_RENDER_DELAY && !resp.dragged();
        let render_aspect = (viewport.width() / viewport.height()) as f64;
        let (w, h) = earthcraft_render::view::raster_size(viewport.size(), ppp, idle);
        let keys = earthcraft_render::view::RasterView {
            camera: self.cam,
            model: self.active_earth_model(),
            width: w,
            height: h,
            aspect: render_aspect,
            provider: self.effective_provider(),
            release_index: self.wayback_idx,
            grid: self.show_grid,
            atmosphere: self.show_atmo,
            terrain: self.show_terrain && self.cam.alt <= 150.0
                && self.explorer.active == earthcraft_core::body::Body::Earth,
            terrain_exaggeration: self.terrain_exaggeration,
            sunlight: self.show_sun,
            sky: self.sky_ready(),
            cinematic_sky: self.settings.sky.cinematic,
        }
        .keys(now_unix());
        let state = keys.state;
        let generation = self.cache.generation();
        let presentation = keys.presentation;
        // Keep the displayed view stable while the sidebar changes the viewport.
        // A running job may finish, but publication/submission resume only at rest.
        if !self.sidebar_animating {
            self.poll_render(presentation, ui);
        }
        let rect = self.renderer.displayed_rect().unwrap_or(viewport);

        let pick_basis = self.renderer.picking_basis(basis);
        self.cursor = resp
            .hover_pos()
            .filter(|p| rect.contains(*p))
            .and_then(|p| pick_basis.pick(rect, p));

        let start_ruler_path = self.ruler && ruler_input::starts_new_path(&resp);
        if (self.genesis_spawn || self.genesis_impact) && !self.ruler && !ruler_captured
            && self.explorer.active == earthcraft_core::body::Body::Earth
            && resp.clicked() {
            if let Some((lat, lon)) = resp.interact_pointer_pos()
                .filter(|p| rect.contains(*p))
                .and_then(|p| pick_basis.pick(rect, p)) {
                if self.genesis_impact {
                    let lost = self.genesis.impact(lat, lon, 500.0);
                    self.genesis_flash = Some((lat, lon, Instant::now()));
                    self.genesis_status = format!("Impact: {lost} population lost");
                } else if self.genesis.spawn(lat, lon, 100) {
                    self.genesis_status = "New settlement founded".into();
                }
                ui.request_repaint();
            }
        } else if !self.genesis_spawn && !self.genesis_impact && !self.ruler && !ruler_captured
            && resp.clicked() && resp.interact_pointer_pos().is_some_and(|pt| rect.contains(pt)
                && self.genesis.settlements.iter().any(|s| pick_basis.project(pick_basis.surface_position(s.latitude,s.longitude),rect).is_some_and(|p| p.distance(pt)<24.0))) {
            if let Some(pt)=resp.interact_pointer_pos() {
                if let Some(s)=self.genesis.settlements.iter().filter_map(|s| {
                    let p=pick_basis.project(pick_basis.surface_position(s.latitude,s.longitude),rect)?;
                    let d=p.distance(pt);
                    (d<24.0).then_some((s,d))
                }).min_by(|a,b| a.1.total_cmp(&b.1)).map(|(s,_)|s) {
                    self.genesis_local=Some((s.latitude,s.longitude,s.founded_at));
                    self.genesis_local_pan=Vec2::ZERO;
                    self.genesis_local_zoom=1.0;
                    ui.request_repaint();
                }
            }
        } else if !ruler_captured && !start_ruler_path && resp.double_clicked() {
            if let Some((la, lo)) = resp
                .interact_pointer_pos()
                .filter(|p| rect.contains(*p))
                .and_then(|p| pick_basis.pick(rect, p))
            {
                self.fly_to(
                    la,
                    lo,
                    (self.cam.alt * POINT_FLY_ALTITUDE_RATIO).max(MIN_POINT_FLY_ALTITUDE_KM),
                );
            }
        } else if !ruler_captured
            && resp.clicked()
            && self.ruler
            && let Some(pt) = resp
                .interact_pointer_pos()
                .filter(|p| rect.contains(*p))
                .and_then(|p| pick_basis.pick(rect, p))
        {
            self.ruler_paths.add_point(pt, start_ruler_path);
        }
        if resp.secondary_clicked() {
            self.menu_pick = resp
                .interact_pointer_pos()
                .filter(|p| rect.contains(*p))
                .and_then(|p| pick_basis.pick(rect, p));
        }

        let mut need = state != self.last_state
            || (generation != self.last_gen && self.renderer.tiles_changed(&self.cache))
            || (self.texture.is_none() && self.renderer.is_idle());
        if need
            && state == self.last_state
            && self.texture.is_some()
            && self.last_render.elapsed() < TILE_REDRAW_INTERVAL
        {
            ui.request_repaint_after(TILE_REDRAW_INTERVAL);
            need = false;
        }
        if need && !self.sidebar_animating {
            self.request_render(w, h, render_aspect, presentation, viewport, ppp);
            self.last_state = state;
            self.last_gen = generation;
            self.last_render = Instant::now();
        }
        if state == self.last_state && self.renderer.is_idle() {
            self.renderer
                .refill_requests(&self.cache, generation != self.last_gen, ui);
        }
        if !self.sidebar_animating {
            self.last_gen = generation;
        }
        if !idle {
            ui.request_repaint();
        }
        // The frame worker admits visible tiles before becoming idle. Speculative
        // work waits for it, and pauses during interaction/closer zoom/other layers.
        if idle
            && self.renderer.is_idle()
            && self.provider == Provider::Satellite
            && self.cam.alt >= OVERVIEW_WARMUP_ALTITUDE_KM
            && self.tile_warmup.pump(&self.cache)
        {
            ui.request_repaint_after(OVERVIEW_WARMUP_POLL_INTERVAL);
        }

        // ── drawing
        ui.painter_at(viewport)
            .rect_filled(viewport, 0.0, Color32::BLACK);
        // Until a matching frame arrives, clip the previous view at its original
        // size rather than stretching its texture and projected overlays.
        let painter = ui.painter_at(rect);
        if let Some(tex) = &self.texture {
            painter.image(
                tex.id(),
                rect,
                Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                Color32::WHITE,
            );
        }
        if self.explorer.active != earthcraft_core::body::Body::Earth {
            painter.rect_filled(rect, 0.0, Color32::BLACK);
            if let Some(sky) = self
                .explorer
                .sky
                .as_ref()
                .filter(|_| self.explorer.active == earthcraft_core::body::Body::Custom)
            {
                painter.image(
                    sky.id(),
                    rect,
                    Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                    Color32::WHITE,
                );
            }
            if let Some(body) = self.explorer.active_texture() {
                draw_planet(
                    &painter,
                    rect,
                    body,
                    self.cam.lat,
                    self.cam.lon,
                    self.cam.alt,
                );
            }
        }
        // Keep projected borders and labels aligned with the displayed raster
        // while the coordinator works on the latest camera position.
        let (display_cam, display_basis) =
            self.renderer.displayed_view().unwrap_or((self.cam, basis));
        if self.explorer.active == earthcraft_core::body::Body::Earth {
            self.live_maps.draw(
                &painter,
                &display_basis,
                rect,
                self.show_clouds,
                self.show_weather,
            );
            let live_geometry = if self.show_roads
                || self.show_traffic
                || self.show_vessels
                || self.show_satellites
            {
                let input = self.live_layer_input(
                    display_basis,
                    rect,
                    display_cam,
                    painter.ctx().pixels_per_point(),
                );
                self.live_geometry.update(input)
            } else {
                None
            };
            if self.show_roads
                && let Some(geometry) = &live_geometry
            {
                self.roads
                    .draw(&painter, geometry, self.lang, self.settings.map_scale);
            }
            if self.show_traffic
                && let Some(geometry) = &live_geometry
            {
                self.traffic.draw(&painter, geometry);
            }
            self.draw_overlays(&painter, &display_basis, rect, display_cam.alt);
            if let Some((lat, lon, started)) = self.genesis_flash {
                let t = started.elapsed().as_secs_f32() / 1.5;
                if t >= 1.0 {
                    self.genesis_flash = None;
                } else {
                    ui.request_repaint();
                    if let Some(p) = display_basis.project(display_basis.surface_position(lat, lon), rect)
                        && rect.contains(p) {
                        let alpha = ((1.0 - t) * 255.0) as u8;
                        painter.circle_filled(p, 12.0 * (1.0 - t) + 2.0, Color32::from_rgba_unmultiplied(255, 230, 140, alpha));
                        painter.circle_stroke(p, 8.0 + 65.0 * t, Stroke::new(3.0, Color32::from_rgba_unmultiplied(255, 100, 30, alpha)));
                    }
                }
            }
            for settlement in &self.genesis.settlements {
                if settlement.population == 0 { continue; }
                if let Some(p) = display_basis.project(
                    display_basis.surface_position(settlement.latitude, settlement.longitude), rect
                ) && rect.contains(p) {
                    let radius = (settlement.population.max(1) as f32).log10().clamp(2.0, 6.0) + 3.0;
                    painter.circle_filled(p, radius + 5.0, Color32::from_rgba_unmultiplied(245, 183, 80, 35));
                    painter.circle_stroke(p, radius + 4.0, Stroke::new(1.0, Color32::from_rgb(200, 150, 75)));
                    let houses = settlement.buildings.clamp(1, 12) as usize;
                    for i in 0..houses {
                        let angle = i as f32 * 2.399963;
                        let offset = Vec2::new(angle.cos(), angle.sin()) * (3.0 + (i as f32).sqrt() * 4.0);
                        let q = p + offset;
                        let base = egui::Rect::from_center_size(q, Vec2::new(6.0, 5.0));
                        painter.rect_filled(base, 1.0, Color32::from_rgb(218, 190, 141));
                        painter.add(egui::Shape::convex_polygon(vec![
                            q + Vec2::new(-4.0, -2.0), q + Vec2::new(0.0, -6.0), q + Vec2::new(4.0, -2.0)
                        ], Color32::from_rgb(149, 82, 48), Stroke::NONE));
                    }
                    painter.text(p + Vec2::new(0.0, -20.0), Align2::CENTER_BOTTOM,
                        format!("{} · {}", if settlement.population >= 1000 { "Town" } else { "Village" }, settlement.population), FontId::proportional(12.0), Color32::WHITE);
                }
            }
            self.draw_live_layers(
                &painter,
                &display_basis,
                rect,
                display_cam.alt,
                live_geometry.as_deref(),
            );
        }

        let mut attribution = self.provider.attribution(lg).to_string();
        if self.provider == Provider::Wayback
            && let Some(r) = self.wayback_list.get(self.wayback_idx)
        {
            attribution = lg.format(
                "wayback-snapshot-attribution",
                &[
                    ("attribution", attribution.into()),
                    ("date", r.date.as_str().into()),
                ],
            );
        }
        if self.renderer.displayed_sky {
            attribution = lg.format(
                "sky-combined-credit",
                &[
                    ("map", attribution.into()),
                    ("sky", lg.text("sky-short-credit").into()),
                ],
            );
        }
        painter.text(
            rect.right_bottom() - Vec2::new(8.0, 6.0),
            Align2::RIGHT_BOTTOM,
            attribution,
            FontId::proportional(11.0 * self.settings.map_scale),
            Color32::from_white_alpha(200),
        );

        if self.explorer.active == earthcraft_core::body::Body::Earth
            && (self.show_clouds || self.show_weather)
        {
            let source = self
                .live_maps
                .status(self.show_clouds, self.show_weather, lg);
            let credit = if self.show_clouds && self.show_weather {
                format!(
                    "{}\n{}",
                    lg.text("live-cloud-credit"),
                    lg.text("live-radar-credit")
                )
            } else if self.show_clouds {
                lg.text("live-cloud-credit").into()
            } else {
                lg.text("live-radar-credit").into()
            };
            painter.text(
                rect.left_bottom() + Vec2::new(12.0, -58.0),
                Align2::LEFT_BOTTOM,
                format!("{source}\n{credit}"),
                FontId::proportional(11.0),
                Color32::WHITE,
            );
        }

        // context menu (right-click)
        let pick = self.menu_pick;
        let mut act: Option<u8> = None;
        resp.context_menu(|ui| match pick {
            Some((la, lo)) => {
                match self.settings.coordinate_display.format(la, lo) {
                    Ok(text) => {
                        ui.label(text);
                    }
                    Err(error) => {
                        ui.label(error.to_string());
                    }
                }
                ui.separator();
                if ui.button(lg.text("globe-placemark-action")).clicked() {
                    act = Some(0);
                    ui.close();
                }
                if ui.button(lg.text("globe-fly-to-action")).clicked() {
                    act = Some(1);
                    ui.close();
                }
                if ui.button(lg.text("globe-ruler-point-action")).clicked() {
                    act = Some(2);
                    ui.close();
                }
                if ui
                    .button(lg.text("globe-copy-coordinates-action"))
                    .clicked()
                {
                    act = Some(3);
                    ui.close();
                }
            }
            None => {
                ui.label(lg.text("globe-context-menu-hint"));
            }
        });
        if let (Some(a), Some((la, lo))) = (act, pick) {
            match a {
                0 => self.placemarks.push(Placemark {
                    name: lg.format(
                        "placemarks-generated-name",
                        &[("number", (self.placemarks.len() + 1).to_string().into())],
                    ),
                    desc: String::new(),
                    lat: la,
                    lon: lo,
                }),
                1 => self.fly_to(
                    la,
                    lo,
                    (self.cam.alt * POINT_FLY_ALTITUDE_RATIO).max(MIN_POINT_FLY_ALTITUDE_KM),
                ),
                2 => {
                    self.ruler = true;
                    self.ruler_paths.add_point((la, lo), false);
                }
                _ => match self.settings.coordinate_display.format(la, lo) {
                    Ok(text) => ui.copy_text(text),
                    Err(error) => self.status = error.to_string(),
                },
            }
        }

        // auto-rotate (keeps repainting)
        if self.auto_rotate && self.fly.is_none() && !ruler_captured {
            let dt = super::frame_timing::animation_delta_secs(ui);
            self.cam.lon = wrap_lon(self.cam.lon + AUTO_ROTATE_DEG_PER_SECOND * dt);
            self.touch();
            ui.request_repaint();
        }
    }
}

fn draw_planet(
    painter: &egui::Painter,
    rect: Rect,
    tex: &egui::TextureHandle,
    lat: f64,
    lon: f64,
    altitude_km: f64,
) {
    let geometry = earthcraft_render::planet::planet_mesh(rect, lat, lon, altitude_km);
    let mut mesh = egui::Mesh::with_texture(tex.id());
    mesh.vertices = geometry
        .vertices
        .into_iter()
        .map(|vertex| egui::epaint::Vertex {
            pos: vertex.pos,
            uv: vertex.uv,
            color: Color32::WHITE,
        })
        .collect();
    mesh.indices = geometry.indices;
    painter.add(egui::Shape::mesh(mesh));
}
