use eframe::egui::{
    self, Align2, Color32, FontId, Pos2, Rect, Response, Sense, Stroke, StrokeKind, Vec2,
};
// Extruded controls and cabinet surfaces use a consistent upper-left light source.
fn gray(v: f32) -> Color32 {
    let v = v.clamp(0., 255.) as u8;
    Color32::from_rgb(v, v.saturating_add(2), v.saturating_add(5))
}

fn material(p: &egui::Painter, rect: Rect, stops: &[(f32, Color32)]) {
    let mut mesh = egui::Mesh::default();
    for &(t, color) in stops {
        let y = rect.top() + rect.height() * t;
        mesh.colored_vertex(Pos2::new(rect.left(), y), color);
        mesh.colored_vertex(Pos2::new(rect.right(), y), color);
    }
    for i in 0..stops.len().saturating_sub(1) as u32 {
        let a = i * 2;
        mesh.add_triangle(a, a + 1, a + 2);
        mesh.add_triangle(a + 1, a + 3, a + 2);
    }
    p.add(egui::Shape::mesh(mesh));
}

pub fn cabinet(p: &egui::Painter, rect: Rect, leds: [Color32; 2]) {
    let body = rect.shrink(1.);
    p.rect_filled(body, 9., gray(39.));
    p.rect_stroke(body, 9., Stroke::new(1_f32, gray(83.)), StrokeKind::Inside);
    let top = Rect::from_min_max(
        body.min + Vec2::new(7., 2.),
        Pos2::new(body.right() - 7., body.top() + 8.),
    );
    material(
        p,
        top,
        &[(0., gray(112.)), (0.2, gray(59.)), (1., gray(22.))],
    );
    let left = Rect::from_min_max(
        body.min + Vec2::new(2., 8.),
        Pos2::new(body.left() + 8., body.bottom() - 9.),
    );
    let right = Rect::from_min_max(
        Pos2::new(body.right() - 8., body.top() + 8.),
        body.max - Vec2::new(2., 9.),
    );
    for (r, shade) in [(left, 48.), (right, 12.)] {
        p.rect_filled(r, 2., gray(shade));
    }
    let face = body.shrink(8.);
    p.rect_filled(face, 3., gray(24.));
    material(
        p,
        face.shrink(2.),
        &[
            (0., gray(45.)),
            (0.09, gray(28.)),
            (0.35, gray(21.)),
            (0.80, gray(25.)),
            (1., gray(12.)),
        ],
    );
    for y in (face.top() as i32 + 3..face.bottom() as i32 - 2).step_by(2) {
        let alpha = 3 + (y.wrapping_mul(73).rem_euclid(9)) as u8;
        p.line_segment(
            [
                Pos2::new(face.left() + 3., y as f32),
                Pos2::new(face.right() - 3., y as f32),
            ],
            Stroke::new(0.5_f32, Color32::from_white_alpha(alpha)),
        );
    }
    let lip = Rect::from_min_max(
        Pos2::new(body.left() + 7., body.bottom() - 7.),
        body.max - Vec2::new(7., 1.),
    );
    material(
        p,
        lip,
        &[
            (0., gray(36.)),
            (0.28, gray(65.)),
            (0.6, gray(17.)),
            (1., gray(5.)),
        ],
    );
    for (x, color) in [(body.left() + 5., leds[0]), (body.right() - 5., leds[1])] {
        p.line_segment(
            [
                Pos2::new(x, body.top() + 17.),
                Pos2::new(x, body.bottom() - 17.),
            ],
            Stroke::new(2_f32, color.gamma_multiply(0.24)),
        );
    }
}

pub fn key(ui: &mut egui::Ui, label: &str, size: Vec2, color: Color32, active: bool) -> Response {
    let (rect, r) = ui.allocate_exact_size(size, Sense::click());
    r.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, label));
    if r.clicked() {
        r.request_focus();
    }
    let pressed = r.is_pointer_button_down_on();
    let p = ui.painter();
    p.rect_filled(rect, 4., Color32::from_gray(5));
    let cap = Rect::from_min_max(
        rect.min + Vec2::new(1., if pressed { 3. } else { 1. }),
        rect.max - Vec2::new(1., if pressed { 1. } else { 3. }),
    );
    p.rect_filled(cap.translate(Vec2::new(0., 2.)), 3., gray(9.));
    p.rect_filled(cap, 3., gray(35.));
    p.rect_stroke(cap, 3., Stroke::new(1_f32, gray(75.)), StrokeKind::Inside);
    let front = cap.shrink(2.);
    let boost = if r.hovered() { 9. } else { 0. };
    material(
        p,
        front,
        &[
            (0., gray(65. + boost)),
            (0.13, gray(42. + boost)),
            (0.52, gray(30. + boost)),
            (0.88, gray(22. + boost)),
            (1., gray(41. + boost)),
        ],
    );
    p.line_segment(
        [
            cap.left_top() + Vec2::new(3., 1.),
            cap.right_top() + Vec2::new(-3., 1.),
        ],
        Stroke::new(1_f32, gray(112.)),
    );
    p.line_segment(
        [
            cap.left_bottom() + Vec2::new(3., -1.),
            cap.right_bottom() + Vec2::new(-3., -1.),
        ],
        Stroke::new(1_f32, Color32::BLACK),
    );
    if active || r.has_focus() {
        let led = Rect::from_center_size(
            cap.center_bottom() - Vec2::new(0., 3.),
            Vec2::new((cap.width() - 12.).min(34.), 2.),
        );
        p.rect_filled(led.expand(2.), 2., color.gamma_multiply(0.16));
        p.rect_filled(led, 1., color);
    }
    let text_color = if r.hovered() { Color32::WHITE } else { color };
    p.text(
        cap.center() + Vec2::new(0., 1.),
        Align2::CENTER_CENTER,
        label,
        FontId::proportional(11.),
        Color32::BLACK,
    );
    p.text(
        cap.center(),
        Align2::CENTER_CENTER,
        label,
        FontId::proportional(11.),
        text_color,
    );
    if r.has_focus()
        && ui.input(|i| i.key_pressed(egui::Key::Enter) || i.key_pressed(egui::Key::Space))
    {
        let mut response = r;
        response.mark_changed();
        return response;
    }
    r
}
pub fn activated(r: &Response) -> bool {
    r.clicked() || r.changed()
}
pub fn knob(ui: &mut egui::Ui, volume: f32, color: Color32) -> Response {
    let (rect, r) = ui.allocate_exact_size(Vec2::splat(88.16), Sense::click_and_drag());
    let p = ui.painter();
    let c = rect.center();
    r.widget_info(|| {
        egui::WidgetInfo::labeled(
            egui::WidgetType::Button,
            true,
            "Volume knob; drag or scroll, click to mute",
        )
    });
    let face = c - Vec2::new(0., 4.);
    for i in (0..7).rev() {
        p.circle_filled(
            c + Vec2::new(0., 3.),
            39. + i as f32 * 0.7,
            Color32::from_black_alpha(18),
        );
    }
    p.circle_filled(c, 43., gray(6.));
    p.circle_stroke(c, 42., Stroke::new(1_f32, gray(91.)));
    p.circle_stroke(c, 39., Stroke::new(4_f32, color.gamma_multiply(0.18)));
    p.circle_stroke(c, 39., Stroke::new(1.8_f32, color));
    // Cylindrical sidewall with machined grip grooves and an offset raised cap.
    for i in 0..8 {
        let y = i as f32 * 0.75;
        p.circle_filled(c - Vec2::new(0., y), 35.8, gray(17. + i as f32 * 2.));
    }
    for i in 0..70 {
        let a = i as f32 * std::f32::consts::TAU / 70.;
        let v = Vec2::angled(a);
        if v.y > -0.1 {
            p.line_segment(
                [face + v * 35.4, c + v * 35.4 + Vec2::new(0., 1.)],
                Stroke::new(1_f32, gray(32. + 30. * (a + 0.6).cos().abs())),
            );
        }
    }
    let mut mesh = egui::Mesh::default();
    let segments = 144;
    let radii = [0., 0.25, 0.74, 0.88, 0.94, 1.];
    for (ring, radius) in radii.iter().enumerate() {
        for i in 0..=segments {
            let a = i as f32 * std::f32::consts::TAU / segments as f32;
            let light = (a + 0.8).cos();
            let brush = 9. * (a * 2. + 0.4).cos() + 6. * (a * 19.).sin();
            let base = match ring {
                0 => 76.,
                1..=3 => 70. + light * 31. + brush,
                4 => 119. + light * 47.,
                _ => 47. + light * 28.,
            };
            mesh.colored_vertex(face + Vec2::angled(a) * 35.8 * *radius, gray(base));
        }
    }
    for ring in 0..radii.len() - 1 {
        for i in 0..segments {
            let a = (ring * (segments + 1) + i) as u32;
            let b = a + (segments + 1) as u32;
            mesh.add_triangle(a, b, a + 1);
            mesh.add_triangle(a + 1, b, b + 1);
        }
    }
    p.add(egui::Shape::mesh(mesh));
    for i in 0..35 {
        p.circle_stroke(
            face,
            2. + i as f32 * 0.85,
            Stroke::new(
                0.35_f32,
                Color32::from_white_alpha(if i % 3 == 0 { 20 } else { 9 }),
            ),
        );
    }
    p.circle_stroke(face, 35.8, Stroke::new(0.8_f32, gray(108.)));
    let a = (volume * 270. - 225.).to_radians();
    let dir = Vec2::angled(a);
    p.line_segment(
        [face + dir * 23., face + dir * 33.],
        Stroke::new(5_f32, Color32::BLACK),
    );
    p.line_segment(
        [face + dir * 24., face + dir * 32.],
        Stroke::new(2.5_f32, color),
    );
    r.on_hover_text("Drag or scroll to change volume; click to mute")
}
pub fn lcd_frame(ui: &mut egui::Ui, rect: Rect, color: Color32, background: Color32, power: bool) {
    let p = ui.painter();
    p.rect_filled(rect.translate(Vec2::new(0., 2.)), 7., Color32::BLACK);
    p.rect_filled(rect, 7., gray(55.));
    p.rect_filled(rect.shrink(2.), 6., gray(12.));
    p.rect_stroke(
        rect.shrink(3.),
        5.,
        Stroke::new(1_f32, gray(3.)),
        StrokeKind::Inside,
    );
    p.rect_stroke(
        rect,
        7.,
        Stroke::new(1.0_f32, Color32::from_gray(81)),
        StrokeKind::Inside,
    );
    let inner = rect.shrink(5.);
    p.rect_filled(
        inner,
        4.,
        if power {
            background
        } else {
            Color32::from_gray(5)
        },
    );
    if power {
        for y in 0..inner.height() as usize {
            let t = y as f32 / inner.height();
            let glow = color.gamma_multiply(0.045 + 0.045 * (1. - t));
            let base = background;
            let c = Color32::from_rgb(
                base.r().saturating_add(glow.r()),
                base.g().saturating_add(glow.g()),
                base.b().saturating_add(glow.b()),
            );
            p.line_segment(
                [
                    Pos2::new(inner.left() + 2., inner.top() + y as f32),
                    Pos2::new(inner.right() - 2., inner.top() + y as f32),
                ],
                Stroke::new(1.0_f32, c),
            );
        }
        for y in (inner.top() as i32..inner.bottom() as i32).step_by(3) {
            p.line_segment(
                [
                    Pos2::new(inner.left(), y as f32),
                    Pos2::new(inner.right(), y as f32),
                ],
                Stroke::new(0.5_f32, Color32::from_black_alpha(42)),
            );
        }
        let glass = inner.shrink(1.);
        material(
            p,
            glass,
            &[
                (0., Color32::from_white_alpha(18)),
                (0.16, Color32::from_white_alpha(8)),
                (0.42, Color32::TRANSPARENT),
                (1., Color32::from_black_alpha(15)),
            ],
        );
        p.rect_stroke(
            inner,
            4.,
            Stroke::new(1.0_f32, color.gamma_multiply(0.26)),
            StrokeKind::Inside,
        );
    }
}

pub const VISUALS: [&str; 7] = [
    "Spectrum", "Scope", "VU meter", "Dolphins", "Tunnel", "Mixed", "Wireframe",
];
pub const LIGHT_MODES: [&str; 4] = ["Static", "Breathe", "Rainbow", "Audio pulse"];

pub fn light(
    rgb: [u8; 3],
    mode: u8,
    time: f32,
    speed: f32,
    level: f32,
    intensity: f32,
    offset: f32,
) -> Color32 {
    let phase = time * speed * 0.16 + offset;
    let base = Color32::from_rgb(rgb[0], rgb[1], rgb[2]);
    let (color, gain) = match mode {
        1 => (
            base,
            0.25 + 0.75 * (0.5 + 0.5 * (phase * std::f32::consts::TAU).sin()),
        ),
        2 => (
            Color32::from(egui::ecolor::Hsva::new(phase.rem_euclid(1.), 0.92, 1., 1.)),
            1.,
        ),
        3 => (base, 0.20 + 0.80 * level.clamp(0., 1.)),
        _ => (base, 1.),
    };
    color.gamma_multiply((gain * intensity).clamp(0., 1.))
}

pub fn led_strip(p: &egui::Painter, rect: Rect, colors: [Color32; 2]) {
    draw_led_strip(p, rect, colors, 1.);
}

pub fn showroom_led_strip(p: &egui::Painter, rect: Rect, time: f32, intensity: f32) {
    p.rect_filled(rect, 2., Color32::from_gray(6));
    let width = rect.width() / 48.;
    let head = (time * 0.65).rem_euclid(1.4) - 0.2;
    for i in 0..48 {
        let x = i as f32 / 47.;
        let distance = (x - head).abs();
        let gain = (0.14 + 0.86 * (1. - distance * 4.).max(0.).powi(2)) * intensity;
        let color = Color32::from(egui::ecolor::Hsva::new((time * 0.13 + x * 0.55).rem_euclid(1.), 0.94, 1., 1.))
            .gamma_multiply(gain.clamp(0., 1.));
        let segment = Rect::from_min_size(rect.min + Vec2::new(i as f32 * width + 1., 2.),
            Vec2::new((width - 2.).max(1.), rect.height() - 4.));
        p.rect_filled(segment.expand(1.5), 2., color.gamma_multiply(0.20));
        p.rect_filled(segment, 1., color);
    }
}

pub fn power_led_strip(
    p: &egui::Painter,
    rect: Rect,
    colors: [Color32; 2],
    on: bool,
    progress: f32,
) {
    let sweep = if on {
        (progress * 2.5).min(1.)
    } else {
        (1. - progress * 1.25).max(0.)
    };
    draw_led_strip(p, rect, colors, sweep);
}

fn draw_led_strip(p: &egui::Painter, rect: Rect, colors: [Color32; 2], sweep: f32) {
    p.rect_filled(rect, 2., Color32::from_gray(6));
    let n = 48;
    let width = rect.width() / n as f32;
    for i in 0..n {
        let t = i as f32 / (n - 1) as f32;
        let c = egui::lerp(egui::Rgba::from(colors[0])..=egui::Rgba::from(colors[1]), t);
        let c = Color32::from(c).gamma_multiply(((sweep - t) * 12. + 1.).clamp(0., 1.));
        let r = Rect::from_min_size(
            rect.min + Vec2::new(i as f32 * width + 1., 2.),
            Vec2::new((width - 2.).max(1.), rect.height() - 4.),
        );
        p.rect_filled(r.expand(1.5), 2., c.gamma_multiply(0.20));
        p.rect_filled(r, 1., c);
    }
}

/// Original perspective mesh, deformed by independent frequency bands.
fn wireframe(p: &egui::Painter, r: Rect, v: &crate::audio::Visual, color: Color32, time: f32) {
    let project = |col: usize, row: usize| {
        let depth = 0.20 + row as f32 / 10. * 0.80;
        let x = col as f32 / 12. * 2. - 1.;
        let amplitude = v.bars[(col * 19 / 12).min(19)].clamp(0., 1.);
        let hill = (x * 8. + row as f32 * 0.8 - time * 2.).sin() * 0.035
            + amplitude * 0.27 * (0.5 + 0.5 * (row as f32 * 0.9 - time * 3.).cos());
        Pos2::new(r.center().x + x * depth * r.width() * 0.54,
            r.top() + r.height() * (0.14 + depth.powi(2) * 0.84 - hill * depth))
    };
    for row in 0..=10 {
        let glow = 0.25 + row as f32 * 0.065;
        let stroke = Stroke::new(1_f32, color.gamma_multiply(glow));
        p.add(egui::Shape::line((0..=12).map(|col| project(col, row)).collect(), stroke));
    }
    for col in 0..=12 {
        p.add(egui::Shape::line((0..=10).map(|row| project(col, row)).collect(),
            Stroke::new(1_f32, color.gamma_multiply(0.48))));
    }
}

pub fn showroom_display(p: &egui::Painter, rect: Rect, color: Color32, time: f32) {
    let r = rect.shrink(12.);
    let p = p.with_clip_rect(r);
    let mut demo = crate::audio::Visual::default();
    let beat = (time * 3.8).sin().max(0.).powi(3);
    demo.rms = 0.07 + beat * 0.17;
    for (i, value) in demo.bars.iter_mut().enumerate() {
        *value = (0.18 + beat * 0.55 + (i as f32 * 0.72 - time * 4.).sin() * 0.20).clamp(0., 1.);
    }
    for (i, value) in demo.wave.iter_mut().enumerate() {
        *value = (i as f32 * 0.35 - time * 5.).sin() * (0.25 + beat * 0.5);
    }
    let mode = [0, 1, 2, 3, 4, 5, 6][(time / 4.) as usize % 7];
    let graph = Rect::from_min_max(Pos2::new(r.center().x, r.top() + 10.), r.right_bottom() - Vec2::new(0., 20.));
    visualizer(&p, graph, &demo, mode, color, time);
    p.text(r.left_top(), Align2::LEFT_TOP, "SHOWROOM / DEMO", FontId::monospace(11.), color.gamma_multiply(0.75));
    p.text(r.left_center() - Vec2::new(0., 5.), Align2::LEFT_CENTER, "RETRO R-06", FontId::monospace(26.), color);
    let marquee = Rect::from_min_max(r.left_bottom() - Vec2::new(0., 20.), Pos2::new(r.center().x - 8., r.bottom()));
    let text = "DIGITAL AUDIO  •  RGB ILLUMINATION  •  10 BAND EQ  •  ";
    let galley = p.layout_no_wrap(text.into(), FontId::monospace(11.), color);
    let width = galley.size().x.max(1.);
    let x = marquee.left() - (time * 30.).rem_euclid(width);
    let clip = p.with_clip_rect(marquee);
    for offset in [0., width] {
        clip.galley(Pos2::new(x + offset, marquee.top()), galley.clone(), color);
    }
    p.text(r.right_bottom(), Align2::RIGHT_BOTTOM, "PRESS ANY CONTROL TO EXIT", FontId::monospace(9.), color.gamma_multiply(0.65));
}

pub fn update_display(p: &egui::Painter, rect: Rect, color: Color32, previous: &str, elapsed: f32, audio: Option<bool>, track_count: usize) {
    let r = rect.shrink(12.);
    let p = p.with_clip_rect(r);
    let title = if previous == "unknown" { "PROFILE UPGRADED" } else { "SOFTWARE UPDATE COMPLETE" };
    p.text(r.center_top(), Align2::CENTER_TOP, title, FontId::monospace(19.), color);
    p.text(r.center_top() + Vec2::new(0., 28.), Align2::CENTER_TOP,
        format!("{}  →  V{}", if previous == "unknown" { "PREVIOUS UNKNOWN".to_owned() } else { format!("V{previous}") }, env!("CARGO_PKG_VERSION")), FontId::monospace(15.), color);
    let audio = match audio { Some(true) => "OUTPUT OPEN", Some(false) => "UNAVAILABLE", None => "CHECKING" };
    let status = if elapsed < 1.4 {
        "SYSTEM: RUNNING".to_owned()
    } else if elapsed < 3.0 {
        format!("SYSTEM: RUNNING  /  AUDIO: {audio}")
    } else {
        format!("SYSTEM: RUNNING  /  AUDIO: {audio}  /  LIBRARY: {track_count} LOADED")
    };
    p.text(r.center_bottom() - Vec2::new(0., 23.), Align2::CENTER_BOTTOM, status, FontId::monospace(10.), color);
    let bar = Rect::from_min_size(r.left_bottom() - Vec2::new(0., 10.), Vec2::new(r.width(), 6.));
    p.rect_filled(bar, 2., color.gamma_multiply(0.15));
    p.rect_filled(Rect::from_min_size(bar.min, Vec2::new(bar.width() * (elapsed / 7.).clamp(0., 1.), bar.height())), 2., color);
}

pub fn power_display(p: &egui::Painter, rect: Rect, color: Color32, on: bool, progress: f32, welcome: &str) {
    let r = rect.shrink(8.);
    let p = p.with_clip_rect(r);
    let center = r.center();
    if !on && progress >= 0.55 {
        let t = ((progress - 0.55) / 0.45).clamp(0., 1.);
        p.rect_filled(r, 3., Color32::from_gray(5));
        let height = (r.height() * (1. - t).powi(3)).max(1.);
        let width = r.width() * (1. - t.powi(3));
        let glow = Rect::from_center_size(center, Vec2::new(width, height));
        p.rect_filled(glow, 2., color.gamma_multiply(0.16 * (1. - t)));
        p.line_segment(
            [
                Pos2::new(glow.left(), center.y),
                Pos2::new(glow.right(), center.y),
            ],
            Stroke::new(1.5_f32, color.gamma_multiply(1. - t)),
        );
        return;
    }
    if on && progress < 0.27 {
        let t = (progress / 0.27).clamp(0., 1.);
        let c = color.gamma_multiply((t * 5.).min(1.));
        p.text(
            r.left_top() + Vec2::new(8., 5.),
            Align2::LEFT_TOP,
            "CD  USB  FM  BT    RPT  RDM  EQ  LOUD",
            FontId::monospace(10.),
            c,
        );
        p.text(
            Pos2::new(r.left() + 9., center.y - 6.),
            Align2::LEFT_CENTER,
            "88:88  888",
            FontId::monospace(26.),
            c,
        );
        let graph = Rect::from_min_max(
            Pos2::new(r.right() - r.width() * 0.34, r.top() + 27.),
            r.right_bottom() - Vec2::new(8., 22.),
        );
        let values: Vec<f32> = (0..16)
            .map(|i| ((t * 1.6 - i as f32 / 32.) * 3.).clamp(0., 1.))
            .collect();
        bars(&p, graph, &values, c);
        p.text(
            r.left_bottom() + Vec2::new(8., -6.),
            Align2::LEFT_BOTTOM,
            "DISPLAY / SEGMENT TEST",
            FontId::monospace(10.),
            c,
        );
        return;
    }
    let (title, subtitle, fraction) = if on {
        let t = ((progress - 0.27) / 0.73).clamp(0., 1.);
        (
            welcome,
            if t < 0.35 {
                "INITIALIZING DIGITAL AUDIO"
            } else if t < 0.72 {
                "CHECKING AUDIO SYSTEM"
            } else {
                "RECEIVER READY"
            },
            t,
        )
    } else {
        ("SEE YOU", "POWER OFF  /  STANDBY", 1. - progress / 0.55)
    };
    let c = color.gamma_multiply(if on {
        1.
    } else {
        (1. - progress * 0.7).max(0.)
    });
    p.text(
        Pos2::new(center.x, r.top() + 12.),
        Align2::CENTER_TOP,
        "MOSFET  /  DIGITAL AUDIO RECEIVER",
        FontId::monospace(10.),
        c.gamma_multiply(0.65),
    );
    p.text(
        center - Vec2::new(0., 9.),
        Align2::CENTER_CENTER,
        title,
        FontId::monospace(28.),
        c,
    );
    p.text(
        center + Vec2::new(0., 20.),
        Align2::CENTER_CENTER,
        subtitle,
        FontId::monospace(11.),
        c,
    );
    let bar = Rect::from_min_size(
        r.left_bottom() + Vec2::new(12., -17.),
        Vec2::new(r.width() - 24., 7.),
    );
    p.rect_filled(bar, 2., Color32::from_gray(8));
    p.rect_stroke(
        bar,
        2.,
        Stroke::new(1_f32, c.gamma_multiply(0.35)),
        StrokeKind::Inside,
    );
    for i in 0..32 {
        let width = bar.width() / 32.;
        let cell = Rect::from_min_size(
            bar.min + Vec2::new(i as f32 * width + 1., 1.),
            Vec2::new((width - 2.).max(1.), 5.),
        );
        p.rect_filled(
            cell,
            1.,
            c.gamma_multiply(if (i as f32 + 0.5) / 32. <= fraction {
                1.
            } else {
                0.12
            }),
        );
    }
}

fn bars(p: &egui::Painter, r: Rect, values: &[f32], color: Color32) {
    let width = r.width() / values.len() as f32;
    for (i, v) in values.iter().enumerate() {
        for j in 0..9 {
            let h = r.height() / 9.;
            let cell = Rect::from_min_size(
                Pos2::new(
                    r.left() + i as f32 * width + 1.,
                    r.bottom() - (j + 1) as f32 * h,
                ),
                Vec2::new((width - 2.).max(1.), (h - 1.).max(1.)),
            );
            p.rect_filled(
                cell,
                0.,
                color.gamma_multiply(if *v * 9. > j as f32 {
                    0.55 + 0.45 * j as f32 / 8.
                } else {
                    0.09
                }),
            );
        }
    }
}

pub fn visualizer(
    p: &egui::Painter,
    r: Rect,
    v: &crate::audio::Visual,
    mode: u8,
    color: Color32,
    time: f32,
) {
    let p = p.with_clip_rect(r);
    let graph = Rect::from_min_max(r.min + Vec2::new(3., 12.), r.max - Vec2::new(3., 18.));
    p.rect_filled(r, 3., Color32::from_black_alpha(85));
    p.rect_stroke(
        r,
        3.,
        Stroke::new(1.0_f32, color.gamma_multiply(0.20)),
        StrokeKind::Inside,
    );
    p.text(
        r.left_top() + Vec2::new(4., 2.),
        Align2::LEFT_TOP,
        VISUALS[mode as usize % VISUALS.len()].to_uppercase(),
        FontId::monospace(8.),
        color.gamma_multiply(0.80),
    );
    let level = (v.rms * 4.).clamp(0., 1.);
    match mode {
        1 => {
            p.line_segment(
                [graph.left_center(), graph.right_center()],
                Stroke::new(1.0_f32, color.gamma_multiply(0.22)),
            );
            let points = v
                .wave
                .iter()
                .enumerate()
                .map(|(i, x)| {
                    Pos2::new(
                        graph.left() + i as f32 * graph.width() / 63.,
                        graph.center().y - x.clamp(-1., 1.) * graph.height() * 0.46,
                    )
                })
                .collect();
            p.add(egui::Shape::line(points, Stroke::new(1.5_f32, color)));
        }
        2 => {
            let c = graph.center_bottom() - Vec2::new(0., 3.);
            let radius = graph.height().min(graph.width() * 0.45) - 3.;
            for i in 0..13 {
                let a = (-165. + 150. * i as f32 / 12.).to_radians();
                p.line_segment(
                    [
                        c + Vec2::angled(a) * (radius - 5.),
                        c + Vec2::angled(a) * radius,
                    ],
                    Stroke::new(
                        1.5_f32,
                        color.gamma_multiply(if i < 10 { 0.55 } else { 1. }),
                    ),
                );
            }
            let a = (-165. + 150. * level).to_radians();
            p.line_segment(
                [c, c + Vec2::angled(a) * (radius - 1.)],
                Stroke::new(2.0_f32, color),
            );
            p.circle_filled(c, 3., color);
        }
        3 => {
            // Original stylized dolphin silhouettes, swimming over a scrolling ocean trace.
            for i in 0..3 {
                let phase = time * 0.8 + i as f32 * 2.1;
                let x = graph.left()
                    + ((time * 13. + i as f32 * graph.width() / 3.)
                        .rem_euclid(graph.width() + 32.))
                    - 16.;
                let y = graph.center().y + phase.sin() * (graph.height() * 0.18 + level * 5.);
                let points = [
                    (-17., 3.),
                    (-12., -2.),
                    (-6., -6.),
                    (0., -7.),
                    (5., -12.),
                    (8., -6.),
                    (13., -3.),
                    (19., 0.),
                    (14., 2.),
                    (9., 2.),
                    (3., 5.),
                    (-1., 10.),
                    (-5., 6.),
                    (-10., 6.),
                    (-16., 7.),
                    (-22., 12.),
                    (-21., 5.),
                    (-25., 0.),
                ];
                let mut outline: Vec<_> = points
                    .iter()
                    .map(|(px, py)| Pos2::new(x + px * 0.65, y + py * 0.65))
                    .collect();
                outline.push(outline[0]);
                p.add(egui::Shape::line(
                    outline,
                    Stroke::new(1.4_f32, color.gamma_multiply(0.65 + level * 0.35)),
                ));
                p.circle_filled(Pos2::new(x + 7., y - 1.), 1., color);
            }
            let wave = (0..40)
                .map(|i| {
                    Pos2::new(
                        graph.left() + i as f32 * graph.width() / 39.,
                        graph.bottom() - 4. + (i as f32 * 0.35 - time * 3.).sin() * 2.,
                    )
                })
                .collect();
            p.add(egui::Shape::line(
                wave,
                Stroke::new(1.0_f32, color.gamma_multiply(0.4)),
            ));
        }
        4 => {
            for i in 0..7 {
                let t = (i as f32 / 7. + time * 0.22).fract();
                let size = Vec2::new(graph.width() * t, graph.height() * t);
                let rect = Rect::from_center_size(graph.center(), size);
                p.rect_stroke(
                    rect,
                    1.,
                    Stroke::new(
                        1.0_f32,
                        color.gamma_multiply((0.18 + level * 0.6) * (1. - t) + 0.12),
                    ),
                    StrokeKind::Inside,
                );
            }
        }
        5 => {
            let top =
                Rect::from_min_max(graph.min, Pos2::new(graph.right(), graph.center().y - 1.));
            bars(&p, top, &v.bars, color);
            let points = v
                .wave
                .iter()
                .enumerate()
                .map(|(i, x)| {
                    Pos2::new(
                        graph.left() + i as f32 * graph.width() / 63.,
                        graph.bottom()
                            - graph.height() * 0.23
                            - x.clamp(-1., 1.) * graph.height() * 0.20,
                    )
                })
                .collect();
            p.add(egui::Shape::line(points, Stroke::new(1.0_f32, color)));
        }
        6 => wireframe(&p, graph, v, color, time),
        _ => bars(&p, graph, &v.bars, color),
    }
    // Independent frequency-region activity meters are visible in every mode.
    let third = r.width() / 3.;
    for (i, (name, range)) in [("LOW", 0..6), ("MID", 6..13), ("HI", 13..20)]
        .into_iter()
        .enumerate()
    {
        let value = v.bars[range].iter().copied().fold(0.0_f32, f32::max);
        let x = r.left() + i as f32 * third + 3.;
        p.text(
            Pos2::new(x, r.bottom() - 14.),
            Align2::LEFT_TOP,
            name,
            FontId::monospace(7.),
            color.gamma_multiply(0.8),
        );
        for j in 0..8 {
            let w = (third - 7.) / 8.;
            p.rect_filled(
                Rect::from_min_size(
                    Pos2::new(x + j as f32 * w, r.bottom() - 5.),
                    Vec2::new((w - 1.).max(1.), 2.),
                ),
                0.,
                color.gamma_multiply(if value * 8. > j as f32 { 1. } else { 0.12 }),
            );
        }
    }
}

/// The loading bay remains accessible even when the disc is absent.
pub fn disc_slot(
    p: &egui::Painter,
    rect: Rect,
    color: Color32,
    power: bool,
    busy: bool,
    loaded: bool,
) -> Rect {
    p.rect_filled(rect, 4., gray(8.));
    material(
        p,
        rect.shrink(2.),
        &[
            (0., gray(47.)),
            (0.15, gray(26.)),
            (0.72, gray(16.)),
            (1., gray(34.)),
        ],
    );
    p.rect_stroke(
        rect,
        4.,
        Stroke::new(1_f32, Color32::from_gray(53)),
        StrokeKind::Inside,
    );
    let opening = Rect::from_center_size(rect.center() + Vec2::new(0., 2.), Vec2::new(332., 8.));
    p.rect_filled(opening.expand(3.), 5., Color32::from_gray(37));
    p.line_segment(
        [
            opening.left_top() - Vec2::new(0., 2.),
            opening.right_top() - Vec2::new(0., 2.),
        ],
        Stroke::new(1_f32, Color32::from_gray(75)),
    );
    p.rect_filled(opening, 3., Color32::BLACK);
    let throat = opening.shrink2(Vec2::new(2., 1.));
    material(
        p,
        throat,
        &[(0., gray(1.)), (0.55, gray(5.)), (1., gray(24.))],
    );
    for i in 0..42 {
        let x = throat.left() + 4. + i as f32 * (throat.width() - 8.) / 42.;
        p.line_segment(
            [Pos2::new(x, throat.top()), Pos2::new(x, throat.top() + 2.)],
            Stroke::new(0.5_f32, gray(25.)),
        );
    }
    p.line_segment(
        [opening.left_bottom(), opening.right_bottom()],
        Stroke::new(1_f32, Color32::from_gray(93)),
    );
    p.text(
        rect.left_center() + Vec2::new(10., -5.),
        Align2::LEFT_CENTER,
        "COMPACT DISC",
        FontId::proportional(11.),
        Color32::from_gray(202),
    );
    p.text(
        rect.left_center() + Vec2::new(10., 8.),
        Align2::LEFT_CENTER,
        "CD LIBRARY  /  D",
        FontId::monospace(9.),
        Color32::from_gray(120),
    );
    let indicator = if power && (busy || loaded) {
        color
    } else {
        Color32::from_gray(65)
    };
    let led = rect.right_center() - Vec2::new(9., 7.);
    p.circle_filled(led, 5., indicator.gamma_multiply(0.18));
    p.circle_filled(led, 2.5, indicator);
    p.text(
        rect.right_center() - Vec2::new(17., 7.),
        Align2::RIGHT_CENTER,
        if busy {
            "BUSY"
        } else if loaded {
            "DISC IN"
        } else {
            "NO DISC"
        },
        FontId::monospace(10.),
        if power { color } else { Color32::DARK_GRAY },
    );
    p.text(
        rect.right_center() - Vec2::new(9., -8.),
        Align2::RIGHT_CENTER,
        "DIGITAL AUDIO",
        FontId::monospace(9.),
        Color32::from_gray(115),
    );
    opening
}

// Ease the disc into the roller plane, then let the drive pull it behind the slot.
fn smooth(t: f32) -> f32 {
    let t = t.clamp(0., 1.);
    t * t * (3. - 2. * t)
}
fn disc_motion(phase: &str, progress: f32) -> (f32, f32, f32) {
    let t = if phase == "INSERT" { progress } else { 1. - progress };
    let feed = smooth((t - 0.38) / 0.57);
    let lift = 1. - smooth((t - 0.12) / 0.29);
    (1. - feed, lift, t)
}
fn disc_position(opening: Rect, phase: &str, progress: f32) -> Pos2 {
    let (exposed, lift, _) = disc_motion(phase, progress);
    opening.center_bottom() + Vec2::new(32. * lift, -105. + 186. * exposed + 28. * lift)
}

// Perspective projection of a solid polycarbonate disc. The label, foil,
// spindle bore and sidewall use the same rigid transform.
struct DiscModel {
    center: Pos2,
    tilt: f32,
    yaw: f32,
    roll: f32,
    radius: f32,
}
impl DiscModel {
    fn project(&self, x: f32, y: f32, z: f32) -> Pos2 {
        let (rs, rc) = self.roll.sin_cos();
        let (x, y) = (x * rc - y * rs, x * rs + y * rc);
        let (sin, cos) = self.tilt.sin_cos();
        let (yaw_sin, yaw_cos) = self.yaw.sin_cos();
        let px = x * yaw_cos + z * yaw_sin;
        let pz = -x * yaw_sin + z * yaw_cos;
        let py = y * cos - pz * sin;
        let depth = y * sin + pz * cos;
        self.center + Vec2::new(px, py) * (690. / (690. - depth))
    }
    fn point(&self, a: f32, radius: f32, z: f32) -> Pos2 {
        self.project(a.cos() * radius * self.radius, a.sin() * radius * self.radius, z)
    }
}
fn disc_band(
    p: &egui::Painter,
    model: &DiscModel,
    radii: [f32; 2],
    depths: [f32; 2],
    color: impl Fn(f32, usize) -> Color32,
) {
    let mut mesh = egui::Mesh::default();
    let segments = 144;
    for i in 0..=segments {
        let a = i as f32 / segments as f32 * std::f32::consts::TAU;
        for j in 0..2 {
            mesh.colored_vertex(model.point(a, radii[j], depths[j]), color(a, j));
        }
    }
    for i in 0..segments as u32 {
        let a = i * 2;
        mesh.add_triangle(a, a + 1, a + 2);
        mesh.add_triangle(a + 1, a + 3, a + 2);
    }
    p.add(egui::Shape::mesh(mesh));
}
fn disc_ring(p: &egui::Painter, model: &DiscModel, r: f32, color: Color32, width: f32) {
    let points = (0..=144).map(|i| model.point(i as f32 / 144. * std::f32::consts::TAU, r, 0.2)).collect();
    p.add(egui::Shape::line(points, Stroke::new(width, color)));
}
fn printed_face(p: &egui::Painter, model: &DiscModel, art: &crate::disc_art::DiscArt) {
    const SEGMENTS: u32 = 144;
    const RINGS: u32 = 18;
    let mut mesh = egui::Mesh::with_texture(art.texture.id());
    for row in 0..=RINGS {
        let r = 0.255 + row as f32 / RINGS as f32 * 0.695;
        for i in 0..=SEGMENTS {
            let a = i as f32 / SEGMENTS as f32 * std::f32::consts::TAU;
            let (x, y) = (a.cos() * r, a.sin() * r);
            let light = 0.80 + 0.20 * (a + model.roll + 1.2).cos().max(0.);
            mesh.vertices.push(egui::epaint::Vertex {
                pos: model.point(a, r, 0.05),
                uv: Pos2::new(0.5 + x * 0.5, 0.5 + y * 0.5),
                color: Color32::from_gray((light * 255.) as u8),
            });
        }
    }
    for row in 0..RINGS {
        for i in 0..SEGMENTS {
            let a = row * (SEGMENTS + 1) + i;
            let b = a + SEGMENTS + 1;
            mesh.add_triangle(a, b, a + 1);
            mesh.add_triangle(a + 1, b, b + 1);
        }
    }
    p.add(egui::Shape::mesh(mesh));
}
// Project the glyph mesh itself so the lettering follows the printed surface,
// including perspective foreshortening and in-plane rotation.
fn printed_text(p: &egui::Painter, model: &DiscModel, text: &str, y: f32, font: FontId, max_width: f32, color: Color32) {
    let mut text: String = text.chars().take(43).collect();
    if text.chars().count() == 43 { text.push_str("..."); }
    let galley = p.layout_no_wrap(text, font, color);
    let scale = (max_width * model.radius / galley.size().x.max(1.)).min((model.radius / 116.).min(1.));
    let origin = galley.rect.center();
    let atlas = p.ctx().fonts(|f| f.font_image_size());
    for row in &galley.rows {
        let mut mesh = row.visuals.mesh.clone();
        for v in &mut mesh.vertices {
            let xy = (v.pos - origin) * scale;
            v.pos = model.project(xy.x, xy.y + y * model.radius, 0.22);
            if v.color == Color32::PLACEHOLDER { v.color = color; }
            v.uv.x /= atlas[0] as f32;
            v.uv.y /= atlas[1] as f32;
        }
        p.add(egui::Shape::mesh(mesh));
    }
}
fn optical_disc(p: &egui::Painter, model: &DiscModel, art: &crate::disc_art::DiscArt) {
    let thickness = 3.1;
    let shadow_height = model.radius * model.tilt.cos();
    for i in (0..12).rev() {
        p.add(egui::Shape::ellipse_filled(model.center + Vec2::new(9., 12.), Vec2::new(model.radius + 2. + i as f32 * 1.4, shadow_height + 2. + i as f32 * 0.85), Color32::from_black_alpha(10)));
    }
    disc_band(p, model, [0.12, 1.], [-thickness, -thickness], |_, _| gray(75.));
    disc_band(p, model, [1., 1.], [-thickness, 0.], |a, j| gray(112. + 74. * (a + model.roll + 0.8).cos() + j as f32 * 35.));
    // Exposed reflective alloy at the spindle and outside the printed label.
    for radii in [[0.12, 0.16], [0.16, 0.255], [0.95, 0.985], [0.985, 1.]] {
        disc_band(p, model, radii, [0., 0.], |a, j| {
            let angle = a + model.roll + model.yaw * 1.8 + model.tilt;
            let lobe = (angle * 2. - 0.5).cos().abs().powf(8.);
            let shine = (angle + 0.7).cos().max(0.).powf(20.);
            Color32::from(egui::ecolor::Hsva::new((angle * 0.44 + radii[j] * 2.).rem_euclid(1.), lobe * 0.48, (0.57 + lobe * 0.24 + shine * 0.19).min(1.), 1.))
        });
    }
    printed_face(p, model, art);
    // The spindle remains an actual hole; the inner wall is lit separately.
    disc_band(p, model, [0.12, 0.12], [-thickness, 0.], |a, j| gray(46. + (a + model.roll).cos() * 27. + j as f32 * 68.));
    for r in [0.12, 0.16, 0.19, 0.22, 0.255, 0.95, 0.96, 0.975, 0.985, 1.] {
        disc_ring(p, model, r, Color32::from_white_alpha(if r == 0.12 || r == 1. { 165 } else { 72 }), 0.6);
    }
    let white = Color32::from_rgb(241, 246, 250);
    printed_text(p, model, &art.title.to_uppercase(), -0.56, FontId::proportional(23.), 1.38, white);
    printed_text(p, model, &art.subtitle.to_uppercase(), -0.38, FontId::monospace(11.), 1.60, white);
    printed_text(p, model, &art.details, 0.39, FontId::monospace(12.), 1.65, white);
    printed_text(p, model, &art.catalogue, 0.57, FontId::monospace(10.), 1.35, Color32::from_rgb(205, 222, 232));
    // Thin glossy lacquer above the ink catches the moving light without
    // washing out the cover design or its typography.
    for (r0,r1) in [(0.26,0.55),(0.55,0.95)] {
        disc_band(p, model, [r0,r1], [0.3,0.3], |a, j| {
            let phase = a + model.roll + model.yaw * 2.2 - model.tilt * 0.7;
            let glare = (phase - 0.55).cos().max(0.).powf(28.) * (if j == 0 { 0.55 } else { 1. });
            Color32::from_white_alpha((glare * 67.) as u8)
        });
    }
}

pub fn disc_overlay(ctx: &egui::Context, opening: Rect, phase: &str, progress: f32, art: &crate::disc_art::DiscArt) {
    let screen = ctx.screen_rect();
    let clip = Rect::from_min_max(Pos2::new(screen.left(), opening.bottom()), screen.max);
    let (exposed, lift, t) = disc_motion(phase, progress);
    let mut p = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::new("physical-cd-overlay"))).with_clip_rect(clip);
    p.set_opacity(smooth(t / 0.09));
    let model = DiscModel {
        center: disc_position(opening, phase, progress),
        tilt: 1.36 - 0.26 * exposed - 0.79 * lift,
        yaw: (0.12 + 0.23 * (t * 10.).sin()) * lift,
        roll: (-0.22 + 0.40 * smooth(t / 0.38)) * lift,
        radius: 151. - 35. * lift,
    };
    optical_disc(&p, &model, art);
    if lift < 0.08 && exposed > 0.03 {
        let lip = Rect::from_min_size(opening.left_bottom() - Vec2::new(0., 2.), Vec2::new(opening.width(), 4.));
        p.rect_filled(lip, 1., Color32::from_gray(30));
        p.line_segment([lip.left_bottom(), lip.right_bottom()], Stroke::new(0.8_f32, gray(86.)));
    }
}

/// Static label inspection in the playlist drawer, using the same optical model.
pub fn disc_preview(ui: &mut egui::Ui, art: &crate::disc_art::DiscArt) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(168., 144.), Sense::hover());
    let model = DiscModel { center: rect.center() - Vec2::new(0., 3.), tilt: 0.35, yaw: 0.13, roll: -0.08, radius: 65. };
    optical_disc(&ui.painter().with_clip_rect(rect), &model, art);
}

pub fn disc_status(
    p: &egui::Painter,
    rect: Rect,
    color: Color32,
    phase: &str,
    progress: f32,
    time: f32,
) {
    p.rect_filled(rect, 4., color.gamma_multiply(0.06));
    p.rect_stroke(
        rect,
        4.,
        Stroke::new(1_f32, color.gamma_multiply(0.22)),
        StrokeKind::Inside,
    );
    let center = rect.center() - Vec2::new(0., 9.);
    p.circle_stroke(center, 23., Stroke::new(1_f32, color.gamma_multiply(0.55)));
    p.circle_stroke(center, 7., Stroke::new(1_f32, color));
    for i in 0..24 {
        let a = i as f32 * std::f32::consts::TAU / 24.;
        let brightness = (i as f32 / 24. - time * 0.8).rem_euclid(1.);
        let direction = Vec2::angled(a);
        p.line_segment(
            [center + direction * 10., center + direction * 21.],
            Stroke::new(2_f32, color.gamma_multiply(0.10 + brightness.powf(3.))),
        );
    }
    p.text(
        rect.center_bottom() - Vec2::new(0., 8.),
        Align2::CENTER_BOTTOM,
        format!(
            "{}  {:02}%",
            if phase == "READING DISC" {
                "READ"
            } else {
                phase
            },
            (progress * 100.) as u32
        ),
        FontId::monospace(10.),
        color,
    );
}

#[cfg(test)]
mod disc_overlay_tests {
    use super::*;

    #[test]
    fn disc_moves_through_slot_and_renders_on_foreground() {
        let slot = Rect::from_center_size(Pos2::new(350., 60.), Vec2::new(332., 8.));
        let inserted = disc_position(slot, "INSERT", 1.);
        let exposed = disc_position(slot, "INSERT", 0.);
        assert!(inserted.y + 92. < slot.bottom());
        assert!(exposed.y > slot.bottom());
        assert!(exposed.y + 116. < 306.);
        assert_eq!(disc_position(slot, "EJECT", 0.), inserted);
        assert_eq!(disc_position(slot, "EJECT", 1.), exposed);

        let ctx = egui::Context::default();
        let output = ctx.run(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(800., 306.))),
                ..Default::default()
            },
            |ctx| {
                let base = ctx.layer_painter(egui::LayerId::new(
                    egui::Order::Middle,
                    egui::Id::new("faceplate"),
                ));
                base.rect_filled(
                    Rect::from_min_size(Pos2::ZERO, Vec2::new(800., 306.)),
                    0.,
                    Color32::RED,
                );
                let art = crate::disc_art::DiscArt::new(ctx, "TEST DISC", &[], &[]);
                disc_overlay(ctx, slot, "INSERT", 0.18, &art);
            },
        );
        assert!(output.shapes.len() > 25);
        assert!(output.shapes.iter().any(|shape| matches!(&shape.shape, egui::Shape::Mesh(mesh) if mesh.texture_id != egui::TextureId::default())));
        let model = DiscModel {
            center: exposed,
            tilt: 0.88,
            yaw: 0.08,
            roll: 0.,
            radius: 151.,
        };
        assert!(model.point(0., 1., 0.).distance(model.point(0., 1., -3.2)) > 1.);
        assert!(model.point(1.57, 1., 0.).y > model.point(-1.57, 1., 0.).y);
        assert!(output.shapes.iter().skip(1).any(
            |shape| shape.clip_rect.top() == slot.bottom() && shape.clip_rect.bottom() == 306.
        ));
        assert!(matches!(output.shapes[0].shape, egui::Shape::Rect(_)));
    }
}
