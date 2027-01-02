//! What a built model is to the rest of the program: its faces, edges, mesh
//! and measures. Plain data, the same whichever modelling kernel built it.

use mendy_document::*;
use std::collections::HashMap;

/// A solid body of the part.
#[derive(Clone, Copy, Debug)]
pub struct BodyInfo {
    pub center: DVec3,
    /// Where its center was before it was moved, if it was.
    pub home: DVec3,
    /// Area, for surface bodies.
    pub volume: f64,
    pub feature: FeatureId,
    pub surface: bool,
}

/// A face of the built body, for picking and references.
#[derive(Clone, Debug)]
pub struct FaceInfo {
    pub id: u64,
    pub center: DVec3,
    /// Other points that could as well be its center (a face with a hole in
    /// its middle: the nearest points of the rim). Only from our own kernel.
    pub also: Vec<DVec3>,
    /// Where that rim is a circle about its middle any point of it could be:
    /// the circle, centre and radius. Only from our own kernel.
    pub ring: Option<(DVec3, f64)>,
    pub area: f64,
    /// Radius of cylinders, spheres and cones.
    pub radius: Option<f64>,
    /// Boundary edges, as indices into [`BuildOutput::edges`].
    pub edges: Vec<usize>,
    /// Outward normal at the center (planar faces: the plane normal).
    pub normal: DVec3,
    pub planar: bool,
    /// Axis for cylinders / cones: (origin, direction).
    pub axis: Option<(DVec3, DVec3)>,
    /// A cone: its radius is not the same all along.
    pub cone: bool,
    /// Center, for spheres.
    pub ball: Option<DVec3>,
    /// The color it has in the file it was imported from.
    pub color: Option<[f32; 3]>,
    pub solid: usize,
}

/// The model on one side of a plane, to be looked at.
#[derive(Clone, Default)]
pub struct Cut {
    pub mesh: RenderMesh,
    pub edges: Vec<EdgeInfo>,
    /// Its faces: `solid` counts the pieces.
    pub faces: Vec<FaceInfo>,
    /// Which body of the model each piece is of.
    pub of: Vec<usize>,
}

impl FaceInfo {
    /// A cylinder or cone, for a plane to be tangent to or go through.
    pub fn round(&self) -> Option<mendy_document::planes::PlaneGeo> {
        let (at, axis) = self.axis?;
        Some(mendy_document::planes::PlaneGeo::Round { at, axis: axis.try_normalize()?, radius: self.radius.filter(|_| !self.cone) })
    }
    pub fn face_ref(&self) -> FaceRef {
        FaceRef { point: self.center, normal: if self.planar { self.normal } else { DVec3::ZERO }, radius: self.radius.unwrap_or(0.0) }
    }
    pub fn frame(&self) -> Frame {
        face_frame(self.center, self.normal)
    }
}

#[derive(Clone, Debug)]
pub struct EdgeInfo {
    pub points: Vec<DVec3>,
    /// Denser sampling, for recognising the curve.
    pub fine: Vec<DVec3>,
    /// Its length along the exact curve; 0 where only the points are known.
    pub long: f64,
    pub solid: usize,
    pub index: usize,
}

impl EdgeInfo {
    pub fn length(&self) -> f64 {
        if self.long > 0.0 { self.long } else { self.fine.windows(2).map(|w| w[0].distance(w[1])).sum() }
    }
    pub fn edge_ref(&self) -> EdgeRef {
        let a = self.points[0];
        let b = *self.points.last().unwrap();
        EdgeRef { mid: polyline_mid(&self.points), a, b }
    }
}

/// How finely bodies are meshed to be shown, the Image Quality:
/// 0 low (fastest), 1 medium, 2 high (as fine as the edges are drawn).
static QUALITY: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(1);

/// Set the Image Quality: bodies built from now on are meshed with it.
pub fn set_image_quality(q: u8) {
    QUALITY.store(q.min(2), std::sync::atomic::Ordering::Relaxed);
}

pub fn image_quality() -> u8 {
    QUALITY.load(std::sync::atomic::Ordering::Relaxed)
}

/// How finely large models are meshed: 0 coarser than the Image Quality,
/// 1 as the Image Quality says, 2 coarser still.
static LARGE_QUALITY: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

/// Set the quality of large models: those built from now on are meshed with it.
pub fn set_large_quality(q: u8) {
    LARGE_QUALITY.store(q.min(2), std::sync::atomic::Ordering::Relaxed);
}

pub fn large_quality() -> u8 {
    LARGE_QUALITY.load(std::sync::atomic::Ordering::Relaxed)
}

/// How many built steps are kept to rebuild from: 0 few (less memory), 1
/// normal, 2 many (edits far back rebuild sooner).
static CACHE: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(1);

pub fn set_cache_budget(b: u8) {
    CACHE.store(b.min(2), std::sync::atomic::Ordering::Relaxed);
}

pub fn cache_budget() -> u8 {
    CACHE.load(std::sync::atomic::Ordering::Relaxed)
}

pub fn polyline_mid(pts: &[DVec3]) -> DVec3 {
    let total: f64 = pts.windows(2).map(|w| w[0].distance(w[1])).sum();
    let mut acc = 0.0;
    for w in pts.windows(2) {
        let l = w[0].distance(w[1]);
        if acc + l >= total / 2.0 && l > 0.0 {
            return w[0].lerp(w[1], (total / 2.0 - acc) / l);
        }
        acc += l;
    }
    pts[0]
}

/// Sketch frame on a planar face: normal = outward face normal, origin = the
/// part origin projected onto the face.
pub fn face_frame(point: DVec3, normal: DVec3) -> Frame {
    let n = normal.normalize();
    Frame::from_normal(n * point.dot(n), n)
}

#[derive(Clone, Default)]
pub struct RenderMesh {
    pub positions: Vec<[f32; 3]>,
    pub normals: Vec<[f32; 3]>,
    pub indices: Vec<u32>,
    /// Per-triangle index into [`BuildOutput::faces`].
    pub tri_face: Vec<usize>,
}

#[derive(Clone, Default)]
pub struct BuildOutput {
    pub mesh: RenderMesh,
    pub faces: Vec<FaceInfo>,
    pub edges: Vec<EdgeInfo>,
    pub frames: HashMap<FeatureId, Frame>,
    pub errors: HashMap<FeatureId, String>,
    pub bbox: Option<(DVec3, DVec3)>,
    pub volume: f64,
    pub solid_count: usize,
    pub split: HashMap<FeatureId, Vec<(DVec3, f64)>>,
    pub bodies: Vec<BodyInfo>,
    /// Assemblies: the component each body belongs to.
    pub labels: Vec<assembly::Label>,
    /// Between which places bodies are flexed.
    pub flexed: HashMap<FeatureId, flex::Reach>,
    /// Helices and other curves, for display.
    pub curves: HashMap<FeatureId, Vec<Vec<DVec3>>>,
    pub axes: HashMap<FeatureId, (DVec3, DVec3)>,
    /// Linear and circular patterns: where each copy goes, as the images of
    /// the X, Y and Z directions and of the origin (the original left out,
    /// and the copies skipped). Components follow them in an assembly.
    pub moves: HashMap<FeatureId, Vec<[DVec3; 4]>>,
    /// Reference points, and coordinate systems.
    pub points: HashMap<FeatureId, DVec3>,
    pub triads: HashMap<FeatureId, Frame>,
    /// Connection points: where each is, and the one on the other side.
    pub connects: HashMap<FeatureId, Vec<mendy_document::connect::Place>>,
    /// Structural members (weldments), for the cut list.
    pub members: Vec<weld::Member>,
    /// Time each feature took to build (ms), as last measured.
    pub times: HashMap<FeatureId, f64>,
    /// For each feature that has an appearance of its own: the faces (into
    /// `faces`) that it made. Every such feature is here, if with none.
    pub made: HashMap<FeatureId, Vec<usize>>,
    /// The same for two outputs whose bodies, faces and mesh are the very
    /// same (a sketch edited, say), so that what is drawn of them need not
    /// be made again. 0: not known.
    pub shape_key: u64,
}

/// Where the time goes: with MENDY_PROFILE=1, how long each step of the
/// builds took in all, and how often ([`profile_report`]). Off, a step costs
/// one look at a flag.
pub mod prof {
    use std::cell::RefCell;
    use std::collections::HashMap;

    thread_local! {
        static SPANS: RefCell<HashMap<&'static str, (f64, u32)>> = RefCell::new(HashMap::new());
    }

    pub fn on() -> bool {
        static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        *ON.get_or_init(|| std::env::var("MENDY_PROFILE").is_ok_and(|v| v != "0"))
    }

    /// `f`, timed under `name`.
    pub fn span<T>(name: &'static str, f: impl FnOnce() -> T) -> T {
        if !on() || cfg!(target_arch = "wasm32") {
            return f();
        }
        let began = std::time::Instant::now();
        let out = f();
        let ms = began.elapsed().as_secs_f64() * 1000.0;
        SPANS.with(|s| {
            let mut s = s.borrow_mut();
            let e = s.entry(name).or_default();
            e.0 += ms;
            e.1 += 1;
        });
        out
    }

    /// The steps, longest first, and forget them.
    pub fn report() -> String {
        let mut v: Vec<(&'static str, (f64, u32))> = SPANS.with(|s| s.borrow_mut().drain().collect());
        v.sort_by(|a, b| b.1.0.total_cmp(&a.1.0));
        v.iter().map(|(n, (ms, k))| format!("{ms:>10.1} ms {k:>6}x  {n}\n")).collect()
    }
}

/// Assemblies.
pub mod assembly {
    /// Who a body of an assembly belongs to.
    #[derive(Clone, Debug)]
    pub struct Label {
        pub part: u32,
        pub comp: u32,
        pub name: String,
        pub material: Option<String>,
    }
}

/// Flex.
pub mod flex {
    use mendy_document::*;

    /// The axis of a flex, what it reaches from and to along it, and the trim planes.
    #[derive(Clone, Copy, Debug)]
    pub struct Reach {
        pub o: DVec3,
        pub x: DVec3,
        pub z: DVec3,
        pub from: f64,
        pub to: f64,
        pub trim: [f64; 2],
        pub size: f64,
    }
}

/// Sheet metal.
pub mod sheet {
    use mendy_document::*;

    /// What a flat pattern looks like from above.
    #[derive(Clone, Debug, Default)]
    pub struct Flat {
        pub outlines: Vec<Vec<DVec2>>,
        pub bends: Vec<(DVec2, DVec2)>,
        /// The bends, for a bend table.
        pub table: Vec<BendNote>,
    }

    /// A bend line, the way it bends seen from above, its angle in degrees and
    /// its inside radius.
    #[derive(Clone, Debug)]
    pub struct BendNote {
        pub line: (DVec2, DVec2),
        pub up: bool,
        pub angle_deg: f64,
        pub radius: f64,
    }
}

/// Weldments.
pub mod weld {
    use mendy_document::weld::Profile;
    use mendy_document::*;

    /// A structural member as made: what the cut list says of it.
    #[derive(Clone, Debug, PartialEq)]
    pub struct Member {
        pub description: String,
        pub profile: Profile,
        /// Its line: start and direction; the profile's axes.
        pub frame: Frame,
        pub dir: DVec3,
        /// Half the size of the box around the profile.
        pub reach: f64,
    }
}

/// Evaluate.
pub mod extra {
    use mendy_document::*;
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed};

    #[derive(Clone, Copy, Debug)]
    pub struct BodyProps {
        pub volume: f64,
        pub area: f64,
        pub center: DVec3,
        /// Second moments about the world origin (per unit density).
        pub inertia: [[f64; 3]; 3],
    }

    /// Two bodies nearer than the clearance asked for: how near, and where.
    #[derive(Clone, Debug)]
    pub struct Gap {
        pub a: usize,
        pub b: usize,
        pub distance: f64,
        pub from: DVec3,
        pub to: DVec3,
    }

    /// What two versions of a part differ in.
    #[derive(Clone, Debug, Default)]
    pub struct Difference {
        /// Material only this one has: volume and center of each piece.
        pub added: Vec<(f64, DVec3)>,
        /// Material only the other one has.
        pub removed: Vec<(f64, DVec3)>,
        pub volumes: (f64, f64),
    }

    #[derive(Clone, Debug)]
    pub struct Clash {
        pub a: usize,
        pub b: usize,
        pub volume: f64,
        /// Where the overlap is: its centre, and its box (lowest, highest).
        pub center: DVec3,
        pub lo: DVec3,
        pub hi: DVec3,
    }

    /// What a check given up says.
    pub const STOPPED: &str = "Stopped before the end.";

    /// What a long check is looking at now.
    #[derive(Clone, Debug, Default)]
    pub enum Doing {
        #[default]
        Starting,
        /// Two bodies, by their number.
        Pair(usize, usize),
        Body(usize),
        Step(String),
    }

    /// How far a long check has come, read by its window while it runs on other
    /// threads; `stop` gives it up.
    #[derive(Default)]
    pub struct Progress {
        pub done: AtomicUsize,
        /// 0: not known (yet).
        pub total: AtomicUsize,
        pub stop: AtomicBool,
        now: Mutex<Doing>,
    }

    impl Progress {
        pub fn set(&self, d: Doing) {
            if let Ok(mut n) = self.now.lock() {
                *n = d;
            }
        }

        pub fn doing(&self) -> Doing {
            self.now.lock().map(|n| n.clone()).unwrap_or_default()
        }

        pub fn stopped(&self) -> bool {
            self.stop.load(Relaxed)
        }
    }
}
