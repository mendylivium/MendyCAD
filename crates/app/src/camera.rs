//! SolidWorks-style view navigation: orthographic or perspective camera, middle-mouse
//! rotate, Ctrl+middle pan, Shift+middle / wheel zoom, standard views.

use bevy::camera::{ScalingMode, Viewport};
use bevy::gizmos::config::{DefaultGizmoConfigGroup, GizmoConfigStore};
use bevy::input::mouse::{AccumulatedMouseMotion, AccumulatedMouseScroll, MouseScrollUnit};
use bevy::prelude::*;
use bevy::window::PrimaryWindow;

use crate::state::Cad;
use crate::ui::UiLayout;

/// Distance the camera sits behind its target. With an orthographic
/// projection this only has to clear the model.
pub const BACKOFF: f32 = 50_000.0;

#[derive(Component)]
pub struct CadCamera {
    pub target: Vec3,
    pub rot: Quat,
    /// World units (mm) per logical pixel.
    pub scale: f32,
    /// Perspective: distance from the eye to the target plane.
    pub eye: Option<f32>,
    pub anim: Option<ViewAnim>,
    pub previous: Vec<(Vec3, Quat, f32)>,
    /// Picked with a middle click: what the view turns about (in the
    /// document of this `Cad::uid`) instead of the middle of the model.
    pub pivot: Option<(u64, crate::view::Pivot)>,
    /// The middle button down: where, and how far the mouse went since,
    /// to tell a click from a drag.
    pub mid: Option<(Vec2, f32)>,
    /// Goes up whenever the user turns, moves or zooms the view.
    pub hand: u32,
    /// The last view that could be drawn, to go back to.
    pub good: (Vec3, Quat, f32),
}

/// Zoom stays within these (mm per pixel).
const NEAREST: f32 = 1e-4;
const FARTHEST: f32 = 1e4;

/// Can this view be drawn? One number that is none (NaN, infinite) would
/// leave the window empty, and every view after it starts from this one.
fn drawable(v: (Vec3, Quat, f32)) -> bool {
    v.0.is_finite() && v.1.is_finite() && v.1.length_squared() > 1e-6 && v.2.is_finite() && v.2 > 0.0
}

/// A box that a view can be fitted to.
pub fn usable_box(b: Option<(bevy::math::DVec3, bevy::math::DVec3)>) -> Option<(Vec3, Vec3)> {
    b.map(|(lo, hi)| (lo.as_vec3(), hi.as_vec3())).filter(|(lo, hi)| lo.is_finite() && hi.is_finite() && (*hi - *lo).length().is_finite())
}

#[derive(Clone, Copy)]
pub struct ViewAnim {
    pub from: (Vec3, Quat, f32),
    pub to: (Vec3, Quat, f32),
    pub t: f32,
}

impl CadCamera {
    pub fn forward(&self) -> Vec3 {
        self.rot * -Vec3::Z
    }

    /// This scale, with what is at `off` from the middle of the view staying there.
    pub fn zoom_to(&mut self, scale: f32, off: Option<Vec2>) {
        let scale = scale.clamp(NEAREST, FARTHEST);
        if let Some(off) = off {
            self.target += (self.rot * Vec3::X * off.x - self.rot * Vec3::Y * off.y) * (self.scale - scale);
        }
        self.scale = scale;
    }

    pub fn animate_to(&mut self, target: Vec3, rot: Quat, scale: f32) {
        let to = (target, rot, scale.clamp(NEAREST, FARTHEST));
        if !drawable(to) {
            warn!("Asked for a view that cannot be drawn: {to:?}");
            return;
        }
        // Previous View goes back to a view that was reached, not to one
        // halfway through a turn.
        let was = self.anim.map_or((self.target, self.rot, self.scale), |a| a.to);
        self.previous.push(was);
        if self.previous.len() > 20 {
            self.previous.remove(0);
        }
        self.anim = Some(ViewAnim { from: (self.target, self.rot, self.scale), to, t: 0.0 });
    }

    /// The same, without a place among the views that Previous View goes back to.
    pub fn glide_to(&mut self, target: Vec3, rot: Quat, scale: f32) {
        let n = self.previous.len();
        let first = self.previous.first().copied();
        self.animate_to(target, rot, scale);
        if self.previous.len() > n {
            self.previous.pop();
        } else if let (Some(f), true) = (first, n > 0) {
            // (The list was full: the oldest made room.)
            self.previous.pop();
            self.previous.insert(0, f);
        }
    }

    /// Back to the last view that could be drawn if this one cannot be.
    /// Returns whether it had to.
    fn keep_drawable(&mut self) -> bool {
        self.scale = self.scale.clamp(NEAREST, FARTHEST);
        let now = (self.target, self.rot, self.scale);
        if drawable(now) {
            self.good = now;
            return false;
        }
        warn!("A view that cannot be drawn ({now:?}); back to the last one.");
        (self.target, self.rot, self.scale) = self.good;
        self.anim = None;
        self.previous.retain(|v| drawable(*v));
        true
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StdView {
    Front,
    Back,
    Left,
    Right,
    Top,
    Bottom,
    Isometric,
    Trimetric,
}

impl StdView {
    pub fn label(self) -> &'static str {
        match self {
            StdView::Front => "Front",
            StdView::Back => "Back",
            StdView::Left => "Left",
            StdView::Right => "Right",
            StdView::Top => "Top",
            StdView::Bottom => "Bottom",
            StdView::Isometric => "Isometric",
            StdView::Trimetric => "Trimetric",
        }
    }

    /// A cube with the side that is looked at lit.
    pub fn icon(self) -> crate::icons::Icon {
        use crate::icons::{Icon, Side};
        match self {
            StdView::Front => Icon::CubeSide(Side::Front),
            StdView::Back => Icon::CubeSide(Side::Back),
            StdView::Left => Icon::CubeSide(Side::Left),
            StdView::Right => Icon::CubeSide(Side::Right),
            StdView::Top => Icon::CubeSide(Side::Top),
            StdView::Bottom => Icon::CubeSide(Side::Bottom),
            StdView::Isometric => Icon::Isometric,
            StdView::Trimetric => Icon::Trimetric,
        }
    }

    pub fn rotation(self) -> Quat {
        // Camera looks along its local -Z. look_to gives a camera rotation.
        let look = |dir: Vec3, up: Vec3| Transform::IDENTITY.looking_to(dir, up).rotation;
        match self {
            StdView::Front => look(-Vec3::Z, Vec3::Y),
            StdView::Back => look(Vec3::Z, Vec3::Y),
            StdView::Left => look(Vec3::X, Vec3::Y),
            StdView::Right => look(-Vec3::X, Vec3::Y),
            StdView::Top => look(-Vec3::Y, -Vec3::Z),
            StdView::Bottom => look(Vec3::Y, Vec3::Z),
            StdView::Isometric => look(-Vec3::new(1.0, 1.0, 1.0).normalize(), Vec3::Y),
            StdView::Trimetric => look(-Vec3::new(0.62, 0.45, 0.85).normalize(), Vec3::Y),
        }
    }
}

/// From that side (not straight up or down), the model upright.
pub fn from_side(d: Vec3) -> Quat {
    Transform::IDENTITY.looking_to(-d.normalize(), Vec3::Y).rotation
}

/// Rotation that looks straight at a plane (SolidWorks "Normal To").
pub fn normal_to(normal: Vec3, up: Vec3) -> Quat {
    Transform::IDENTITY.looking_to(-normal, up).rotation
}

pub fn spawn_camera(mut commands: Commands, mut meshes: ResMut<Assets<Mesh>>, mut mats: ResMut<Assets<StandardMaterial>>, mut egui_settings: ResMut<bevy_egui::EguiGlobalSettings>) {
    // Dedicated full-window camera for the UI, so the 3D viewport can shrink
    // to the area between the panels.
    egui_settings.auto_create_primary_context = false;
    commands.spawn((
        bevy_egui::PrimaryEguiContext,
        Camera2d,
        bevy::camera::visibility::RenderLayers::none(),
        // Over the model and the magnifier (`tablet::Lens`).
        Camera { order: 2, clear_color: ClearColorConfig::None, ..default() },
    ));
    let rot = StdView::Trimetric.rotation();
    let cam = commands
        .spawn((
            Camera3d::default(),
            ortho(0.25),
            Msaa::Sample4,
            bevy::core_pipeline::tonemapping::Tonemapping::None,
            // Colors as they are: no tonemapping, so no dithering to go with it.
            bevy::render::view::DebandDither::Disabled,
            Transform::from_translation(rot * Vec3::Z * BACKOFF).with_rotation(rot),
            CadCamera { target: Vec3::ZERO, rot, scale: 0.25, eye: None, anim: None, previous: vec![], pivot: None, mid: None, hand: 0, good: (Vec3::ZERO, rot, 0.25) },
        ))
        .id();
    // Headlight that follows the view, like SolidWorks' default lighting.
    commands.entity(cam).with_children(|c| {
        c.spawn((DirectionalLight { illuminance: 3600.0, shadow_maps_enabled: false, ..default() }, Transform::from_xyz(0.3, 0.5, 1.0).looking_at(Vec3::ZERO, Vec3::Y)));
        // Background gradient quad, kept just in front of the far plane.
        let mut m = Mesh::new(bevy::mesh::PrimitiveTopology::TriangleList, bevy::asset::RenderAssetUsages::default());
        m.insert_attribute(Mesh::ATTRIBUTE_POSITION, vec![[-0.5f32, -0.5, 0.0], [0.5, -0.5, 0.0], [0.5, 0.5, 0.0], [-0.5, 0.5, 0.0]]);
        m.insert_attribute(Mesh::ATTRIBUTE_NORMAL, vec![[0.0f32, 0.0, 1.0]; 4]);
        let lin = |r, g, b| Color::srgb(r, g, b).to_linear().to_f32_array();
        let bottom = lin(0.97, 0.98, 0.99);
        let top = lin(0.74, 0.80, 0.88);
        m.insert_attribute(Mesh::ATTRIBUTE_COLOR, vec![bottom, bottom, top, top]);
        m.insert_indices(bevy::mesh::Indices::U32(vec![0, 1, 2, 0, 2, 3]));
        c.spawn((
            Mesh3d(meshes.add(m)),
            MeshMaterial3d(mats.add(StandardMaterial { base_color: Color::WHITE, unlit: true, ..default() })),
            Transform::from_xyz(0.0, 0.0, -BACKOFF * 1.99),
            Background,
            bevy::light::NotShadowCaster,
        ));
    });
}

#[derive(Component)]
pub struct Background;


/// This much of the window, and never anything outside it: the graphics card
/// refuses that, and the engine then ends the program. A window without a
/// frame is minimized to a small bar on Windows, where the view, below the
/// ribbon, would begin outside it.
pub fn within(window: &Window, pos: UVec2, size: UVec2) -> Viewport {
    let whole = UVec2::new(window.physical_width(), window.physical_height()).max(UVec2::ONE);
    let pos = pos.min(whole - 1);
    Viewport { physical_position: pos, physical_size: size.min(whole.saturating_sub(pos)).max(UVec2::ONE), ..default() }
}

pub fn update_viewport(layout: Res<UiLayout>, window: Single<&Window, With<PrimaryWindow>>, mut cams: Query<&mut Camera, With<CadCamera>>) {
    let Ok(mut cam) = cams.single_mut() else { return };
    let sf = window.scale_factor();
    let r = layout.viewport;
    if r.width() < 2.0 || r.height() < 2.0 {
        return;
    }
    let pos = UVec2::new((r.min.x * sf) as u32, (r.min.y * sf) as u32);
    let vp = within(&window, pos, UVec2::new((r.width() * sf) as u32, (r.height() * sf) as u32));
    if cam.viewport.as_ref().map(|v| (v.physical_position, v.physical_size)) != Some((vp.physical_position, vp.physical_size)) {
        cam.viewport = Some(vp);
    }
}

/// Apply navigation input and animation, then write the transform.
#[allow(clippy::too_many_arguments)]
pub fn navigate(
    time: Res<Time>,
    buttons: Res<ButtonInput<MouseButton>>,
    keys: Res<ButtonInput<KeyCode>>,
    motion: Res<AccumulatedMouseMotion>,
    scroll: Res<AccumulatedMouseScroll>,
    layout: Res<UiLayout>,
    cad: Res<Cad>,
    window: Single<&Window, With<PrimaryWindow>>,
    mut q: Query<(&mut CadCamera, &mut Transform, &mut Projection)>,
    mut gizmos: ResMut<GizmoConfigStore>,
    mut bg: Query<&mut Transform, (With<Background>, Without<CadCamera>)>,
    vi: Res<crate::view::ViewInfo>,
) {
    let Ok((mut cam, mut tf, mut proj)) = q.single_mut() else { return };
    let cursor = window.cursor_position();
    let over_vp = cursor.is_some_and(|c| layout.viewport.contains(c)) && !layout.pointer_over_ui;
    let ctrl = keys.any_pressed([KeyCode::ControlLeft, KeyCode::ControlRight]);
    let shift = keys.any_pressed([KeyCode::ShiftLeft, KeyCode::ShiftRight]);
    let alt = keys.any_pressed([KeyCode::AltLeft, KeyCode::AltRight]);

    let prefs = crate::prefs::get();
    // Rotation pivot: center of the model (SolidWorks rotates about it).
    let middle = usable_box(cad.out.bbox.or_else(|| crate::assembly::plan_box(&cad))).map_or(Vec3::ZERO, |(lo, hi)| (lo + hi) * 0.5);
    let delta = motion.delta;
    // A middle click on a vertex, an edge or a face: the view turns about
    // it from now on; on nothing, about the middle of the model again.
    if buttons.just_pressed(MouseButton::Middle) && over_vp && !ctrl && !shift && !alt {
        cam.mid = cursor.map(|c| (c, 0.0));
    }
    if let Some(m) = cam.mid.as_mut() {
        m.1 += delta.length();
    }
    if !buttons.pressed(MouseButton::Middle) {
        if let (Some((_, moved)), Some(c)) = (cam.mid.take(), cursor) {
            if moved < 3.0 && over_vp {
                cam.pivot = crate::view::pick_pivot(&cad, &vi, c).map(|p| (cad.uid, p));
            }
        }
    }
    let chosen = cam.pivot.filter(|p| p.0 == cad.uid).map(|p| p.1);
    let pivot = match chosen {
        Some(crate::view::Pivot::Point(p) | crate::view::Pivot::Axis(p, _)) => p,
        None => middle,
    };
    let mid = buttons.pressed(MouseButton::Middle) && (layout.mid_drag_started_in_vp || over_vp);
    // Two fingers on the trackpad of a Mac are the middle button. (A wheel
    // counts lines there, and zooms as everywhere.)
    let fingers = crate::mac::MAC && over_vp && scroll.unit == MouseScrollUnit::Pixel && scroll.delta != Vec2::ZERO;
    let (mid, delta) = if fingers { (true, scroll.delta) } else { (mid, delta) };
    if mid && delta != Vec2::ZERO {
        cam.anim = None;
        cam.hand = cam.hand.wrapping_add(1);
        if ctrl {
            // Pan
            let right = cam.rot * Vec3::X;
            let up = cam.rot * Vec3::Y;
            let s = cam.scale;
            cam.target -= right * delta.x * s - up * delta.y * s;
        } else if shift {
            // Zoom: drag down = zoom in? SolidWorks: drag up zooms in.
            let f = (1.0 + delta.y * 0.005).clamp(0.5, 2.0);
            cam.scale = (cam.scale * f).clamp(NEAREST, FARTHEST);
        } else if alt {
            // Roll about the view direction.
            let r = Quat::from_axis_angle(cam.forward(), delta.x * 0.005);
            cam.rot = (r * cam.rot).normalize();
        } else if let Some(crate::view::Pivot::Axis(p, d)) = chosen {
            // About an edge: the larger of the two motions turns it.
            let m = if delta.x.abs() >= delta.y.abs() { delta.x } else { delta.y };
            let r = Quat::from_axis_angle(d, -m * 0.008 * prefs.rotate_speed);
            cam.target = p + r * (cam.target - p);
            cam.rot = (r * cam.rot).normalize();
        } else {
            let up = cam.rot * Vec3::Y;
            let right = cam.rot * Vec3::X;
            let r = Quat::from_axis_angle(up, -delta.x * 0.008 * prefs.rotate_speed) * Quat::from_axis_angle(right, -delta.y * 0.008 * prefs.rotate_speed);
            cam.target = pivot + r * (cam.target - pivot);
            cam.rot = (r * cam.rot).normalize();
        }
    }

    // Wheel zoom about the cursor.
    if over_vp && !fingers && scroll.delta.y != 0.0 {
        cam.anim = None;
        cam.hand = cam.hand.wrapping_add(1);
        let lines = match scroll.unit {
            MouseScrollUnit::Line => scroll.delta.y,
            MouseScrollUnit::Pixel => scroll.delta.y / 40.0,
        };
        // SolidWorks default: roll the wheel forward (away) to zoom out.
        let dir = if cad.reverse_wheel { -1.0 } else { 1.0 };
        let f = (1.0 + 0.12f32).powf(lines * dir * prefs.zoom_speed);
        let scale = cam.scale * f;
        cam.zoom_to(scale, cursor.filter(|_| prefs.zoom_to_cursor).map(|c| c - layout.viewport.center()));
    }

    // Arrow keys, like SolidWorks: rotate 15° (Shift: 90°); Ctrl+Left /
    // Ctrl+Right rotate 10° for finer steps; Ctrl+Up / Ctrl+Down pan;
    // Alt+Left / Alt+Right turn the model clockwise / counterclockwise.
    if layout.keyboard_free && cad.sketch.as_ref().is_none_or(|s| s.modify.is_none()) {
        let step = if shift { std::f32::consts::FRAC_PI_2 } else { 15f32.to_radians() };
        // A key pressed while the view still turns goes on from where that
        // turn ends, so quick presses add up and lose nothing.
        let (base_t, base_q, base_s) = cam.anim.map_or((cam.target, cam.rot, cam.scale), |a| a.to);
        let up = base_q * Vec3::Y;
        let right = base_q * Vec3::X;
        let toward_eye = base_q * Vec3::Z;
        let pressed = |k| keys.just_pressed(k);
        let (l, rt, u, d) = (pressed(KeyCode::ArrowLeft), pressed(KeyCode::ArrowRight), pressed(KeyCode::ArrowUp), pressed(KeyCode::ArrowDown));
        if l || rt || u || d {
            cam.hand = cam.hand.wrapping_add(1);
        }
        if ctrl && !alt && (l || rt) {
            let fine = 10f32.to_radians();
            let r = Quat::from_axis_angle(up, if l { -fine } else { fine });
            let (t, q, s) = (pivot + r * (base_t - pivot), (r * base_q).normalize(), base_s);
            cam.animate_to(t, q, s);
        } else if ctrl {
            // A tenth of the view each time; the model goes the way of the arrow.
            let size = layout.viewport.size().max(Vec2::ONE) * base_s * 0.1;
            let mut shift_by = Vec3::ZERO;
            if u {
                shift_by -= up * size.y;
            }
            if d {
                shift_by += up * size.y;
            }
            if shift_by != Vec3::ZERO {
                let (t, q, s) = (base_t + shift_by, base_q, base_s);
                cam.animate_to(t, q, s);
            }
        } else {
            let mut r = None;
            if alt {
                // Turning the eye one way turns the model the other.
                if l {
                    r = Some(Quat::from_axis_angle(toward_eye, step));
                }
                if rt {
                    r = Some(Quat::from_axis_angle(toward_eye, -step));
                }
            } else {
                if l {
                    r = Some(Quat::from_axis_angle(up, -step));
                }
                if rt {
                    r = Some(Quat::from_axis_angle(up, step));
                }
                if u {
                    r = Some(Quat::from_axis_angle(right, -step));
                }
                if d {
                    r = Some(Quat::from_axis_angle(right, step));
                }
            }
            if let Some(r) = r {
                let (t, q, s) = (pivot + r * (base_t - pivot), (r * base_q).normalize(), base_s);
                cam.animate_to(t, q, s);
            }
        }
    }

    // Animation.
    if let Some(mut a) = cam.anim {
        a.t = (a.t + time.delta_secs() / prefs.transition.max(1e-4)).min(1.0);
        let e = 1.0 - (1.0 - a.t).powi(3);
        cam.target = a.from.0.lerp(a.to.0, e);
        cam.rot = a.from.1.slerp(a.to.1, e);
        cam.scale = a.from.2 + (a.to.2 - a.from.2) * e;
        cam.anim = if a.t >= 1.0 { None } else { Some(a) };
    }
    cam.keep_drawable();

    let vp = layout.viewport.size().max(Vec2::ONE);
    // Zooming narrows the view angle instead of moving the eye, so the eye
    // never enters the model.
    let perspective = cad.perspective;
    // Without perspective, sliding the target along the view changes
    // nothing that is seen; kept level with the middle of the model, panning,
    // zooming at the cursor and turning about a far point can never carry the
    // model out of the depth that is drawn (where it vanished until Previous
    // View).
    if !perspective && middle.is_finite() {
        let f = cam.forward();
        let off = (cam.target - middle).dot(f);
        if off.abs() > 1.0 {
            cam.target -= f * off;
        }
    }
    cam.eye = perspective.then(|| {
        let in_front = (cam.target - middle).dot(cam.forward()).max(0.0);
        (cad.model_extent() * 5.0 + in_front).max(vp.y * cam.scale / (2.0 * 22.5f32.to_radians().tan()))
    });
    // Keep the edges just in front of their faces.
    let edges = -edge_bias(cam.scale, cam.eye, gizmos.config::<DefaultGizmoConfigGroup>().0.line.width);
    if gizmos.config::<DefaultGizmoConfigGroup>().0.depth_bias != edges {
        gizmos.config_mut::<DefaultGizmoConfigGroup>().0.depth_bias = edges;
    }
    // The grid on a face being sketched on, likewise; as a floor it is behind
    // the shadow that lies on it.
    let bias = if cad.sketch.is_some() { edges } else if cam.eye.is_some() { 0.0003 } else { 0.00001 };
    if gizmos.config::<crate::view_aids::FloorGrid>().0.depth_bias != bias {
        gizmos.config_mut::<crate::view_aids::FloorGrid>().0.depth_bias = bias;
        // (Its axes over its other lines, which hide them even where they have
        // all but faded out.)
        gizmos.config_mut::<crate::view_aids::FloorAxes>().0.depth_bias = bias - bias.abs() * 0.4;
    }
    tf.translation = cam.target - cam.forward() * cam.eye.unwrap_or(BACKOFF);
    tf.rotation = cam.rot;
    let (back, grow) = match cam.eye {
        Some(d) => {
            let near = d * 0.02;
            *proj = Projection::Perspective(PerspectiveProjection {
                fov: 2.0 * (vp.y * cam.scale / (2.0 * d)).atan(),
                aspect_ratio: vp.x / vp.y,
                near,
                far: d * 60.0,
                near_clip_plane: Vec4::new(0.0, 0.0, -1.0, -near),
            });
            (d * 50.0, 50.0)
        }
        None => {
            if let Projection::Orthographic(o) = &mut *proj {
                o.scale = cam.scale;
            } else {
                *proj = ortho(cam.scale);
            }
            (BACKOFF * 1.99, 1.0)
        }
    };
    for mut b in bg.iter_mut() {
        b.translation.z = -back;
        b.scale = Vec3::new(vp.x * cam.scale * 1.05 * grow + 1.0, vp.y * cam.scale * 1.05 * grow + 1.0, 1.0);
    }
}

/// The mark of the pivot picked with a middle click, red as in SolidWorks.
pub fn draw_pivot(cad: Res<Cad>, vi: Res<crate::view::ViewInfo>, q: Query<&CadCamera>, mut ov: Gizmos<crate::scene::Overlay>) {
    let Ok(cam) = q.single() else { return };
    let Some(c) = cam.pivot.filter(|p| p.0 == cad.uid).map(|p| p.1) else { return };
    let red = Color::srgb(0.9, 0.1, 0.1);
    let at = |p: Vec3| vi.scale * vi.magnify(vi.depth(p));
    match c {
        crate::view::Pivot::Point(p) => {
            let r = at(p) * 7.0;
            ov.circle(Isometry3d::new(p, cam.rot), r, red);
            ov.line(p - cam.rot * Vec3::X * r * 1.6, p + cam.rot * Vec3::X * r * 1.6, red);
            ov.line(p - cam.rot * Vec3::Y * r * 1.6, p + cam.rot * Vec3::Y * r * 1.6, red);
        }
        crate::view::Pivot::Axis(p, d) => {
            let l = cad.model_extent() * 0.6;
            ov.line(p - d * l, p + d * l, red);
            ov.circle(Isometry3d::new(p, cam.rot), at(p) * 5.0, red);
        }
    }
}

/// How far before its face the light on a picked one is, in millimetres.
fn lift() -> f32 {
    crate::scene::LIFT * BACKOFF * 2.0 / (1u32 << 24) as f32
}

/// How far toward the eye the edges are drawn, as gizmos count it: about as
/// far as they are wide, so that a sloping face does not eat into them. Were it
/// one length at every zoom, the edges that go away behind a face would show
/// through it for a stretch at each corner when seen from near by. `scale`:
/// millimetres to a pixel; `eye`: how far off the eye is, in perspective.
fn edge_bias(scale: f32, eye: Option<f32>, width: f32) -> f32 {
    // (No more than this, in millimetres: thin sheets have edges behind them.)
    // (Before the light on picked faces, too.)
    let far = (lift() + scale * (1.5 + 0.5 * width)).min(0.35);
    match eye {
        // (The near plane is at a fiftieth of that.)
        Some(d) => (far / (d * 50f32.ln())).max(1e-6),
        // (Half way through all the depth there is.)
        None => far / (BACKOFF * 2.0 * 0.5 * 2f32.ln()),
    }
}

fn ortho(scale: f32) -> Projection {
    Projection::Orthographic(OrthographicProjection { near: 0.0, far: BACKOFF * 2.0, scaling_mode: ScalingMode::WindowSize, scale, ..OrthographicProjection::default_3d() })
}

/// Fit everything (body, sketches, planes) into the viewport.
pub fn fit_scale(lo: Vec3, hi: Vec3, rot: Quat, vp: Vec2) -> (Vec3, f32) {
    let center = (lo + hi) * 0.5;
    let inv = rot.inverse();
    let mut ext = Vec2::ZERO;
    for i in 0..8 {
        let c = Vec3::new(if i & 1 == 0 { lo.x } else { hi.x }, if i & 2 == 0 { lo.y } else { hi.y }, if i & 4 == 0 { lo.z } else { hi.z });
        let l = inv * (c - center);
        ext = ext.max(l.truncate().abs());
    }
    // Between the panels of a small window there may be no room left.
    let vp = vp.max(Vec2::splat(2.0));
    let s = (ext.x * 2.0 / (vp.x * 0.8)).max(ext.y * 2.0 / (vp.y * 0.8)).max(0.005);
    (center, s)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_view_stays_in_a_small_window() {
        let of = |w, h| {
            let mut win = Window::default();
            win.resolution.set_physical_resolution(w, h);
            let v = within(&win, UVec2::new(300, 160), UVec2::new(1000, 700));
            (v.physical_position.x, v.physical_position.y, v.physical_size.x, v.physical_size.y)
        };
        assert_eq!(of(1600, 1000), (300, 160, 1000, 700));
        assert_eq!(of(1200, 800), (300, 160, 900, 640));
        // Minimized on Windows.
        assert_eq!(of(160, 28), (159, 27, 1, 1));
        assert_eq!(of(0, 0), (0, 0, 1, 1));
    }

    fn cam() -> CadCamera {
        let rot = StdView::Trimetric.rotation();
        CadCamera { target: Vec3::ZERO, rot, scale: 0.25, eye: None, anim: None, previous: vec![], pivot: None, mid: None, hand: 0, good: (Vec3::ZERO, rot, 0.25) }
    }

    #[test]
    fn edges_stand_a_few_pixels_before_their_faces() {
        // As the gizmos' shader does it: depth^(1 - bias), 1 at the near plane.
        for scale in [0.01f32, 0.05, 0.1, 5.0] {
            let want = (lift() as f64 + scale as f64 * 2.2).min(0.35);
            let all = BACKOFF as f64 * 2.0;
            let b = edge_bias(scale, None, 1.4) as f64;
            let moved = (0.5f64.powf(1.0 - b) - 0.5) * all;
            assert!((moved - want).abs() < want * 0.01, "{scale}: {moved}");
            let d = 500.0f64;
            let b = edge_bias(scale, Some(d as f32), 1.4) as f64;
            let moved = d - d * 0.02 / 0.02f64.powf(1.0 - b);
            assert!((moved - want).abs() < want * 0.01, "{scale}: {moved}");
        }
    }
    #[test]
    fn fitting_without_room_is_still_a_view() {
        let rot = StdView::Isometric.rotation();
        for vp in [Vec2::ZERO, Vec2::new(0.0, 500.0), Vec2::new(-40.0, 500.0), Vec2::new(800.0, 600.0)] {
            let (t, s) = fit_scale(Vec3::splat(-50.0), Vec3::splat(50.0), rot, vp);
            assert!(drawable((t, rot, s)), "{vp:?}: {t:?} {s}");
        }
    }

    #[test]
    fn a_view_that_is_none_is_refused() {
        let mut c = cam();
        let rot = c.rot;
        for (t, q, s) in [(Vec3::NAN, rot, 1.0), (Vec3::ZERO, Quat::from_xyzw(f32::NAN, 0.0, 0.0, 1.0), 1.0), (Vec3::ZERO, rot, f32::NAN), (Vec3::INFINITY, rot, 1.0)] {
            c.animate_to(t, q, s);
            assert!(c.anim.is_none() && c.previous.is_empty());
        }
        c.animate_to(Vec3::X, rot, f32::INFINITY);
        assert_eq!(c.anim.unwrap().to.2, FARTHEST);
    }

    #[test]
    fn a_broken_view_comes_back_by_itself() {
        let mut c = cam();
        c.target = Vec3::new(1.0, 2.0, 3.0);
        assert!(!c.keep_drawable());
        c.target.y = f32::NAN;
        c.scale = f32::INFINITY;
        c.previous.push((Vec3::NAN, c.rot, 1.0));
        assert!(c.keep_drawable());
        assert_eq!((c.target, c.scale), (Vec3::new(1.0, 2.0, 3.0), 0.25));
        assert!(c.previous.is_empty());
        assert!(!c.keep_drawable());
    }

    #[test]
    fn a_box_of_no_numbers_is_not_fitted_to() {
        use bevy::math::DVec3;
        assert!(usable_box(Some((DVec3::ZERO, DVec3::new(1.0, f64::NAN, 1.0)))).is_none());
        assert!(usable_box(Some((DVec3::ZERO, DVec3::splat(1e300)))).is_none());
        assert_eq!(usable_box(Some((DVec3::ZERO, DVec3::ONE))), Some((Vec3::ZERO, Vec3::ONE)));
    }
}
