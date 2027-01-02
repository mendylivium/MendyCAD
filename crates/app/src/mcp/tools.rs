//! What AI programs can do.

use std::path::{Path, PathBuf};

use bevy::math::Quat;
use mendy_document::assembly::MateKind;
use mendy_document::extra::MATERIALS;
use mendy_document::sketch::{Constraint, DefinitionState, DistOrient, EntityKind, PointId, Sketch};
use mendy_document::*;
use mendy_kernel::Kernel;
use serde_json::{Value, json};

use super::{png, text};
use crate::camera::StdView;
use crate::commands;
use crate::platform;
use crate::state::{Cad, Sel};

pub const INSTRUCTIONS: &str = "Mendy CAD is a parametric 3D modeler that works like SolidWorks. Units: millimetres and degrees. The user sees everything you do in an open window and can undo it. When asked to design or build something, do it with these tools straight away.

Start: for anything more than one simple shape, read the skill for that work with `skill` first (mendy-modeling for a new part, mendy-editing to change one, mendy-assembly, mendy-drawings, mendy-sheetmetal, mendy-printing; mendy-checking for the checks): command shapes, plane axes, worked examples, the traps and what errors mean. Then get_state, to see what is open.

Plan as numbers before the first call: the global variables, where the part sits (centred on the origin), each feature with the world point [x, y, z] you will use to pick its edges or faces, and the volume you expect. Then build in a few batch calls, one per stage, each with expect {volume_mm3}: all-or-nothing, the reply names the failing step. Name every feature (name).

Pick faces and edges by a point on them, [x, y, z], worked out from your numbers: indices change with every change of the model. Plates, blocks, bosses and holes are quickest as box, cylinder and hole {position}, without a sketch; sketch other profiles.

A number may be an expression of global variables (\"L/2 - 6\"): the dimension then follows it. When the user may want to change sizes later (a parametric or dynamic design), make global variables with set_equations first and use them; list_equations shows the table.

ok: true alone proves nothing: compare the volume with your number (a cut that removes nothing is an error). Fix, don't rebuild: edit_feature, set_dimension, set_equations, undo. A failed call changes nothing. Do not save over files the user did not ask you to change.";

type Args<'a> = &'a Value;
type Result<T> = std::result::Result<T, String>;

struct Tool {
    name: &'static str,
    about: &'static str,
    /// Properties of the arguments, and which of them are needed.
    args: &'static str,
    need: &'static [&'static str],
    reads: bool,
}

const NONE: &str = "{}";
const FEATURE: &str = r#"{"name":{"type":"string","description":"Name of the feature, as in get_state"}}"#;

const TOOLS: &[Tool] = &[
    Tool { name: "skill", about: "Mendy CAD's skills: how to do a kind of work with these tools, with command shapes, worked examples, checks and traps. Without a name, the list of skills and when to read each; with a name (mendy-modeling, mendy-editing, mendy-checking, mendy-assembly, mendy-drawings, mendy-sheetmetal, mendy-printing, mendy-simulation, mendy-cam, mendy-reporting), the skill and its reference. Read the one for the work before starting it.", args: r#"{"name":{"type":"string","description":"Like mendy-modeling; left out: the list"},"file":{"type":"string","description":"Only this file of the skill: SKILL.md or reference.md"}}"#, need: &[], reads: true },
    Tool { name: "guide", about: "The same as skill {\"name\": \"mendy-modeling\"}: how to model a part with these tools, with the workflow, plane axes, picking by a point, variables, sketches, features, a worked example, traps and errors.", args: NONE, need: &[], reads: true },
    Tool { name: "get_state", about: "The open document: features with their errors, bodies, components and mates, whether it is saved, and what the user has selected.", args: NONE, need: &[], reads: true },
    Tool { name: "render_view", about: "A picture of the model, or of the sheet if a drawing is in front. All of it, unless components, bodies or a box are given: those fill the picture, for a close look.", args: r#"{"view":{"type":"string","enum":["isometric","trimetric","front","back","left","right","top","bottom"]},"from":{"type":"array","items":{"type":"number"},"description":"Any side to look from, instead of view: [1, 0.5, 1] is from the right, a little above, in front"},"components":{"type":"array","items":{"type":"string"},"description":"Assemblies: these fill the picture, like Valve<1>"},"bodies":{"type":"array","items":{"type":"integer"},"description":"Parts: the same with bodies, by index"},"box":{"type":"array","items":{"type":"array","items":{"type":"number"}},"description":"What is between these two corners fills the picture, [[x, y, z], [x, y, z]]"},"alone":{"type":"boolean","description":"Leave out everything but those components or bodies"},"width":{"type":"integer","minimum":64,"maximum":1600},"height":{"type":"integer","minimum":64,"maximum":1200}}"#, need: &[], reads: true },
    Tool { name: "list_faces", about: "The faces of the model: index, kind (plane, cylinder...), center, normal, radius, area, body, and in an assembly the component.", args: r#"{"body":{"type":"integer","description":"Only the faces of this body"},"component":{"type":"string","description":"In an assembly: only those of this component, like Rotor<1>"},"kind":{"type":"string","enum":["plane","cylinder","sphere","surface"]},"radius":{"type":"number","description":"Only round faces of this radius"},"near":{"type":"array","items":{"type":"number"},"description":"[x, y, z]: nearest first"}}"#, need: &[], reads: true },
    Tool { name: "list_edges", about: "The edges of the model: index, kind (line, circle, curve), ends, middle, length, body.", args: r#"{"body":{"type":"integer"},"face":{"type":"integer","description":"Only the edges around this face"},"component":{"type":"string","description":"In an assembly: only those of this component"},"kind":{"type":"string","enum":["line","circle","curve"]}}"#, need: &[], reads: true },
    Tool { name: "get_feature", about: "All parameters of a feature, as they can be given to edit_feature. For a sketch: its points, entities and relations with their numbers.", args: FEATURE, need: &["name"], reads: true },
    Tool { name: "list_dimensions", about: "All dimensions of the part, like D1@Sketch1, with their values.", args: NONE, need: &[], reads: true },
    Tool { name: "measure", about: "Measure the model. a alone: a face or edge (kind, area or length, center, normal, diameter and axis of round ones). a and b: also the smallest distance between them, the normal distance of parallel flat faces or straight edges, the angle between them, the distance between the axes of parallel round faces, and between centers or points with dX, dY, dZ. Each is {\"face\": [x, y, z] on it, or index}, {\"edge\": ...} or {\"point\": [x, y, z]}.", args: r#"{"a":{"type":"object","description":"{\"face\": [x, y, z] or index}, {\"edge\": ...} or {\"point\": [x, y, z]}"},"b":{"type":"object","description":"The same, to measure between them"}}"#, need: &["a"], reads: true },
    Tool { name: "mass_properties", about: "Volume, area, center of mass, bounding box and, if materials are set, mass.", args: NONE, need: &[], reads: true },
    Tool { name: "simulate", about: "Simulation: a study of the open part or assembly by finite elements, made and run. static gives stress, displacement and factor of safety; frequency the speeds it rings at; buckling how many times the loads it takes before it gives way; thermal settled temperatures; drop a fall on a hard floor; airflow how hard air or water pushes (drag); topology the same part with less material. In an assembly its bodies are bonded, in contact or free (touching), and bolts can hold them. The parts need materials (set_appearance), except for airflow. Answers with the result in words, or that it is still running: then ask simulation_results.", args: crate::sim::ai::ARGS, need: &[], reads: false },
    Tool { name: "simulation_results", about: "What the study run last found: in words, the places of highest stress, frequencies or load factors. Waits a little while it is still running.", args: NONE, need: &[], reads: true },
    Tool { name: "cam", about: "CAM (experimental): how the open part is cut on a CNC mill or lathe. Makes or changes the machine, tools, setups and operations, as one step to undo, then makes the toolpaths and tries them out on the stock: minutes, problems (cutting into the part, rapids through material, a holder that touches), and how much is left standing. Read the skill mendy-cam first.", args: crate::cam::ai::ARGS, need: &[], reads: false },
    Tool { name: "cam_results", about: "The setups, operations and tools of the CAM, and how the last toolpaths went. Waits a little while they are being made.", args: NONE, need: &[], reads: true },
    Tool { name: "cam_program", about: "The G-code of a setup, its beginning and end to be read, and written to a file with save. Refused while anything must be mended.", args: crate::cam::ai::PROGRAM, need: &[], reads: false },
    Tool { name: "check_interference", about: "Bodies or components that overlap. Overlaps of Toolbox fasteners (screws in tapped holes) are listed apart, under fasteners.", args: NONE, need: &[], reads: true },
    Tool { name: "new_document", about: "Start a new part or assembly. Fails if there are unsaved changes, unless told to discard them.", args: r#"{"kind":{"type":"string","enum":["part","assembly"]},"discard_changes":{"type":"boolean"}}"#, need: &["kind"], reads: false },
    Tool { name: "open_document", about: "Open a .mcpart part, .mcasm assembly or .mcdrw drawing (or one of an older version: .mendy, .mendyasm, .mendydrw); or import a .step, .stp, .brep, .stl, .obj, .3mf or .dxf file as a new part; or a kind of file that an installed plugin opens.", args: r#"{"path":{"type":"string","description":"Absolute path"},"discard_changes":{"type":"boolean"}}"#, need: &["path"], reads: false },
    Tool { name: "convert_mesh", about: "Convert Mesh: the imported STL, OBJ or 3MF bodies of the part made of planes, cylinders, cones, spheres and tori found in their triangles, so holes are round and faces can be picked by radius. A body that is open or not one solid stays triangles.", args: r#"{"tolerance":{"type":"number","description":"mm the triangles may be from the surfaces found; 0.05 if left out, more for a coarse mesh"}}"#, need: &[], reads: false },
    Tool { name: "save_document", about: "Save what is in front. A new document needs a path: .mcpart, .mcasm or .mcdrw.", args: r#"{"path":{"type":"string","description":"Absolute path"},"overwrite":{"type":"boolean","description":"Replace another file that has this name"}}"#, need: &[], reads: false },
    Tool { name: "export", about: "Write a .step, .stl, .obj, .3mf (3D printing), .ifc (Revit, BIM) or .glb (web pages; with colors and appearances, without what is hidden) file of the model, a .pdf or .dxf of the drawing in front, or, of a part in sheet metal, a .dxf of its flat pattern.", args: r#"{"path":{"type":"string","description":"Absolute path"},"overwrite":{"type":"boolean"}}"#, need: &["path"], reads: false },
    Tool { name: "create_sketch", about: "Draw a sketch. Entities are given in the axes of its plane. In an assembly it is a layout that components can be mated to (add_mate), on a plane, a face or {\"component\": \"Base<1>\", \"plane\": \"top\"}. Ends that meet are joined. Rectangles, circles and slots get driving dimensions. Closed contours can be extruded; a contour inside another is a hole. A line with construction: true is a centerline, for revolving. Text (type text: letters, lettering, engrave, emboss) makes closed letter outlines: extrude them, cut them in, or Wrap them onto a cylinder (feature:Wrap).", args: r#"{"plane":{"description":"\"front\", \"top\", \"right\", {\"face\": [x, y, z] on it, or index} or {\"feature\": \"Plane1\"}"},"entities":{"type":"array","items":{"type":"object","properties":{"type":{"type":"string","enum":["line","polyline","rectangle","circle","arc","polygon","slot","spline","point","text"]},"text":{"type":"string","description":"text: the letters; at is where the line of text starts (its lower left, or its middle with align center)"},"font":{"type":"string","description":"text: a font of the computer (Default if left out)"},"align":{"type":"string","enum":["left","center","right"]},"angle_deg":{"type":"number","description":"text: turned by this"},"mirrored":{"type":"boolean"},"along":{"type":"integer","description":"text: follow the line, arc or circle made by this item of entities (its number from 0), starting at its start or at the top of a circle"},"from":{"type":"array","items":{"type":"number"},"description":"line, slot: [x, y]"},"to":{"type":"array","items":{"type":"number"}},"points":{"type":"array","items":{"type":"array","items":{"type":"number"}},"description":"polyline, spline"},"closed":{"type":"boolean"},"corner":{"type":"array","items":{"type":"number"},"description":"rectangle: lower left corner, or else center"},"center":{"type":"array","items":{"type":"number"}},"width":{"type":"number","description":"rectangle, slot"},"height":{"type":"number","description":"rectangle; text: height of the capitals, mm"},"diameter":{"type":"number","description":"circle; polygon: across its corners"},"sides":{"type":"integer","minimum":3,"maximum":100},"start":{"type":"array","items":{"type":"number"},"description":"arc, which runs counterclockwise to its end"},"end":{"type":"array","items":{"type":"number"}},"at":{"type":"array","items":{"type":"number"},"description":"point, text"},"construction":{"type":"boolean"}},"required":["type"]}}}"#, need: &["plane", "entities"], reads: false },
    Tool { name: "add_relations", about: "Add relations and dimensions to a sketch. Points and entities are the numbers create_sketch returned in drawn (points, entities), or get_feature's; they may be written p3 (point 3), e2 (entity 2) and origin. Lengths in mm, angles in degrees.", args: r#"{"sketch":{"type":"string"},"relations":{"type":"array","items":{"type":"object"},"description":"Any of {\"Coincident\":[point,point]}, {\"Horizontal\":line}, {\"Vertical\":line}, {\"HorizontalPoints\":[p,p]}, {\"VerticalPoints\":[p,p]}, {\"Parallel\":[line,line]}, {\"Perpendicular\":[line,line]}, {\"Collinear\":[line,line]}, {\"Equal\":[entity,entity]}, {\"Tangent\":[entity,entity]}, {\"Concentric\":[entity,entity]}, {\"Midpoint\":[point,line]}, {\"PointOnLine\":[point,line]}, {\"PointOnCircle\":[point,circle]}, {\"Symmetric\":[point,point,line]}, {\"Distance\":{\"a\":point,\"b\":point,\"value\":mm,\"orient\":\"Aligned\"|\"Horizontal\"|\"Vertical\"}}, {\"PointLineDistance\":{\"p\":point,\"line\":line,\"value\":mm}}, {\"Diameter\":{\"e\":circle,\"value\":mm}}, {\"Radius\":{\"e\":arc,\"value\":mm}}, {\"Angle\":{\"l1\":line,\"l2\":line,\"value\":degrees}}"}}"#, need: &["sketch", "relations"], reads: false },
    Tool { name: "check_sketch", about: "What keeps a sketch from being clean, closed contours: gaps, open ends, small, overlapping and crossing entities. Use it when an extrusion fails.", args: r#"{"sketch":{"type":"string"},"tolerance":{"type":"number","description":"Gaps smaller than this, in mm (0.5)"}}"#, need: &["sketch"], reads: true },
    Tool { name: "repair_sketch", about: "Close the gaps and remove the small and overlapping entities that check_sketch finds. Returns what is left.", args: r#"{"sketch":{"type":"string"},"tolerance":{"type":"number"}}"#, need: &["sketch"], reads: false },
    Tool { name: "extrude", about: "Extrude a sketch to a boss, or cut with it.", args: r#"{"sketch":{"type":"string"},"depth":{"type":"number"},"cut":{"type":"boolean"},"end":{"type":"string","enum":["blind","through_all","mid_plane","up_to_surface","offset_from_surface"]},"to":{"description":"The surface to end at, for up_to_surface and offset_from_surface: \"front\", \"top\", \"right\", {\"feature\":name of a plane} or {\"face\":[x,y,z]} (flat, cylindrical or spherical)"},"offset":{"type":"number","description":"offset_from_surface: end this far short of it"},"reverse_offset":{"type":"boolean","description":"End beyond it instead"},"translate_surface":{"type":"boolean","description":"Move the surface along the extrusion instead of offsetting it"},"reverse":{"type":"boolean"},"depth2":{"type":"number","description":"Also in the other direction"},"draft_deg":{"type":"number"},"thin":{"type":"number","description":"Wall thickness: a wall along the sketch instead of a solid"},"start_offset":{"type":"number","description":"Start this far from the sketch plane, along its normal"},"merge":{"type":"boolean","description":"false: a body of its own"}}"#, need: &["sketch"], reads: false },
    Tool { name: "box", about: "A block with its sides along the axes, without drawing a sketch (a sketch and an extrusion are made for it, and stay editable). With cut: true it cuts the block away. Numbers may be expressions of global variables, which the block then follows.", args: r#"{"center":{"type":"array","items":{"type":"number"},"description":"[x, y, z] of its middle"},"corner":{"type":"array","items":{"type":"number"},"description":"Or [x, y, z] of its lowest corner"},"size":{"type":"array","items":{"type":"number"},"description":"[along x, along y, along z]"},"cut":{"type":"boolean"},"merge":{"type":"boolean","description":"false: a body of its own"}}"#, need: &["size"], reads: false },
    Tool { name: "cylinder", about: "A cylinder (a boss, or with cut: true a round cut) standing on base along an axis, without drawing a sketch (a sketch and an extrusion are made, and stay editable). Numbers may be expressions of global variables.", args: r#"{"base":{"type":"array","items":{"type":"number"},"description":"[x, y, z]: the center of its bottom"},"axis":{"type":"string","enum":["x","y","z"],"description":"It stands along this (+), z if left out"},"diameter":{"type":"number"},"height":{"type":"number"},"cut":{"type":"boolean"},"merge":{"type":"boolean"}}"#, need: &["diameter", "height"], reads: false },
    Tool { name: "revolve", about: "Turn a sketch around its centerline (a construction line of that sketch).", args: r#"{"sketch":{"type":"string"},"angle_deg":{"type":"number"},"cut":{"type":"boolean"},"reverse":{"type":"boolean"},"merge":{"type":"boolean"},"angle2_deg":{"type":"number","description":"Direction 2: an angle the other way too"},"thin":{"type":"number","description":"Wall thickness: a wall along the sketch, which may be open"},"axis_line":{"type":"integer","description":"A line of the sketch to turn around, instead of its first centerline: its entity number from create_sketch (drawn[].entities, counted from 0)"}}"#, need: &["sketch"], reads: false },
    Tool { name: "fillet", about: "Round edges, or all edges of faces.", args: r#"{"edges":{"type":"array","items":{"description":"A point on the edge, [x, y, z] (it snaps to the nearest edge; a corner is refused), or an index from list_edges"}},"faces":{"type":"array","items":{"description":"A point on the face, [x, y, z] (it snaps to the nearest face), or an index from list_faces"}},"radius":{"type":"number"},"radii":{"type":"array","items":{"type":"number"},"description":"Multiple radius: one for each of edges, in order"},"end_radius":{"type":"number","description":"Variable size: the radius at the end of each edge (radius at its start)"}}"#, need: &["radius"], reads: false },
    Tool { name: "chamfer", about: "Bevel edges, or all edges of faces.", args: r#"{"edges":{"type":"array","items":{"description":"A point on the edge, [x, y, z] (it snaps to the nearest edge; a corner is refused), or an index from list_edges"}},"faces":{"type":"array","items":{"description":"A point on the face, [x, y, z] (it snaps to the nearest face), or an index from list_faces"}},"distance":{"type":"number"},"type":{"type":"string","enum":["distance","angle_distance","distance_distance"]},"angle_deg":{"type":"number","description":"angle_distance (45 if left out)"},"distance2":{"type":"number","description":"distance_distance"},"flip":{"type":"boolean","description":"Measure the distance on the other face"}}"#, need: &["distance"], reads: false },
    Tool { name: "shell", about: "Hollow the body out, leaving the given faces open.", args: r#"{"thickness":{"type":"number"},"faces":{"type":"array","items":{"description":"A point on the face, [x, y, z] (it snaps to the nearest face), or an index from list_faces"}},"outward":{"type":"boolean"}}"#, need: &["thickness"], reads: false },
    Tool { name: "hole", about: "Holes drilled into a flat face: at position(s) [x, y, z] on the face, or at the points of a sketch on it (entities of type point).", args: r#"{"position":{"type":"array","items":{"type":"number"},"description":"[x, y, z] on the face where the hole starts"},"positions":{"type":"array","items":{"type":"array","items":{"type":"number"}},"description":"Several, on one face"},"sketch":{"type":"string"},"kind":{"type":"string","enum":["simple","counterbore","countersink"]},"diameter":{"type":"number"},"depth":{"type":"number","description":"Left out: through all"},"head_diameter":{"type":"number"},"head_depth":{"type":"number"},"head_angle_deg":{"type":"number"},"size":{"type":"string","description":"Screw size, ISO (M2 to M20) or ANSI Inch (#2 to #10, 1/4 to 1): sizes the hole as the Hole Wizard does, instead of diameter"},"tapped":{"type":"boolean","description":"With size: a tap drill hole, threaded (the drawing's callout says M6 - 6H)"},"thread_depth":{"type":"number","description":"Tapped blind holes: how deep the thread goes; left out, twice the size"},"clearance":{"type":"number","description":"3D printing: added to the diameter, like 0.2"},"teardrop":{"type":"string","enum":["pointed","flat"],"description":"3D printing: a roof without support over a hole that lies as it is printed"},"up":{"type":"string","enum":["+X","-X","+Y","-Y","+Z","-Z"],"description":"With teardrop: away from the print bed; left out, +Y"},"insert":{"type":"boolean","description":"With size M2 to M8: a blind hole for a brass heat-set insert"}}"#, need: &[], reads: false },
    Tool { name: "linear_pattern", about: "Repeat features in a direction.", args: r#"{"features":{"type":"array","items":{"type":"string"}},"direction":{"description":"\"x\", \"y\", \"z\" or {\"edge\": [x, y, z] on it, or index}"},"spacing":{"type":"number"},"count":{"type":"integer","description":"Including the original"},"reverse":{"type":"boolean"},"direction2":{},"spacing2":{"type":"number"},"count2":{"type":"integer"},"skip":{"type":"array","items":{"type":"array","items":{"type":"integer"}},"description":"Instances to leave out, [column, row] from 1"}}"#, need: &["features", "direction", "spacing", "count"], reads: false },
    Tool { name: "circular_pattern", about: "Repeat features around an axis.", args: r#"{"features":{"type":"array","items":{"type":"string"}},"axis":{"description":"\"x\", \"y\", \"z\" (through the origin), {\"edge\": [x, y, z] on it, or index} or {\"face\": a point on a cylinder, or its index}"},"count":{"type":"integer"},"angle_deg":{"type":"number","description":"Total angle, 360 if left out"},"skip":{"type":"array","items":{"type":"integer"},"description":"Instances to leave out, numbered from 1 (the original)"}}"#, need: &["features", "axis", "count"], reads: false },
    Tool { name: "mirror", about: "Mirror features on a plane; without features, the whole body.", args: r#"{"features":{"type":"array","items":{"type":"string"}},"plane":{"description":"As in create_sketch"}}"#, need: &["plane"], reads: false },
    Tool { name: "reference_plane", about: "A plane at a distance from another plane or face.", args: r#"{"base":{"description":"As the plane in create_sketch"},"offset":{"type":"number"},"flip":{"type":"boolean"}}"#, need: &["base", "offset"], reads: false },
    Tool { name: "add_feature", about: "Any other feature, by its parameters as get_feature shows them for one of its kind: sweep, loft, helix, split, thread, wrap, combine, sheet metal (SheetBase, EdgeFlange, SketchedBend, Jog, Form, LoftedBend, SweptFlange, MiterFlange, ClosedCorner, SheetGusset, ConvertSheet, FlatPattern), Dome, TabSlot, Thicken, Flex, Deform, and surfaces: {\"Surf\":{\"op\":...}} with op Revolve, Sweep, Loft, Boundary, Fill, Planar, Offset, Ruled, Knit, Extend, Trim, Untrim, MidSurface, ReplaceFace, CutWith, ThickenCut or Freeform (bumps: [[along %, across %, height, radius]]; at: [[x,y,z] or null], one for each bump, a point on the face used instead of its percents), and what it refers to in sketches, sketches2 (path, second direction), edges, faces, bodies, tools, plane; value, flip, option, mode, merge. A Form with shape Own takes the path of a .mendy part. Flex: {\"kind\":\"Twisting\",\"angle_deg\":90,\"hold\":\"First\"}... For example {\"Loft\":{\"sketches\":[\"Nose\",\"Mid\",\"Tail\"],\"cut\":false,\"ruled\":false,\"more\":{\"guides\":[\"Side line\"],\"start\":{\"kind\":\"NormalToProfile\",\"length\":1}}}}. Other features are given by their id.", args: r#"{"kind":{"type":"object"}}"#, need: &["kind"], reads: false },
    Tool { name: "edit_feature", about: "Change parameters of a feature: what is given replaces what get_feature shows, the rest stays.", args: r#"{"name":{"type":"string"},"changes":{"type":"object","description":"For example {\"Extrude\":{\"params\":{\"depth\":25}}}"}}"#, need: &["name", "changes"], reads: false },
    Tool { name: "list_equations", about: "The equations of the part (its Equations table): global variables with their expressions and values, the dimensions driven by an equation, and the equations that suppress features, with any errors.", args: NONE, need: &[], reads: true },
    Tool { name: "set_equations", about: "Add, change or remove global variables, and drive dimensions by equations, so the user can change the design from the Equations table. An expression uses numbers, + - * / ^, functions (sin, cos, sqrt, abs, min, max, round, iif...), other variables and dimensions in double quotes, like \"width\" / 2 or \"D1@Sketch1\" + 5. Lengths in mm, angles in degrees. Give dimensions of features too: D2@Boss-Extrude1.", args: r#"{"globals":{"type":"array","items":{"type":"object","properties":{"name":{"type":"string"},"value":{"type":"string","description":"Expression or number"},"text":{"type":"boolean","description":"A text variable (for text in sketches): value is a template"},"comment":{"type":"string"}},"required":["name","value"]}},"remove":{"type":"array","items":{"type":"string"},"description":"Global variables to delete"},"dimensions":{"type":"array","items":{"type":"object","properties":{"name":{"type":"string","description":"Like D1@Sketch1"},"equation":{"type":"string","description":"Like \"width\" / 2; empty: the dimension is no longer driven"}},"required":["name","equation"]}}}"#, need: &[], reads: false },
    Tool { name: "list_configurations", about: "The configurations of the part (ConfigurationManager) and its Design Table: which one is shown, what is configured (columns like D1@Boss-Extrude1, $STATE@Cut-Extrude1, a global variable, $MATERIAL) and the value of each in every configuration; and the custom properties (File > Properties).", args: NONE, need: &[], reads: true },
    Tool { name: "set_configurations", about: "Make versions of the part (configurations, as in SolidWorks) and custom properties. In order: add configurations (copies of the shown one), configure columns (what differs between them), set values per configuration, set custom properties, delete, then show one. Not configured: the same in all. Values are numbers or expressions (\"2*W\", \"1 in\"); suppression is S or U. A dimension driven by an equation is not configured: configure its global variable.", args: r#"{"add":{"type":"array","items":{"type":"string"},"description":"New configuration names"},"configure":{"type":"array","items":{"type":"string"},"description":"Columns: D1@Boss-Extrude1, $STATE@Fillet1, a global variable's name, or $MATERIAL"},"unconfigure":{"type":"array","items":{"type":"string"},"description":"Columns to make the same in all again"},"values":{"type":"object","description":"{\"Long\": {\"D1@Boss-Extrude1\": \"80\", \"$STATE@Fillet1\": \"S\"}}"},"configuration_properties":{"type":"object","description":"{\"Long\": {\"description\": \"...\", \"part_number\": \"...\"}}: for the Bill of Materials"},"properties":{"type":"object","description":"Custom properties {\"Description\": \"...\", \"PartNo\": \"...\", \"Vendor\": \"...\"}; \"\" removes one"},"delete":{"type":"array","items":{"type":"string"}},"show":{"type":"string","description":"The configuration to show (make active)"}}"#, need: &[], reads: false },
    Tool { name: "set_dimension", about: "Change a dimension.", args: r#"{"name":{"type":"string","description":"Like D1@Sketch1"},"value":{"type":"number"}}"#, need: &["name", "value"], reads: false },
    Tool { name: "rename_feature", about: "Give a feature another name.", args: r#"{"name":{"type":"string"},"new_name":{"type":"string"}}"#, need: &["name", "new_name"], reads: false },
    Tool { name: "suppress_feature", about: "Leave a feature out of the model, or put it back.", args: r#"{"name":{"type":"string"},"suppressed":{"type":"boolean"}}"#, need: &["name", "suppressed"], reads: false },
    Tool { name: "show_feature", about: "Hide or show a sketch, a reference plane or axis, or a curve in the graphics area (hide reference geometry when the model is done).", args: r#"{"name":{"type":"string"},"visible":{"type":"boolean"}}"#, need: &["name", "visible"], reads: false },
    Tool { name: "delete_feature", about: "Delete a feature, its sketch, and what depends on them.", args: FEATURE, need: &["name"], reads: false },
    Tool { name: "undo", about: "Take back the last change.", args: NONE, need: &[], reads: false },
    Tool { name: "redo", about: "Do again what was taken back.", args: NONE, need: &[], reads: false },
    Tool { name: "set_appearance", about: "How the part looks: its material (for its mass) or color; an appearance from the library, for the whole part, or only for faces, a feature or a body; and the scene around it. Appearances: polished steel, brushed aluminum, chrome, polished brass, gold, matte rubber, clear glass, oak, carbon fiber, red high gloss plastic and others; an unknown name returns the list. In an assembly: the scene, or an appearance or a color for the components given, which cover those of their parts; the same part may so have another color in each place. appearance \"none\" takes them off again.", args: r#"{"components":{"type":"array","items":{"type":"string"},"description":"Assemblies: like Pipe<1>"},"material":{"type":"string"},"color":{"type":"array","items":{"type":"number"},"description":"Red, green, blue, 0 to 1"},"appearance":{"type":"string"},"faces":{"type":"array","items":{"description":"A point on the face, [x, y, z] (it snaps to the nearest face), or an index from list_faces"}},"body":{"type":"integer"},"feature":{"type":"string","description":"Every face this feature made, as it is rebuilt"},"scene":{"type":"string"}}"#, need: &[], reads: false },
    Tool { name: "set_view", about: "Turn the user's view of the model, and fit it into the window.", args: r#"{"view":{"type":"string","enum":["isometric","trimetric","front","back","left","right","top","bottom"]}}"#, need: &["view"], reads: false },
    Tool { name: "insert_hardware", about: "Put standard hardware (ISO metric, ANSI inch, or the metric ANSI Metric, AS, BSI, DIN, GB, IS, JIS and KS: screws, bolts, nuts, washers, dowel pins, ball bearings) into the open assembly, in a hole: sized for the hole, as long as the parts it holds need, and mated. kind: socket head cap screw (ISO 4762), button head screw (ISO 7380), countersunk screw (ISO 10642), hex bolt (ISO 4014), hex screw (ISO 4017), set screw (ISO 4026), hex nut (ISO 4032), nylon lock nut (ISO 10511), plain washer (ISO 7089), large washer (ISO 7093), dowel pin (ISO 8734), deep groove ball bearing (ISO 15: 608, 6201...). Inch kinds are the same names in ASME sizes (1/4-20, #10-24; pins 1/4; bearings R8). The other standards have their own numbers (DIN 912, JIS B 1176...) and some do not have every kind.", args: r#"{"kind":{"type":"string"},"standard":{"type":"string","enum":["iso","ansi","ansi metric","as","bsi","din","gb","is","jis","ks"],"description":"ansi is inch, the rest metric; left out: ISO or ANSI, whichever fits the hole"},"hole":{"type":"array","items":{"type":"number"},"description":"[x, y, z] on the face around the hole (the side it goes in from), or on the hole's wall"},"from":{"type":"array","items":{"type":"number"},"description":"With a point on the wall: the direction it goes in from, [x, y, z] (+Z if left out)"},"size":{"type":"string","description":"Like M5 or 1/4-20, 608 or R8 for a bearing; left out: from the hole"},"length":{"type":"number","description":"mm (\"1.25 in\" for inches); left out: from the hole"},"top_washer":{"type":"string","enum":["none","plain washer","large washer"]},"bottom_washer":{"type":"string","enum":["none","plain washer","large washer"]},"nut":{"type":"string","enum":["none","hex nut","nylon lock nut"],"description":"Through holes: a nut where it comes out"}}"#, need: &["kind", "hole"], reads: false },
    Tool { name: "smart_fasteners", about: "Fill every free round hole of the assembly (or of the given components) with screws, as SolidWorks' Smart Fasteners: countersunk screws in countersinks, socket head cap screws in counterbores and blind holes, hex screws through plain holes, with washers and nuts as asked. Sized and mated.", args: r#"{"kind":{"type":"string","description":"One kind for all; left out: by the hole"},"standard":{"type":"string","enum":["iso","ansi"],"description":"Metric or inch sizes; left out: whichever fits each hole"},"components":{"type":"array","items":{"type":"string"}},"from":{"type":"array","items":{"type":"number"},"description":"The side screws go in from, [x, y, z] (+Z if left out)"},"top_washer":{"type":"string","enum":["none","plain washer","large washer"]},"bottom_washer":{"type":"string","enum":["none","plain washer","large washer"]},"nut":{"type":"string","enum":["none","hex nut","nylon lock nut"]}}"#, need: &[], reads: false },
    Tool { name: "insert_component", about: "Put a part or a subassembly into the open assembly, where and turned as given. The first one is fixed. Many copies: all their positions in one call, which is much quicker than one call each.", args: r#"{"positions":{"type":"array","items":{},"description":"One copy at each: [x, y, z], or {\"position\": [x, y, z], \"rotation_deg\": [about x, then y, then z]}"},"path":{"type":"string","description":"Absolute path of a .mcpart or .mcasm file, or of a .dxf: a plan, which is laid on the floor"},"position":{"type":"array","items":{"type":"number"}},"rotation_deg":{"type":"array","items":{"type":"number"},"description":"About x, then y, then z"},"fixed":{"type":"boolean"}}"#, need: &["path"], reads: false },
    Tool { name: "component_pattern", about: "Repeat components of the assembly: in a direction, around an axis, or as a pattern or a sketch of a part has them. The copies follow the original. Remove it with delete_component and the name of the pattern.", args: r#"{"components":{"type":"array","items":{"type":"string"},"description":"Like Bracket<1>"},"kind":{"type":"string","enum":["linear","circular","follow"]},"direction":{"description":"linear: \"x\", \"y\", \"z\", or {\"edge\": [x, y, z] on it} or {\"face\": [x, y, z] on it}, square to it"},"spacing":{"type":"number"},"axis":{"description":"circular: \"x\", \"y\", \"z\" (through the origin), {\"face\": a point on a cylinder} or {\"edge\": a point on a line or a circle}"},"angle_deg":{"type":"number","description":"circular: the angle they take in all, 360 if left out"},"count":{"type":"integer","description":"With the original"},"reverse":{"type":"boolean"},"follow":{"type":"object","description":"follow: {\"component\": \"Plate<1>\", \"feature\": \"CirPattern1\"}, a linear or circular pattern of that part, or a sketch with points"}}"#, need: &["components", "kind"], reads: false },
    Tool { name: "move_component", about: "Place a component, turn it, fix or free it, hide it or show it see-through. Mates are kept: they may move it on.", args: r#"{"component":{"type":"string","description":"Like Bracket<1>"},"position":{"type":"array","items":{"type":"number"}},"rotation_deg":{"type":"array","items":{"type":"number"},"description":"About x, then y, then z"},"fixed":{"type":"boolean"},"hidden":{"type":"boolean"},"transparent":{"type":"boolean","description":"Seen through, to show what is inside"},"flexible":{"type":"boolean","description":"Subassemblies: whether their own components can move here"},"configuration":{"type":"string","description":"The configuration of its part it uses"}}"#, need: &["component"], reads: false },
    Tool { name: "add_mate", about: "Position two components relative to each other. a and b: {\"face\": [x, y, z] on it, or index}, {\"edge\": [x, y, z] on it, or index}, {\"component\": name, \"plane\": \"front\"}, {\"component\": name, \"coordinate_system\": \"Coordinate System1\"} (coincident of two of them, or of one and an origin, brings all axes together and defines the component fully; align: false turns it over), {\"plane\": \"front\"} of the assembly, or {\"sketch\": \"Sketch1\", \"entity\": \"e0\"} (or \"point\": \"p1\") of a sketch of the assembly: the component then follows it. Without align, the nearer alignment is taken. Mechanical mates: screw (value: mm per turn), rack pinion (a: a straight edge of the rack, b: the pinion's round face; value: its pitch diameter), gear (ratio [teeth of a, teeth of b], else the sizes of the faces; the second turns ratio[0]/ratio[1] times as far; flip: the same way, as by a belt or an internal gear), hinge (a, b: the round faces; c, d: a flat face of each that touch), slot (a, c: the two sides of the slot; b: the pin), width (a, c of one, b, d of the other).", args: r#"{"kind":{"type":"string","enum":["coincident","parallel","perpendicular","tangent","concentric","lock","distance","angle","width","hinge","slot","gear","rack pinion","screw"]},"a":{"type":"object"},"b":{"type":"object"},"c":{"type":"object","description":"hinge, slot, width: the second reference of the first component"},"d":{"type":"object","description":"hinge, width: the second reference of the second component"},"value":{"type":"number","description":"distance in mm, angle in degrees; screw: mm per turn; rack pinion: pitch diameter"},"align":{"type":"boolean","description":"The normals or axes point the same way"},"flip":{"type":"boolean"},"lock_rotation":{"type":"boolean","description":"concentric: it may not turn about the axis"},"misaligned":{"type":"object","description":"concentric: holes slightly out of line with those of another concentric mate between the same two components; {\"linked\": its name (else the one most out of line), \"split\": \"symmetric\" (half each, default), \"this\" (this one exact) or \"linked\" (that one exact)}"},"ratio":{"type":"array","items":{"type":"number"},"description":"gear: teeth of the first and of the second"}}"#, need: &["kind", "a", "b"], reads: false },
    Tool { name: "delete_mate", about: "Delete a mate of the assembly.", args: FEATURE, need: &["name"], reads: false },
    Tool { name: "add_spring", about: "Add a coil spring to the motion study of the open assembly, between a face, edge or vertex of one component and one of another (or of the assembly). It is drawn between them, shorter and longer as they move; run_motion tells its length and force at each time. In an animation it does not push; in a motion analysis (motion_analysis) it does, with its stiffness and damping. A round face or edge holds it at its middle.", args: r#"{"a":{"type":"object","description":"First end: {\"face\": [x, y, z] on it, or index} or {\"edge\": ...}"},"b":{"type":"object","description":"Second end, on another component"},"diameter":{"type":"number","description":"Mean coil diameter, mm (20)"},"wire":{"type":"number","description":"Wire diameter, mm (2)"},"coils":{"type":"number","description":"Active coils (from the length if left out)"},"free_length":{"type":"number","description":"mm; as far apart as the ends are now if left out"},"stiffness":{"type":"number","description":"Spring rate, N/mm (1)"},"damping":{"type":"number","description":"N s/mm, for a motion analysis (0)"},"color":{"type":"array","items":{"type":"number"},"description":"Red, green, blue, 0 to 1 (steel if left out)"}}"#, need: &["a", "b"], reads: false },
    Tool { name: "add_motor", about: "Add a motor to the motion study of the open assembly (one is made if there is none). It turns a component about the axis, or moves it along the direction, of a face or edge of it. Profiles: constant (value: RPM or mm/s), distance (value: degrees or mm, duration), oscillating (value to either side, hz), table (points: [[seconds, degrees or mm], ...]; smooth between them unless smooth: false, then straight, at an even speed from point to point).", args: r#"{"kind":{"type":"string","enum":["rotary","linear"]},"on":{"type":"object","description":"{\"face\": [x, y, z] on it, or index} or {\"edge\": [x, y, z] on it, or index}"},"profile":{"type":"string","enum":["constant","distance","oscillating","table"]},"value":{"type":"number"},"duration":{"type":"number"},"hz":{"type":"number"},"points":{"type":"array","items":{"type":"array","items":{"type":"number"}}},"smooth":{"type":"boolean","description":"table: false for straight lines between the points"},"reverse":{"type":"boolean"},"relative_to":{"type":"string","description":"Component it moves relative to"},"start":{"type":"number"},"end":{"type":"number"}}"#, need: &["kind", "on"], reads: false },
    Tool { name: "motion_analysis", about: "Make the motion study in front (one is made if there is none) a motion analysis: components have the mass of their materials and are moved by gravity, springs and forces as well as motors, joined by their mates, and components that no mate joins stop each other. Then run_motion also returns motor torques and power, mate forces, contact force and speeds. on: false makes it a plain animation again.", args: r#"{"on":{"type":"boolean"},"gravity":{"type":"number","description":"m/s2 (9.80665; 0 for none)"},"down":{"type":"string","enum":["-x","x","-y","y","-z","z"],"description":"Where things fall to (-y)"},"contact":{"type":"boolean","description":"Components stop each other (true)"},"friction":{"type":"number","description":"0.2"},"bounce":{"type":"number","description":"0: nothing comes back from a hit, 1: all of it (0.2)"}}"#, need: &[], reads: false },
    Tool { name: "add_force", about: "Add a force or a torque on a component to the motion study in front, which becomes a motion analysis. It acts at a face or edge, along its normal, direction or axis.", args: r#"{"kind":{"type":"string","enum":["force","torque"]},"on":{"type":"object","description":"{\"face\": [x, y, z] on it, or index} or {\"edge\": ...}"},"value":{"type":"number","description":"N, or N m for a torque"},"reverse":{"type":"boolean"},"keep_direction":{"type":"boolean","description":"The direction does not turn with the component"},"start":{"type":"number","description":"Seconds"},"end":{"type":"number","description":"Seconds"}}"#, need: &["kind", "on", "value"], reads: false },
    Tool { name: "add_motion_key", about: "Place a key in the motion study: the value of a distance or angle mate, or the position of a component, at a time in seconds.", args: r#"{"time":{"type":"number"},"mate":{"type":"string"},"value":{"type":"number"},"component":{"type":"string"},"position":{"type":"array","items":{"type":"number"}},"rotation_deg":{"type":"array","items":{"type":"number"}}}"#, need: &["time"], reads: false },
    Tool { name: "run_motion", about: "Calculate the motion study in front and show the time show_at. Returns where the components are at the given times.", args: r#"{"duration":{"type":"number"},"fps":{"type":"number"},"times":{"type":"array","items":{"type":"number"}},"show_at":{"type":"number"}}"#, need: &[], reads: false },
    Tool { name: "library_items", about: "The parts that plugins bring. Without an item, the list. With search instead: the files of the user's own Design Library with these words in their name, folder or properties, to be put in with insert_component. With item (and at), that part is put in the open assembly: at a port of a component (component and port, from get_state), or at a point [x, y, z]. A valve or a tee on the middle of a pipe of a route goes into that route, which is cut for it. inputs: other values than the item's own, for one made by a command.", args: r#"{"search":{"type":"string","description":"Empty: all, up to 100"},"item":{"type":"string","description":"Its id or label"},"plugin":{"type":"string"},"at":{"description":"[x, y, z], or {component, port}"},"inputs":{"type":"object"}}"#, need: &[], reads: false },
    Tool { name: "set_ports", about: "Where other parts connect to the open part: all of its ports, each with a name, at [x, y, z], direction out of the part, and size, kind and depth if they matter. Plugins (piping, wiring) route to them, and library parts are put on them.", args: r#"{"ports":{"type":"array","items":{"type":"object","properties":{"name":{"type":"string"},"at":{"type":"array","items":{"type":"number"}},"direction":{"type":"array","items":{"type":"number"}},"size":{"type":"string"},"kind":{"type":"string"},"depth":{"type":"number"}}}}}"#, need: &["ports"], reads: false },
    Tool { name: "plugin_feature", about: "Suppress, unsuppress, rename or delete a feature a plugin made (plugin_features in get_state), with all it made. To change its values, run the plugin's own command with feature: its name.", args: r#"{"name":{"type":"string","description":"As in plugin_features"},"action":{"type":"string","enum":["suppress","unsuppress","rename","delete"]},"new_name":{"type":"string"}}"#, need: &["name", "action"], reads: false },
    Tool { name: "delete_component", about: "Remove a component, and its mates, from the assembly; or a component pattern, and what it made.", args: FEATURE, need: &["name"], reads: false },
    Tool { name: "make_drawing", about: "Make a drawing of the open part or assembly with its standard views, or go back to the one there is. Dimensions of the part are put in, in all views of the sheet in front. More sheets and views: drawing_sheet, drawing_view.", args: r#"{"dimensions":{"type":"boolean"},"paper":{"type":"string","description":"A new drawing on this paper: A4, A3, A2, A1, A0. If there is one on other paper: a new sheet of it, with the standard views"},"dimension_views":{"type":"array","items":{"type":"string"},"description":"Only these views get dimensions (names from drawing_view)"},"bill_of_materials":{"type":"boolean","description":"Assemblies: a Bill of Materials (item, part number, description, quantity) and balloons"},"balloons":{"type":"boolean","description":"false: the Bill of Materials without balloons. They are left out by themselves, and the answer says so, when the sheet has no room for all"}}"#, need: &[], reads: false },
    Tool { name: "drawing_sheet", about: "In the drawing in front: add a sheet (new: true), go to one (name), or change the one in front: paper, scale [paper, model], title block fields, language (of the words the program puts on all sheets: title block, tables, callouts); clear: true takes its views away; format: a saved sheet format (.mcfmt) for its title block, with its logo.", args: r#"{"new":{"type":"boolean"},"name":{"type":"string"},"paper":{"type":"string","enum":["A4","A3","A2","A1","A0","A (ANSI)","B (ANSI)"]},"scale":{"type":"array","items":{"type":"number"}},"language":{"type":"string","enum":["en-US","pt-BR","es-ES","de-DE","fr-FR","zh-CN","ja-JP","ru-RU","it-IT","ko-KR"]},"clear":{"type":"boolean"},"format":{"type":"string","description":"Path of a sheet format saved with File > Save Sheet Format"},"title_block":{"type":"object","description":"title, number, company, revision, drawn, checked, material, finish, notes"}}"#, need: &[], reads: false },
    Tool { name: "drawing_view", about: "Add a view to the sheet in front, its middle at at [x, y] (mm from the lower left corner of the paper). kind: front, top, right, left, back, bottom, isometric, exploded (explode: how far apart, 1 = as much again), section (parent view, through [x, y, z] of the model, cut vertical or horizontal in the parent; it is seen from the side of at; in line with its parent unless aligned: false, Break Alignment), detail (parent view, center [x, y, z], radius in model mm; twice the parent's scale unless scale). scale [paper, model]; style: hidden_removed, hidden_visible, wireframe, shaded_edges, shaded.", args: r#"{"kind":{"type":"string","enum":["front","top","right","left","back","bottom","isometric","exploded","section","detail"]},"at":{"type":"array","items":{"type":"number"}},"parent":{"type":"string"},"through":{"type":"array","items":{"type":"number"}},"cut":{"type":"string","enum":["vertical","horizontal"]},"center":{"type":"array","items":{"type":"number"}},"radius":{"type":"number"},"scale":{"type":"array","items":{"type":"number"}},"explode":{"type":"number"},"style":{"type":"string"},"label":{"type":"string"},"aligned":{"type":"boolean","description":"section: false to place it anywhere"},"right":{"type":"array","items":{"type":"number"},"description":"Model views: the model direction to the right in the view, with up, instead of kind's"},"up":{"type":"array","items":{"type":"number"}},"only":{"type":"string","description":"Assemblies: only the components of this group or route, as \"Sector 1\" or \"Route1\"; \"\" for all"},"plan":{"type":"boolean","description":"Assemblies: draw the DXF plan under it, too"},"labels":{"type":"array","items":{"type":"string","enum":["size","length","slope","flow"]},"description":"Written along each pipe of a route, and following it; flow is an arrow"},"change":{"type":"string","description":"The name of a view on the sheet in front: only, plan, labels and style of it are changed, and no view is added"}}"#, need: &[], reads: false },
    Tool { name: "drawing_group_sheets", about: "In the drawing in front: a sheet for each of these routes or groups of the assembly, for the people who put it together: an isometric view of it alone as large as the sheet takes it, the cut length on each pipe, the fittings numbered, and its own table.", args: r#"{"names":{"type":"array","items":{"type":"string"},"description":"Like Route1 or Sector 1; left out: every route"}}"#, need: &[], reads: false },
    Tool { name: "component_group", about: "Give components of the assembly a named group (a network, as \"Sector 1\" or \"Drain\"), or show, hide, isolate or color a group. A drawing view can show one group (drawing_view only), and drawing_group_sheets makes a sheet for each.", args: r#"{"name":{"type":"string"},"components":{"type":"array","items":{"type":"string"},"description":"These are put in it; the names of routes (Route1) take all that they made"},"remove":{"type":"boolean","description":"Take the components out of their group instead"},"hidden":{"type":"boolean"},"isolate":{"type":"boolean","description":"Show only this group; false: show all as before"},"color":{"type":"array","items":{"type":"number"},"description":"[r, g, b], 0 to 1, for all in it"}}"#, need: &[], reads: false },
    Tool { name: "drawing_note", about: "A note on the sheet in front, at [x, y] mm from its lower left corner; size: letter height in mm.", args: r#"{"text":{"type":"string"},"at":{"type":"array","items":{"type":"number"}},"size":{"type":"number"}}"#, need: &["text", "at"], reads: false },
    Tool { name: "drawing_table", about: "A table of any rows on the sheet in front, its upper left corner at [x, y] mm from the sheet's lower left corner; the first row is its head. For a Bill of Materials of the model see make_drawing. max_rows: a longer table goes on in further columns to its right; max_rows without rows splits the Bill of Materials of the sheet in front, to where there is room.", args: r#"{"max_rows":{"type":"integer"},"rows":{"type":"array","items":{"type":"array","items":{}}},"at":{"type":"array","items":{"type":"number"}},"size":{"type":"number","description":"Letter height in mm"}}"#, need: &[], reads: false },
    Tool { name: "drawing_line", about: "A line through points [x, y] of the sheet in front, in mm from its lower left corner: for a diagram beside the views.", args: r#"{"points":{"type":"array","items":{"type":"array","items":{"type":"number"}}},"style":{"type":"string","enum":["thin","thick","hidden","center","phantom"]},"closed":{"type":"boolean"}}"#, need: &["points"], reads: false },
    Tool { name: "back_to_model", about: "From the drawing to the part or assembly, or from a part that was opened in an assembly to that.", args: NONE, need: &[], reads: false },
];

pub fn exists(name: &str) -> bool {
    compact_own(name) || TOOLS.iter().any(|t| t.name == name) || crate::plugins::tools::find(name).is_some()
}

pub fn only_reads(name: &str) -> bool {
    matches!(name, "list_commands" | "describe_command") || TOOLS.iter().any(|t| t.name == name && t.reads)
}

pub fn list() -> Vec<Value> {
    let mut all: Vec<Value> = TOOLS
        .iter()
        .map(|t| {
            let props: Value = serde_json::from_str(t.args).unwrap_or_default();
            json!({
                "name": t.name,
                "description": t.about,
                "inputSchema": { "type": "object", "properties": props, "required": t.need },
                "annotations": { "readOnlyHint": t.reads, "destructiveHint": matches!(t.name, "new_document" | "open_document" | "save_document" | "export" | "delete_feature" | "delete_component" | "delete_mate"), "openWorldHint": false },
            })
        })
        .collect();
    // The commands of the plugins the user allowed for the AI.
    all.extend(crate::plugins::tools::list());
    all
}

// ---------------------------------------------------------------------
// The compact way, after SolidCraft's MCP server (MIT, Copyright (c) 2026
// SolidCraft contributors): a few tools are offered whole; every other tool
// is a command, found with list_commands, described with describe_command
// when needed, and run with execute or batch. Every request carries the
// tools offered, so this costs a fraction of the tokens.
// ---------------------------------------------------------------------

/// Tools offered whole in the compact way.
pub const COMPACT: &[&str] = &["skill", "get_state", "render_view", "mass_properties", "measure", "undo", "list_faces", "list_edges"];

/// The modeling reference, which `guide` answered alone before there were
/// skills. Its worked example is built by a test.
pub fn guide() -> &'static str {
    super::skills::modeling_reference()
}

/// The tools of the compact way.
pub fn compact_list() -> Vec<Value> {
    let mut v: Vec<Value> = list().into_iter().filter(|t| t["name"].as_str().is_some_and(|n| COMPACT.contains(&n))).collect();
    let step = json!({"type": "object", "properties": {"command": {"type": "string"}, "params": {"type": "object"}}, "required": ["command"]});
    v.push(json!({"name": "list_commands", "description": "All other commands of Mendy CAD, one line each: name and what it does. Read it once per chat; use describe_command for the arguments of those you use.", "inputSchema": {"type": "object", "properties": {"filter": {"type": "string", "description": "Only commands with this word in name or description"}}}, "annotations": {"readOnlyHint": true}}));
    v.push(json!({"name": "describe_command", "description": "The arguments of commands (JSON schema), and what they do.", "inputSchema": {"type": "object", "properties": {"commands": {"type": "array", "items": {"type": "string"}}}, "required": ["commands"]}, "annotations": {"readOnlyHint": true}}));
    v.push(json!({"name": "execute", "description": "Run one command with its params.", "inputSchema": {"type": "object", "properties": {"command": {"type": "string"}, "params": {"type": "object"}}, "required": ["command"]}}));
    v.push(json!({"name": "batch", "description": "Run several commands in order, stopping at the first error; then the steps already done are undone (unless rollback: false). The usual way to build: sketch, extrude, fillet... in one call. Give `expect` {volume_mm3, tol} with the volume you worked out: the result is measured and a mismatch is an error, so no separate check is needed.", "inputSchema": {"type": "object", "properties": {"commands": {"type": "array", "items": step}, "rollback": {"type": "boolean"}, "expect": {"type": "object", "properties": {"volume_mm3": {"type": "number"}, "tol": {"type": "number", "description": "Allowed difference, mm³ (default 0.5 %)"}}}}, "required": ["commands"]}}));
    v
}

/// Is it one of the compact way's own tools?
pub fn compact_own(name: &str) -> bool {
    matches!(name, "list_commands" | "describe_command" | "execute" | "batch")
}

fn list_commands(a: Args) -> Value {
    let want = a["filter"].as_str().unwrap_or_default().to_lowercase();
    // Engrave finds engraving too: words longer than four letters are
    // looked for without their last letters (e, s, ing...).
    let stems: Vec<String> = want.split_whitespace().map(|w| if w.len() > 4 { w.trim_end_matches("ing").trim_end_matches(['e', 's']).to_string() } else { w.to_string() }).collect();
    let hit = |name: &str, about: &str| want.is_empty() || stems.iter().any(|w| name.to_lowercase().contains(w.as_str()) || about.to_lowercase().contains(w.as_str()));
    let mut lines: Vec<String> = TOOLS
        .iter()
        .filter(|t| !COMPACT.contains(&t.name))
        .filter(|t| hit(t.name, t.about))
        .map(|t| format!("{}: {}", t.name, t.about.split(". ").next().unwrap_or(t.about)))
        .collect();
    // The plugins' commands.
    lines.extend(crate::plugins::tools::lines(|n, a| hit(n, a)));
    // The features made with add_feature: all their names, or with a filter
    // those it finds, with what they do.
    let cat = catalog();
    if want.is_empty() {
        lines.push(format!("Features made with add_feature (describe_command \"feature:Name\" gives their parameters): {}.", cat.iter().map(|f| f.0.as_str()).collect::<Vec<_>>().join(", ")));
    } else {
        lines.extend(cat.iter().filter(|f| hit(&f.0, f.1)).map(|f| format!("feature:{}: {} (add_feature)", f.0, f.1)));
    }
    if lines.is_empty() {
        lines.push("Nothing has that word. Call list_commands without a filter to see all.".into());
    }
    text(lines.join("\n"))
}

/// The kinds of features beyond the plain ones.
pub fn extra_kinds() -> Vec<mendy_document::extra::ExtraKind> {
    use mendy_document::extra::{ExtraKind as K, SurfOp};
    let mut all = vec![K::Combine, K::DeleteBody, K::Scale, K::Rib, K::Thread, K::SketchPattern, K::CurvePattern, K::Axis, K::PlaneAngle, K::PlaneMid, K::PlaneNormal, K::Curve, K::TaperHelix, K::FillPattern, K::Wrap, K::Indent, K::Thicken, K::SheetBase, K::EdgeFlange, K::SketchedBend, K::MiterFlange, K::Jog, K::Form, K::LoftedBend, K::FlatPattern, K::Flex, K::Deform, K::SurfaceExtrude, K::DeleteFace, K::Draft, K::SplitLine, K::RefPoint, K::ConnectPoint, K::PlaneThrough, K::CoordSys, K::Member, K::TrimExtend, K::Gusset, K::EndCap, K::Sketch3d, K::MountingBoss, K::SnapHook, K::Vent, K::LipGroove, K::MoveFace, K::ProjectedCurve, K::Dome, K::TabSlot, K::SweptFlange, K::ClosedCorner, K::SheetGusset, K::Unfold, K::Fold, K::ConvertSheet];
    all.extend(SurfOp::ALL.map(K::Surf));
    all
}

/// The features add_feature makes beyond the commands: name, what it does,
/// and one of them as it is given.
fn catalog() -> Vec<(String, &'static str, FeatureKind)> {
    use mendy_document::extra::{ExtraKind as K, SurfOp};
    let none = FeatureId(0);
    let mut v: Vec<(String, &'static str, FeatureKind)> = vec![
        ("Sweep".into(), "A profile sketch moved along a path sketch (pipes, springs with a helix); cut: true removes.", FeatureKind::Sweep { profile: none, path: none, cut: false, more: Default::default() }),
        ("Loft".into(), "A solid through two or more profile sketches, in order; cut: true removes. A first or last profile may be a sketch of one point (a tip). more: {\"guides\": [sketch names: curves the surface follows between the profiles, each touching every profile], \"centerline\": a sketch name, \"start\"/\"end\": {\"kind\": \"None\"|\"NormalToProfile\"|\"DirectionVector\" (with along: an axis)|\"TangencyToFace\" (on from the faces of the body below), \"length\": 1, \"draft_deg\": 0}, \"closed\": true goes round from the last profile to the first (3 or more)}. NormalToProfile leaves the profile square to its plane; at a point profile it rounds the tip like a dome. \"thin\": {\"thickness\": 1, \"cap_ends\": true, \"outward\": false} makes a wall instead of a solid (use it where shell fails on a free-form loft).", FeatureKind::Loft { sketches: vec![], cut: false, ruled: false, more: Default::default() }),
        ("Helix".into(), "A helix curve on a circle sketch, for springs and threads (then Sweep).", FeatureKind::Helix { sketch: none, pitch: 5.0, revolutions: 5.0, start_deg: 0.0, reverse: false, clockwise: false }),
    ];
    let about = |k: K| -> &'static str {
        match k {
            K::Combine => "Add, subtract or keep the common part of bodies.",
            K::DeleteBody => "Delete bodies, or keep only them.",
            K::Scale => "Make bodies larger or smaller: by one factor, or with each: [x, y, z] by one for each way (a smaller gear that keeps its width).",
            K::Rib => "A wall from an open sketch line to the body.",
            K::Thread => "Cut a screw thread starting at a circular edge (bolts, screws, nuts). how.clearance (3D printing, like 0.4): the thread of a shaft is so much thinner, of a hole so much wider.",
            K::SketchPattern => "Copies of features at the points of a sketch.",
            K::CurvePattern => "Copies of features spaced along a sketch curve.",
            K::TablePattern => "Copies of features or bodies at X Y points (points: [[x, y], ...]) in a coordinate system, or the part origin.",
            K::VariablePattern => "Copies of features, each with its own values of the seed's dimensions (dims, rows).",
            K::Cavity => "A mold: design bodies grown by scale_pct for shrinkage, taken out of the mold body (target); the design bodies stay.",
            K::CurveRefs => "A smooth curve through points: sketch points, vertices, reference points.",
            K::Composite => "One curve from sketches, curves and edges that join end to end, to sweep along.",
            K::BoundaryBoss => "Material through the profiles of direction 1 (one), following the curves of direction 2 (two).",
            K::BoundaryCut => "A cut through the profiles of direction 1 (one), following the curves of direction 2 (two).",
            K::InsertPart => "The bodies of another part, linked to its file.",
            K::MirrorPart => "A new part, the mirror of this one about a plane, linked to it.",
            K::WeldBead => "Fillet welds of leg size along inside corners where flat faces1 meet faces2 (on one body or touching bodies).",
            K::Hem => "Sheet metal: straight edges folded back on the sheet; open: false (closed) or true with gap; length of the hem.",
            K::Intersect => "Bodies, surfaces (picks) and planes divide space into regions; exclude lists region numbers to drop; merge joins the rest.",
            K::Axis => "An axis through a cylinder, an edge, or where two planes cross.",
            K::PlaneAngle => "A plane at an angle to another, about an axis.",
            K::PlaneMid => "A plane midway between two others.",
            K::PlaneNormal => "A plane square to the end of a curve.",
            K::Curve => "A 3D curve through XYZ points.",
            K::TaperHelix => "A tapered helix or a flat spiral.",
            K::FillPattern => "Holes or copies filling a face (perforation, vents, grilles).",
            K::Wrap => "Sketch contours or text rolled onto a cylinder face (ring, bottle, knob): raised (emboss) or sunk in (deboss: engrave, engraving). The sketch is on a plane that touches the cylinder.",
            K::Indent => "A pocket in a body shaped by another body.",
            K::Thicken => "A solid from a surface body.",
            K::SheetBase => "Sheet metal: base flange or tab from a sketch.",
            K::EdgeFlange => "Sheet metal: flanges or hems along edges.",
            K::SketchedBend => "Sheet metal: a bend along a sketch line.",
            K::MiterFlange => "Sheet metal: a profile of lines and arcs (an open sketch on a plane square to the first edge, starting at that edge) along straight edges of the sheet, mitered where the edges meet. The line is the face of the sheet it begins on. gap (between the miters), radius (null: the sheet's; an arc of the profile has its own), place MaterialInside|MaterialOutside|BendOutside, start and end (kept free where a run of edges begins and ends), relief.",
            K::Jog => "Sheet metal: two bends that offset part of the sheet.",
            K::Form => "Sheet metal: louvers (Louver, DomedLouver), dimples, beads or a forming tool part pressed in.",
            K::LoftedBend => "Sheet metal: a sheet from one outline to another.",
            K::FlatPattern => "Sheet metal: unfold the part.",
            K::Flex => "Bend, twist, taper or stretch bodies.",
            K::Deform => "Deform: kind \"Point\" pushes bodies at point (e.g. {\"At\": [x,y,z]} on a face; face: a point on that face for the normal) by distance along dir (none = square to the face; reverse), smoothly within radius; kind \"CurveToCurve\" carries each sketch or curve of from onto the one of to in the same place, the bodies following within radius. stiffness Minimum (pointed) | Medium | Maximum (round). bodies: none = all.",
            K::SurfaceExtrude => "A surface extruded from a sketch.",
            K::DeleteFace => "Delete faces, and patch the hole or leave a surface.",
            K::Surf(_) => "A surface feature.",
            K::Stock | K::Imported => "",
            K::Draft => "Draft: taper faces by angle_deg about the neutral plane (\"front\", a plane's name, or {\"face\": [x,y,z]}), for molding; faces are points on them.",
            K::SplitLine => "Split Line: divide faces where a sketch, projected along its normal, crosses them (faces: points; none = all it crosses).",
            K::RefPoint => "A reference point: at {\"At\": [x,y,z]}, \"Origin\", or {\"Feature\": id}; plus offset [x,y,z].",
            K::ConnectPoint => "Connection Point: where something else connects to the part (pipes, wires, library parts), as a port that follows the model; use it rather than set_ports. at {\"Edge\": [x,y,z]} (a round edge, as the end of a nozzle or the mouth of a socket) or {\"Face\": [x,y,z]} (a socket's cylinder, or the flat face of a flange). kind pipe|socket|thread|flange|saddle. size as \"DN50\", \"d63\" or \"G 1/2\", depth how far it goes in (of a flange: its thickness, 0 as usual): left out, both are proposed from the model. flip: the other way; both: the same on the other side too. Its feature name is the name of the port.",
            K::PlaneThrough => "A plane from one to three refs: {\"Point\":{\"At\":[x,y,z]}} (or {\"Point\":{\"Sketch\":[\"Sketch1\", point]}}), {\"Edge\":[x,y,z]}, {\"Plane\":\"front\"}, {\"Line\":{\"Sketch\":[\"Sketch1\", entity]}}, {\"Round\":[x,y,z]} (a cylinder), {\"Curve\":\"Sketch1\"} (at its end). rels, one per ref: null (chosen to suit the others) or \"Parallel\", \"Perpendicular\", \"Coincident\", \"Angle\" (angle_deg), \"Distance\" (offset), \"Mid\", \"Tangent\". A line and a point on it: square to the line there. other: the other of two solutions.",
            K::Member => "Weldments: structural members along every line of the sketches (frames, racks, tables): profile {\"shape\": \"SquareTube\"|\"RectTube\"|\"Pipe\"|\"Angle\"|\"Channel\"|\"Beam\"|\"FlatBar\"|\"RoundBar\", \"size\": \"40 x 40 x 3\" (or \"IPE 100\", \"UPN 80\", \"48.3 x 3.2\"), \"standard\": left out for ISO, or AnsiInch (\"2 x 2 x 1/4\", \"C4 x 5.4\", \"W8 x 31\", \"2 SCH 40\"), As, Bsi, Cisc, Din (adds HEA/HEB), Gb, Is, Jis, Ks, each with its own sizes}, corner Miter|Butt|None. A body each. A section of one's own instead: profile {\"sketch\": a sketch with one closed outline, holes are fine, \"type\": \"T-slot\", \"size\": \"40 x 40\", \"centered\": true for the member's line through its middle, else through the sketch origin}, or {\"saved\": name} of one the user saved.",
            K::TrimExtend => "Weldments: members (bodies) cut back to a plane or flat face (boundary), or run on to it; or how.tools (bodies) to fit round. how.corner \"Miter\"|\"Butt1\"|\"Butt2\" with one body in bodies and one in how.tools joins two members at a corner, how.gap apart.",
            K::Gusset => "Weldments: a triangular plate between two flat faces that meet (faces: [point, point]), d1, d2, thickness. how.tabs {count (each side), length, height (0: the wall's thickness), clearance, through}: tabs on the gusset and slots cut for them in the bodies it stands on.",
            K::EndCap => "Weldments: a plate on the open end of a tube (face: a point on the end face), thickness, inset, inward.",
            K::MountingBoss => "Plastic parts: a screw boss on a flat face (face: a point on it, at: [x,y,z] where it stands), diameter, height, hole, hole_depth, fins (count), fin_length, fin_height, fin_thickness.",
            K::SnapHook => "Plastic parts: a snap hook beam on a flat face (face, at), angle_deg of the hook in the face, height, thickness, width, overhang, lip.",
            K::Vent => "Plastic parts: parallel slots through a wall (face, at its middle), angle_deg, width (across all), length, slot, rib, depth (0: through that wall only).",
            K::LipGroove => "Plastic parts: on the rim face of a shelled part (face: a point on the rim), a lip (lip: true) along its inner edge, or a groove (lip: false, clearance), height, width.",
            K::ProjectedCurve => "Projected Curve, as a 3D curve to sweep along: a sketch carried onto faces (points on them), to one side of it (how.reverse: the other) or to both (how.both); or two sketches on planes at an angle (how.on_sketch, how.onto): the curve that looks like each from its own plane.",
            K::MoveFace => "Move Face: faces of a solid (points on them) moved without a sketch. how \"Offset\" (distance along their normals; reverse), \"Translate\" (delta [x,y,z]; a hole or boss moves with its faces) or \"Rotate\" (axis, angle_deg). Offset a hole's face to make it smaller, a flat face to make the part thicker.",
            K::Sketch3d => "A 3D sketch: lines through points in space (pts [[x,y,z],...]); a new chain begins at each index in breaks; radius rounds the corners. A path for sweeps (pipes) and for structural members.",
            K::CoordSys => "A coordinate system: origin {\"At\": [x,y,z]}, x and z as axes (\"X\", an edge...). Sketches can go on it.",
            K::Dome => "Dome: a round cap on flat faces (faces: points on them), height; elliptical: half an ellipsoid; reverse: pressed in.",
            K::TabSlot => "Tab and Slot: tabs along a straight edge of a plate (edge) that stands on a face of another body (face), count, length, height (0: that body's thickness), clearance of the slots, through.",
            K::SweptFlange => "Sheet metal: an open profile of lines (sketch on a plane square to the first edge, starting at it) carried along straight edges of the sheet: a flange per line, a bend per corner. radius (null: the sheet's), place, reverse.",
            K::SheetGusset => "Sheet metal: a gusset pressed over a bend, hollow behind (faces: [point, point] on the flat faces of its two sides). how: at Start|Middle|End of the bend, offset, count, spacing; depth from the sharp inner corner to the ridge (null: d1, d2 along the two flanges); flat (null: rounded; else a flat ridge, its edges rounded so much), width, thickness (null: the sheet's), draft_deg, inner_fillet, outer_fillet (null: none).",
            K::ClosedCorner => "Sheet metal: the flanges of the picked faces (points on flat faces of flanges) run on to the flanges they meet at corners, gap apart.",
            K::Unfold => "Sheet metal: bends laid flat so that a cut can go across them; put the cut after it, then Fold. bends: points on their round faces (empty: all); fixed: a point on the flat face that stays (null: the first).",
            K::Fold => "Sheet metal: bends back everything that Unfold laid flat, with the cuts made since. fixed as in Unfold.",
            K::ConvertSheet => "Sheet metal from a solid with thin flat walls of one thickness, e.g. a shelled box (face: a point on a face of the wall that stays put): sharp corners become bends of radius, k (K-factor), others are ripped gap wide. Flatten works on it.",
        }
    };
    let kinds = extra_kinds().into_iter().filter(|k| !matches!(k, K::Surf(_)));
    for k in kinds {
        v.push((k.label().replace([' ', '/'], ""), about(k), FeatureKind::Extra(k.draft())));
    }
    for op in SurfOp::ALL {
        v.push((format!("Surface{}", op.label().replace([' ', '-', '/'], "")), "A surface feature (surfaces).", FeatureKind::Extra(K::Surf(op).draft())));
    }
    v
}

fn describe_commands(a: Args) -> Result<Value> {
    let names: Vec<&str> = match &a["commands"] {
        Value::Array(l) => l.iter().filter_map(Value::as_str).collect(),
        Value::String(s) => vec![s.as_str()],
        _ => return Err("Give commands: a list of names from list_commands.".into()),
    };
    let all = list();
    let mut out = vec![];
    for n in names {
        if let Some(f) = n.strip_prefix("feature:") {
            let cat = catalog();
            let (name, about, kind) = cat.iter().find(|c| c.0.eq_ignore_ascii_case(f)).ok_or_else(|| format!("There is no feature {f}. See list_commands."))?;
            out.push(json!({"feature": name, "description": about, "made_with": "add_feature", "example_kind": kind, "note": "Give this as kind, changed as needed. Sketches and features: their name, like \"Sketch2\". face, faces, edge, edges: points on them [x, y, z], or indexes from list_faces and list_edges. bodies, target, tools: body indexes. plane, base: \"front\", {\"face\": [x, y, z] on it, or index} or a plane's name."}));
            continue;
        }
        let t = all.iter().find(|t| t["name"] == n).ok_or_else(|| format!("There is no command {n}. See list_commands."))?;
        out.push(json!({"command": n, "description": t["description"], "params": t["inputSchema"]}));
    }
    Ok(text(Value::Array(out).to_string()))
}

/// What a command answered, short: its text, without pictures.
fn brief(v: &Value) -> Value {
    let words: Vec<&str> = v["content"].as_array().into_iter().flatten().filter_map(|c| c["text"].as_str()).collect();
    let joined = words.join("\n");
    serde_json::from_str(&joined).unwrap_or(Value::String(joined))
}

fn batch(cad: &mut Cad, kernel: &mut Kernel, a: Args) -> Result<Value> {
    let mut b = Batch::new(a)?;
    while let Some(r) = b.step(cad, kernel) {
        if let Some(end) = r {
            return end;
        }
    }
    b.end(cad, kernel)
}

/// The commands of a batch, one at a time.
pub struct Batch {
    steps: Vec<(String, Value)>,
    rollback: bool,
    expect: Value,
    done: Vec<Value>,
}

impl Batch {
    pub fn new(a: Args) -> Result<Batch> {
        let steps = a["commands"].as_array().ok_or("Give commands: [{\"command\": name, \"params\": {...}}, ...].")?;
        let steps = steps.iter().map(|s| (s["command"].as_str().unwrap_or_default().to_string(), if s["params"].is_null() { json!({}) } else { s["params"].clone() })).collect();
        Ok(Batch { steps, rollback: a["rollback"].as_bool().unwrap_or(true), expect: a["expect"].clone(), done: vec![] })
    }

    /// The command that is next.
    pub fn next(&self) -> Option<&(String, Value)> {
        self.steps.get(self.done.len())
    }

    pub fn len(&self) -> usize {
        self.steps.len()
    }

    /// Run the next one. None: there is none; Some(Some(answer)): it failed,
    /// and that ends the batch.
    pub fn step(&mut self, cad: &mut Cad, kernel: &mut Kernel) -> Option<Option<Result<Value>>> {
        let i = self.done.len();
        let (name, params) = self.steps.get(i)?;
        let r = if name == "batch" { Err("A batch cannot hold a batch.".into()) } else { blocked(cad, name).map_or_else(|| call(cad, kernel, name, params), Err) };
        Some(match r {
            Ok(v) => {
                let v = json!({"step": i, "command": name, "result": brief(&v)});
                self.done.push(v);
                None
            }
            Err(e) => Some(self.failed(e)),
        })
    }

    /// The answer when the next step cannot be done.
    pub fn failed(&self, e: String) -> Result<Value> {
        let (i, name) = (self.done.len(), self.next().map_or("", |s| &s.0));
        // Everything is undone by the caller, which restores the document.
        if self.rollback {
            return Err(format!("Step {i} ({name}) failed: {e}. All steps were undone, nothing changed. Steps before it: {}", Value::Array(self.done.clone())));
        }
        Ok(self.halfway(e))
    }

    /// The answer when what was done stays done.
    pub fn halfway(&self, e: String) -> Value {
        json!({"content": [{"type": "text", "text": json!({"failed_step": self.done.len(), "error": e, "done": self.done, "note": "The steps before it stay done."}).to_string()}], "isError": true})
    }

    pub fn end(&self, cad: &mut Cad, kernel: &mut Kernel) -> Result<Value> {
        let mut reply = json!({"done": self.done.len(), "steps": self.done});
        if let Some(want) = self.expect["volume_mm3"].as_f64() {
            if cad.needs_rebuild {
                commands::rebuild(cad, kernel);
            }
            let got = mass(cad, kernel)["volume_mm3"].as_f64().unwrap_or(0.0);
            let tol = self.expect["tol"].as_f64().unwrap_or(want.abs() * 0.005 + 0.01);
            reply["volume_mm3"] = json!(round(got));
            if (got - want).abs() > tol {
                return Ok(json!({"content": [{"type": "text", "text": format!("The steps ran, but the volume is {} mm³, not the {want} mm³ expected. The model is kept as built: check it. {}", round(got), reply)}], "isError": true}));
            }
        }
        Ok(text(reply.to_string()))
    }
}

/// The arguments of a command as it will take them: names, points and
/// expressions put right; as they are if that cannot be done.
pub fn prepared(cad: &Cad, tool: &str, a: Args) -> Value {
    TOOLS.iter().find(|t| t.name == tool).and_then(|t| super::args::prepare(cad, tool, t.args, a).ok()).map_or_else(|| a.clone(), |p| p.args)
}

/// The plane an argument names, if it is there.
pub fn plane_of(cad: &Cad, v: &Value) -> Option<mendy_document::Frame> {
    if v.is_null() {
        return None;
    }
    match plane(cad, v).ok()? {
        PlaneRef::Std(p) => Some(p.frame()),
        PlaneRef::Face(r) => crate::scene::find_face(cad, &r).map(|f| cad.out.faces[f].frame()),
        PlaneRef::Feature(id) => cad.out.frames.get(&id).copied(),
    }
}

/// Is the user in the middle of something this would disturb?
pub fn blocked(cad: &Cad, tool: &str) -> Option<String> {
    let busy = cad.pm.is_some() || cad.sketch.is_some() || crate::assembly::layout::active(cad) || crate::assembly::showing_hidden(cad) || cad.asm.as_ref().is_some_and(|a| a.busy() || a.dragging() || a.in_motion());
    (busy && !only_reads(tool)).then(|| "The user is in the middle of a sketch or a command. Ask them to finish or cancel it first.".into())
}

pub fn call(cad: &mut Cad, kernel: &mut Kernel, tool: &str, a: Args) -> Result<Value> {
    match tool {
        "list_commands" => return Ok(list_commands(a)),
        "describe_command" => return describe_commands(a),
        "batch" => return batch(cad, kernel, a),
        "execute" => {
            let name = a["command"].as_str().ok_or("Give command: a name from list_commands.")?;
            if compact_own(name) {
                return Err("execute runs the commands of list_commands.".into());
            }
            let params = if a["params"].is_null() { json!({}) } else { a["params"].clone() };
            if let Some(e) = blocked(cad, name) {
                return Err(e);
            }
            return call(cad, kernel, name, &params);
        }
        _ => {}
    }
    if let Some(r) = crate::plugins::tools::call(cad, kernel, tool, a) {
        return r;
    }
    let Some(t) = TOOLS.iter().find(|t| t.name == tool) else { return Err(format!("There is no tool or command {tool}. See list_commands.")) };
    let given = a;
    let prep = super::args::prepare(cad, tool, t.args, a)?;
    let a = &prep.args;
    EXPRS.with_borrow_mut(|w| *w = prep.exprs.iter().map(|e| e.0.clone()).collect());
    SOURCES.with_borrow_mut(|w| w.clone_from(&prep.exprs));
    if let Some(n) = t.need.iter().find(|n| a.get(**n).is_none_or(Value::is_null)) {
        let props: Value = serde_json::from_str(t.args).unwrap_or_default();
        return Err(format!("The argument {n} is missing. {tool} takes: {props}"));
    }
    if cad.home && !matches!(tool, "skill" | "guide" | "get_state" | "new_document" | "open_document") {
        return Err("No document is open. Use new_document or open_document.".into());
    }
    if cad.needs_rebuild {
        commands::rebuild(cad, kernel);
    }
    let part_only = matches!(tool, "create_sketch" | "add_relations" | "check_sketch" | "repair_sketch" | "extrude" | "revolve" | "fillet" | "chamfer" | "shell" | "hole" | "linear_pattern" | "circular_pattern" | "mirror" | "reference_plane" | "add_feature" | "edit_feature" | "get_feature" | "list_dimensions" | "set_dimension" | "list_equations" | "set_equations" | "list_configurations" | "set_configurations" | "rename_feature" | "suppress_feature" | "show_feature" | "delete_feature" | "set_appearance");
    // The scene belongs to the assembly too.
    let scene_only = tool == "set_appearance" && a.as_object().is_some_and(|m| m.keys().all(|k| k == "scene") || m.contains_key("components"));
    // (Sketches of the assembly itself can be read as those of a part.)
    let reads_sketch = matches!(tool, "check_sketch" | "get_feature" | "list_dimensions");
    if cad.in_assembly() && matches!(tool, "create_sketch" | "add_relations" | "repair_sketch" | "set_dimension" | "rename_feature" | "show_feature" | "delete_feature") {
        return in_layout(cad, kernel, tool, given);
    }
    if part_only && !scene_only && !reads_sketch && cad.in_assembly() {
        return Err("An assembly is open. This works in parts only.".into());
    }
    if matches!(tool, "insert_hardware" | "smart_fasteners" | "insert_component" | "component_pattern" | "move_component" | "add_mate" | "delete_mate" | "delete_component" | "add_motor" | "add_spring" | "add_force" | "motion_analysis" | "add_motion_key" | "run_motion") && !cad.in_assembly() {
        return Err("This works in assemblies only.".into());
    }
    let mut done = match tool {
        "get_state" => state(cad),
        "guide" => return Ok(text(super::skills::answer(Some("mendy-modeling"), None)?)),
        "skill" => return Ok(text(super::skills::answer(a["name"].as_str().or(a["skill"].as_str()), a["file"].as_str())?)),
        "measure" => measure(cad, a)?,
        "simulate" => crate::sim::ai::simulate(cad, a)?,
        "simulation_results" => crate::sim::ai::results(cad, 10.0)?,
        "cam" => crate::cam::ai::cam_tool(cad, kernel, a)?,
        "cam_results" => crate::cam::ai::results(cad, 10.0)?,
        "cam_program" => crate::cam::ai::program(cad, a)?,
        "render_view" => return render(cad, kernel, a),
        "list_faces" => faces(cad, a),
        "list_edges" => edges(cad, a),
        "get_feature" => {
            let f = feature(cad, a, "name")?;
            json!({ "id": f.id, "name": f.name, "suppressed": f.suppressed, "kind": f.kind, "error": cad.out.errors.get(&f.id) })
        }
        "list_dimensions" => json!({ "dimensions": cad.doc.dims().iter().map(|d| json!({ "name": d.name, "value": round(d.value), "equation": cad.doc.link(d.key) })).collect::<Vec<_>>() }),
        "list_equations" => equations(cad),
        "list_configurations" => configurations(cad),
        "set_configurations" => {
            let before = cad.out.errors.len();
            let old = cad.doc.clone();
            cad.checkpoint();
            if let Err(e) = set_configurations(cad, a) {
                cad.doc = old;
                return Err(format!("Nothing was changed. {e}"));
            }
            let mut v = rebuilt(cad, kernel, before)?;
            v["configurations"] = configurations(cad);
            v
        }
        "set_equations" => {
            let before = cad.out.errors.len();
            let old = cad.doc.clone();
            cad.checkpoint();
            if let Err(e) = set_equations(cad, a) {
                cad.doc = old;
                return Err(e);
            }
            let errors = cad.doc.apply_equations();
            let new: Vec<&String> = errors.iter().filter(|e| !cad.eq_errors.contains(e)).collect();
            if !new.is_empty() {
                // Nothing is changed by a table that cannot be worked out.
                cad.doc = old;
                return Err(format!("Nothing was changed. Equation errors: {}", new.iter().map(|e| e.as_str()).collect::<Vec<_>>().join(" ")));
            }
            cad.eq_errors = errors;
            let mut v = rebuilt(cad, kernel, before)?;
            v["equations"] = equations(cad);
            v
        }
        "mass_properties" => mass(cad, kernel),
        "check_interference" => {
            // At the time a motion study shows, not where it was built.
            crate::assembly::sync(cad, kernel);
            super::slow::overlaps(cad, kernel)?
        }
        "new_document" => {
            keep_work(cad, a)?;
            match a["kind"].as_str() {
                Some("part") => commands::reset_doc(cad),
                Some("assembly") => crate::assembly::start_new(cad),
                _ => return Err("kind must be part or assembly.".into()),
            }
            commands::rebuild(cad, kernel);
            state(cad)
        }
        "open_document" => {
            keep_work(cad, a)?;
            // A kind of file a plugin opens.
            let given = PathBuf::from(word(a, "path")?);
            if given.is_absolute() && let Some(r) = crate::plugins::tools::open(cad, kernel, &given, flag(a, "discard_changes")) {
                return r;
            }
            let path = path(a, &["mcpart", "mcasm", "mcdrw", "mendy", "mendyasm", "mendydrw", "step", "stp", "brep", "stl", "obj", "3mf", "dxf", "dwg"]).map_err(|e| {
                if !e.starts_with("The file must end") {
                    return e;
                }
                format!("{e} A plugin can open other kinds as well, with a program of the user's that reads them, but none that is on here opens this one: Tools > Options > Plugins. Or save the file as STEP in the program it is from, and open that.")
            })?;
            if import::foreign(&path.to_string_lossy()) {
                let bytes = std::fs::read(&path).map_err(|e| format!("{}: {e}", path.display()));
                let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                let told = crate::import_ui::open(cad, &name, Some(&path), bytes)?;
                commands::rebuild(cad, kernel);
                return Ok(text(json!({ "opened": told, "note": "It is a new part now, without a file of its own." }).to_string()));
            }
            let content = std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
            let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            // The document in front itself: read again, without its changes.
            let again = if flag(a, "discard_changes") { crate::tabs::in_front(cad, &path) } else { None };
            if again == Some(false) {
                return Err("It is open from its assembly. To go back to what was saved, open that assembly with discard_changes: true.".into());
            }
            let again = again.is_some();
            // (As from the start page: nothing in front is kept.)
            cad.home |= again;
            commands::part_opened(cad, platform::Opened { pick: platform::Pick::Part, name, path: Some(path), text: Ok(content), bytes: None });
            if cad.status.starts_with("Open failed") {
                cad.home &= !again;
                return Err(cad.status.clone());
            }
            commands::rebuild(cad, kernel);
            state(cad)
        }
        "convert_mesh" => {
            let told = crate::import_ui::convert_now(cad, a["tolerance"].as_f64().unwrap_or(0.05))?;
            commands::rebuild(cad, kernel);
            json!({ "converted": told })
        }
        "save_document" => save(cad, a)?,
        "export" => export(cad, kernel, a)?,
        "create_sketch" => create_sketch(cad, kernel, a)?,
        "add_relations" => relations(cad, kernel, a)?,
        "check_sketch" => {
            let id = sketch(cad, a)?;
            let s = cad.doc.sketch(id).ok_or("The sketch is gone.")?;
            problems(&mendy_document::repair::find(s, or(a, "tolerance", 0.5)?.max(1e-5)))
        }
        "repair_sketch" => {
            let (id, t) = (sketch(cad, a)?, or(a, "tolerance", 0.5)?.max(1e-5));
            cad.checkpoint();
            let (n, left) = mendy_document::repair::fix_all(cad.doc.sketch_mut(id).ok_or("The sketch is gone.")?, t);
            if n == 0 {
                cad.undo.pop_back();
            }
            let mut v = rebuilt(cad, kernel, usize::MAX)?;
            v["fixed"] = n.into();
            v["left"] = problems(&left);
            v
        }
        "undo" | "redo" => {
            if cad.in_drawing {
                return Err("A drawing is in front; use back_to_model first.".into());
            }
            if tool == "undo" { cad.undo() } else { cad.redo() }
            commands::rebuild(cad, kernel);
            state(cad)
        }
        "set_dimension" => {
            let name = word(a, "name")?;
            let key = cad.doc.dims().into_iter().find(|d| d.name.eq_ignore_ascii_case(name)).map(|d| d.key).ok_or_else(|| format!("There is no dimension {name}. See list_dimensions."))?;
            let before = cad.out.errors.len();
            cad.checkpoint();
            let errors = cad.doc.set_dim(key, number(a, "value")?);
            if !errors.is_empty() {
                return Err(errors.join(" "));
            }
            rebuilt(cad, kernel, before)?
        }
        "rename_feature" => {
            let id = feature(cad, a, "name")?.id;
            let new = word(a, "new_name")?.trim().to_string();
            if new.is_empty() || cad.doc.features.iter().any(|f| f.name == new && f.id != id) {
                return Err("That name is empty or taken.".into());
            }
            cad.checkpoint();
            cad.doc.rename_feature(id, &new);
            rebuilt(cad, kernel, usize::MAX)?
        }
        "show_feature" => {
            let f = feature(cad, a, "name")?;
            let (id, name, hideable) = (f.id, f.name.clone(), matches!(f.kind, FeatureKind::Sketch { .. } | FeatureKind::RefPlane { .. } | FeatureKind::Helix { .. }) || matches!(&f.kind, FeatureKind::Extra(e) if e.is_plane() || e.is_curve() || matches!(e, mendy_document::extra::Extra::Axis { .. })));
            if !hideable {
                return Err(format!("{name} is not a sketch, plane, axis or curve: hide bodies with suppress_feature, or leave them."));
            }
            cad.checkpoint();
            cad.doc.set_visible(id, a["visible"].as_bool().unwrap_or(true));
            commands::offer_sketches(cad);
            json!({ "ok": true, "name": name, "visible": cad.doc.visible(id) })
        }
        "suppress_feature" => {
            let id = feature(cad, a, "name")?.id;
            let on = a["suppressed"].as_bool().ok_or("suppressed must be true or false.")?;
            cad.checkpoint();
            cad.doc.set_suppress_link(id, "");
            if let Some(f) = cad.doc.get_mut(id) {
                f.suppressed = on;
            }
            rebuilt(cad, kernel, usize::MAX)?
        }
        "delete_feature" => {
            let id = feature(cad, a, "name")?.id;
            cad.checkpoint();
            let gone = cad.doc.delete(id);
            let mut v = rebuilt(cad, kernel, usize::MAX)?;
            v["deleted"] = json!(gone);
            v
        }
        "edit_feature" => {
            let f = feature(cad, a, "name")?;
            let (id, old) = (f.id, f.kind.clone());
            let mut v = serde_json::to_value(&old).map_err(|e| e.to_string())?;
            merge(&mut v, &a["changes"]);
            let mut kind: FeatureKind = serde_json::from_value(v).map_err(|e| format!("These parameters do not fit: {e}"))?;
            // Other pieces of a split, by number: not where the ones before were.
            if let (FeatureKind::Split { remove, marks, .. }, FeatureKind::Split { remove: was, .. }) = (&mut kind, &old) {
                if remove != was {
                    marks.clear();
                }
            }
            if std::mem::discriminant(&kind) != std::mem::discriminant(&old) {
                return Err("A feature cannot become one of another kind.".into());
            }
            valid(&kind)?;
            let before = cad.out.errors.len();
            cad.checkpoint();
            if let Some(f) = cad.doc.get_mut(id) {
                f.kind = kind;
                if let FeatureKind::Sketch { sketch, .. } = &mut f.kind {
                    sketch.solve();
                }
            }
            rebuilt(cad, kernel, before)?
        }
        "set_appearance" => appearance(cad, a)?,
        "set_view" => {
            cad.view_requests.push(commands::ViewRequest::Std(view(a)?));
            json!({ "ok": true })
        }
        "insert_component" => insert(cad, kernel, a)?,
        "component_pattern" => pattern(cad, kernel, a)?,
        "insert_hardware" => hardware(cad, kernel, a)?,
        "smart_fasteners" => {
            let stack = stack_of(a)?;
            let kind = if a["kind"].is_null() { None } else { Some(hw_kind(&a["kind"])?) };
            let comps: Vec<u32> = a["components"].as_array().into_iter().flatten().map(|c| component(cad, c.as_str().unwrap_or_default())).collect::<Result<_>>()?;
            let eye = spot(a, "from")?.unwrap_or(DVec3::Z).normalize_or(DVec3::Z);
            let before = cad.asm.as_ref().map_or(0, |x| x.a.comps.len());
            let (n, skipped) = crate::assembly::fasten::smart(cad, kernel, kind, &stack, &comps, eye)?;
            let after = cad.asm.as_ref().map_or(0, |x| x.a.comps.len());
            json!({ "holes_filled": n, "components_added": after - before, "skipped": skipped })
        }
        "component_group" => {
            let picked = names(a, "components")?;
            let mut ids: Vec<u32> = vec![];
            for n in picked {
                let route = cad.asm.as_ref().filter(|x| x.a.plugin_features.iter().any(|f| f.name.eq_ignore_ascii_case(n)));
                match route {
                    Some(x) => {
                        let name = x.a.plugin_features.iter().find(|f| f.name.eq_ignore_ascii_case(n)).map(|f| f.name.clone()).unwrap_or_default();
                        ids.extend(x.a.members(&name));
                    }
                    None => ids.push(component(cad, n)?),
                }
            }
            if flag(a, "remove") {
                crate::assembly::groups::set(cad, &ids, None);
            } else {
                let name = word(a, "name")?.trim().to_string();
                if !ids.is_empty() {
                    crate::assembly::groups::set(cad, &ids, Some(&name));
                }
                let all = cad.asm.as_ref().ok_or("No assembly is open.")?.a.members(&name);
                if all.is_empty() {
                    return Err(format!("There is no group {name}. Give components to make it."));
                }
                if let Some(on) = a["hidden"].as_bool() {
                    crate::assembly::groups::hide(cad, &name, on);
                }
                match a["isolate"].as_bool() {
                    Some(true) => crate::assembly::groups::only(cad, &name),
                    Some(false) => crate::assembly::exit_isolate(cad),
                    None => {}
                }
                if let Some(c) = a["color"].as_array() {
                    let c: Vec<f32> = c.iter().filter_map(|x| x.as_f64()).map(|x| x.clamp(0.0, 1.0) as f32).collect();
                    let c: [f32; 3] = c.try_into().map_err(|_| "color is [r, g, b], each 0 to 1.")?;
                    crate::assembly::groups::color(cad, &name, c);
                }
            }
            commands::rebuild(cad, kernel);
            let x = &cad.asm.as_ref().ok_or("No assembly is open.")?.a;
            json!({ "ok": true, "groups": x.groups().iter().map(|n| json!({ "name": n, "components": x.members(n).len(), "hidden": x.comps.iter().filter(|c| c.group.as_ref() == Some(n)).all(|c| c.hidden) })).collect::<Vec<_>>() })
        }
        "move_component" => {
            let id = component(cad, word(a, "component")?)?;
            if let Some(c) = a["configuration"].as_str() {
                let asm = cad.asm.as_mut().ok_or("No assembly is open.")?;
                let mut test = asm.a.clone();
                test.set_config(id, c)?;
                asm.checkpoint();
                asm.a = test;
            }
            crate::assembly::place(cad, id, spot(a, "position")?, turn_of(a), a["fixed"].as_bool(), a["hidden"].as_bool(), a["flexible"].as_bool());
            if let Some(on) = a["transparent"].as_bool() {
                crate::assembly::set_transparent(cad, id, on);
            }
            commands::rebuild(cad, kernel);
            state(cad)
        }
        "add_mate" => {
            let ratio = |a: &Value| -> Result<Option<(f64, f64)>> {
                match &a["ratio"] {
                    Value::Null => Ok(None),
                    Value::Array(v) if v.len() == 2 && v.iter().all(|x| x.as_f64().is_some_and(|x| x > 0.0)) => Ok(Some((v[0].as_f64().unwrap_or(1.0), v[1].as_f64().unwrap_or(1.0)))),
                    _ => Err("ratio: two numbers above 0, [first, second], as the teeth (or pitch diameters) of the first and the second.".into()),
                }
            };
            let plain = |s: &str| s.to_lowercase().replace(" and ", " ").replace([' ', '_', '-', '&'], "");
            // Holes out of line with those of another concentric mate.
            let misaligned = {
                use mendy_document::assembly::Misalign;
                let m = &a["misaligned"];
                if m.is_null() || m.as_bool() == Some(false) {
                    None
                } else {
                    let how = match m["split"].as_str().map(|s| s.to_lowercase()).as_deref() {
                        None | Some("symmetric") => Misalign::Symmetric,
                        Some("this") => Misalign::AlignThis,
                        Some("linked") => Misalign::AlignLinked,
                        _ => return Err("misaligned.split: symmetric, this (this mate exact) or linked (the linked mate exact).".into()),
                    };
                    Some((m["linked"].as_str(), how))
                }
            };
            let kind = MateKind::ALL.into_iter().chain(MateKind::ADVANCED).find(|k| a["kind"].as_str().is_some_and(|s| plain(s) == plain(k.label()))).ok_or("This kind of mate is not known.")?;
            let (x, y) = (mate_part(cad, &a["a"])?, mate_part(cad, &a["b"])?);
            let mut more = vec![];
            for key in ["c", "d"] {
                if !a[key].is_null() {
                    more.push(mate_part(cad, &a[key])?);
                }
            }
            let name = crate::assembly::add_mate(cad, kernel, kind, x, y, &more, a["value"].as_f64(), a["align"].as_bool(), a["flip"].as_bool(), a["lock_rotation"].as_bool() == Some(true), ratio(a)?, misaligned)?;
            let mut v = state(cad);
            v["created"] = json!(name);
            v
        }
        "delete_mate" => {
            let name = word(a, "name")?;
            let id = cad.asm.as_ref().and_then(|s| s.a.mates.iter().find(|m| m.name == name)).map(|m| m.id).ok_or_else(|| format!("There is no mate {name}."))?;
            cad.selection = vec![Sel::Mate(id)];
            crate::assembly::delete_selected(cad);
            commands::rebuild(cad, kernel);
            state(cad)
        }
        "set_ports" => {
            if cad.in_assembly() {
                return Err("Ports belong to parts: open the part.".into());
            }
            let new = crate::plugins::edit::ports_of(&a["ports"])?;
            let keep: Vec<_> = cad.doc.ports.iter().filter(|p| p.feature.is_some() || p.from.is_some()).cloned().collect();
            if let Some(p) = new.iter().find(|p| keep.iter().any(|q| q.name == p.name)) {
                return Err(format!("{} is a port that a feature made: change it there.", p.name));
            }
            cad.checkpoint();
            cad.doc.ports = keep.into_iter().chain(new).collect();
            state(cad)
        }
        "library_items" => {
            use crate::plugins::{library, points};
            if let (Some(s), None) = (a["search"].as_str(), a["item"].as_str()) {
                return Ok(text(crate::plugins::shelf::list(s).to_string()));
            }
            let Some(item) = a["item"].as_str() else { return Ok(text(library::list(cad).to_string())) };
            let (p, i) = library::find(a["plugin"].as_str(), item)?;
            let at = &a["at"];
            let place = if let Some(c) = at["component"].as_str() {
                let id = component(cad, c)?;
                let x = &cad.asm.as_ref().ok_or("No assembly is open.")?.a;
                let all = x.comp(id).map(|c| crate::plugins::edit::ports(x, c)).unwrap_or_default();
                let want = at["port"].as_str().unwrap_or_default();
                let q = all.iter().find(|q| q.name.eq_ignore_ascii_case(want)).ok_or_else(|| format!("{c} has no port {want}. It has: {}.", all.iter().map(|q| q.name.as_str()).collect::<Vec<_>>().join(", ")))?;
                Some(DVec3::from_array(q.at))
            } else if at.is_null() { None } else { spot(a, "at")? };
            // On the middle of a pipe: into the route that has it.
            let into = place.filter(|_| at["port"].is_null()).and_then(|at| library::onto_at(cad, &p, &i, at));
            if let (Some(o), Some(t)) = (into, &i.into) {
                let Some(c) = p.manifest.commands.iter().find(|c| c.id == t.command) else { return Err("Its command is gone.".into()) };
                let mut v = a["inputs"].as_object().cloned().unwrap_or_default();
                let mut all = crate::plugins::feature::get(cad, o.feature).and_then(|f| f.inputs[&t.input].as_array().cloned()).unwrap_or_default();
                all.push(library::point(&i, &o));
                v.insert("feature".into(), o.name.into());
                v.insert(t.input.clone(), all.into());
                let tool = crate::plugins::tools::name(&p, c);
                return crate::plugins::tools::call(cad, kernel, &tool, &Value::Object(v)).unwrap_or_else(|| Err("Its command may not be run by the AI.".into()));
            }
            let note = place.filter(|_| at["port"].is_null()).and_then(|at| library::no_room(cad, &p, &i, at));
            if let Some(c) = p.manifest.commands.iter().find(|c| c.id == i.command) {
                let mut v = i.inputs.clone();
                if let (Some(q), Some(at)) = (c.inputs.iter().find(|q| q.kind == "points"), place) {
                    v.insert(q.id.clone(), json!([at.to_array()]));
                }
                v.extend(a["inputs"].as_object().cloned().unwrap_or_default());
                let tool = crate::plugins::tools::name(&p, c);
                let mut said = crate::plugins::tools::call(cad, kernel, &tool, &Value::Object(v)).unwrap_or_else(|| Err("Its command may not be run by the AI.".into()))?;
                if let (Some(n), Some(list)) = (note, said["content"].as_array_mut()) {
                    list.push(json!({ "type": "text", "text": json!({ "note": n }).to_string() }));
                }
                return Ok(said);
            }
            let s = points::known(cad, place.unwrap_or(DVec3::ZERO));
            let name = library::put(cad, kernel, &p, &i, &s)?;
            commands::rebuild(cad, kernel);
            let mut v = state(cad);
            v["created"] = name.into();
            v
        }
        "plugin_feature" => {
            use crate::plugins::feature;
            let name = word(a, "name")?;
            let id = feature::named(cad, name).ok_or_else(|| format!("There is no plugin feature named {name}."))?;
            let off = feature::get(cad, id).is_some_and(|f| f.suppressed);
            match word(a, "action")? {
                "delete" => feature::delete(cad, id),
                "rename" => feature::rename(cad, id, word(a, "new_name")?)?,
                "suppress" if !off => feature::suppress(cad, id),
                "unsuppress" if off => feature::suppress(cad, id),
                "suppress" | "unsuppress" => {}
                other => return Err(format!("action is suppress, unsuppress, rename or delete, not {other}.")),
            }
            commands::rebuild(cad, kernel);
            state(cad)
        }
        "delete_component" => {
            let name = word(a, "name")?;
            let pattern = cad.asm.as_ref().and_then(|x| x.a.patterns.iter().find(|p| p.name.eq_ignore_ascii_case(name))).map(|p| p.id);
            match pattern {
                Some(id) => crate::assembly::remove_pattern(cad, id),
                None => {
                    cad.selection = vec![Sel::Comp(component(cad, name)?)];
                    crate::assembly::delete_selected(cad);
                }
            }
            commands::rebuild(cad, kernel);
            state(cad)
        }
        "add_motor" => {
            // The study of an assembly just opened is not in front yet.
            if cad.asm.as_ref().is_some_and(|x| x.study().is_none() && !x.a.studies.is_empty()) {
                crate::assembly::open_first_study(cad);
            }
            use mendy_document::motion::{Motor, Profile};
            let rotary = word(a, "kind")? == "rotary";
            let on = crate::assembly::motor_ref(cad, &mate_part(cad, &a["on"])?).filter(|r| r.comp.is_some()).ok_or("The motor needs a face or an edge of a component.")?;
            let value = or(a, "value", if rotary { 30.0 } else { 10.0 })?;
            let profile = match a["profile"].as_str().unwrap_or("constant") {
                "distance" => Profile::Distance { amount: value, start: 0.0, duration: or(a, "duration", 2.0)? },
                "oscillating" => Profile::Oscillating { amplitude: value, hz: or(a, "hz", 0.5)?, phase: 0.0 },
                "table" => Profile::Table { points: a["points"].as_array().into_iter().flatten().filter_map(|p| Some((p[0].as_f64()?, p[1].as_f64()?))).collect(), smooth: a["smooth"].as_bool() != Some(false) },
                _ => Profile::Constant { speed: value },
            };
            let relative = a["relative_to"].as_str().map(|n| component(cad, n)).transpose()?;
            let name = crate::assembly::add_motor(cad, Motor { id: 0, name: String::new(), rotary, on, relative, reverse: flag(a, "reverse"), profile, start: or(a, "start", 0.0)?, end: a["end"].as_f64(), suppressed: false })?;
            commands::rebuild(cad, kernel);
            json!({ "ok": true, "created": name })
        }
        "add_spring" => {
            if cad.asm.as_ref().is_some_and(|x| x.study().is_none() && !x.a.studies.is_empty()) {
                crate::assembly::open_first_study(cad);
            }
            let end = |cad: &Cad, k: &str| crate::assembly::motor_ref(cad, &mate_part(cad, &a[k])?).ok_or_else(|| format!("{k}: no face, edge or vertex there."));
            let (ea, eb) = (end(cad, "a")?, end(cad, "b")?);
            let fresh = crate::assembly::new_spring();
            let color = match a["color"].as_array() {
                None => None,
                Some(c) if c.len() == 3 && c.iter().all(|x| x.as_f64().is_some_and(|x| (0.0..=1.0).contains(&x))) => Some([0, 1, 2].map(|i| c[i].as_f64().unwrap_or(0.0) as f32)),
                Some(_) => return Err("color: three numbers from 0 to 1, red, green, blue.".into()),
            };
            let s = mendy_document::motion::Spring { a: ea, b: eb, diameter: or(a, "diameter", fresh.diameter)?, wire: or(a, "wire", fresh.wire)?, coils: or(a, "coils", 0.0)?, free_length: or(a, "free_length", 0.0)?, stiffness: or(a, "stiffness", fresh.stiffness)?, damping: or(a, "damping", 0.0)?, color, ..fresh };
            let name = crate::assembly::add_spring(cad, s)?;
            commands::rebuild(cad, kernel);
            let now: Vec<Value> = crate::assembly::springs_now(cad).into_iter().map(|(n, l, f)| json!({ "name": n, "length": l, "force_n": f })).collect();
            json!({ "ok": true, "created": name, "springs": now })
        }
        "motion_analysis" => {
            use mendy_document::motion::Physics;
            if cad.asm.as_ref().is_some_and(|x| x.study().is_none() && !x.a.studies.is_empty()) {
                crate::assembly::open_first_study(cad);
            }
            let was = cad.asm.as_ref().and_then(|x| x.study().and_then(|s| s.physics)).unwrap_or_default();
            let down = a["down"].as_str().unwrap_or("");
            let axis = match down.trim_start_matches('-') { "x" => 0, "y" => 1, "z" => 2, _ => was.axis };
            let p = Physics {
                gravity: or(a, "gravity", was.gravity)?.clamp(0.0, 1000.0),
                axis,
                up: if down.is_empty() { was.up } else { !down.starts_with('-') },
                touch: a["contact"].as_bool().unwrap_or(was.touch),
                friction: or(a, "friction", was.friction)?.clamp(0.0, 2.0),
                bounce: or(a, "bounce", was.bounce)?.clamp(0.0, 1.0),
            };
            crate::assembly::set_physics(cad, (a["on"] != false).then_some(p));
            commands::rebuild(cad, kernel);
            json!({ "ok": true })
        }
        "add_force" => {
            let on = crate::assembly::motor_ref(cad, &mate_part(cad, &a["on"])?).filter(|r| r.comp.is_some()).ok_or("The force needs a face or an edge of a component.")?;
            let turn = a["kind"] == "torque";
            let much = a["value"].as_f64().filter(|v| v.is_finite()).ok_or("value must be a number.")?;
            let f = mendy_document::motion::Force { turn, on, reverse: flag(a, "reverse") != (much < 0.0), still: flag(a, "keep_direction"), much: much.abs() * if turn { 1000.0 } else { 1.0 }, start: or(a, "start", 0.0)?, end: a["end"].as_f64(), ..crate::assembly::new_force() };
            let name = crate::assembly::add_force(cad, f)?;
            commands::rebuild(cad, kernel);
            json!({ "ok": true, "created": name })
        }
        "add_motion_key" => {
            // The study of an assembly just opened is not in front yet.
            if cad.asm.as_ref().is_some_and(|x| x.study().is_none() && !x.a.studies.is_empty()) {
                crate::assembly::open_first_study(cad);
            }
            use mendy_document::motion::{Target, Value as V};
            let t = number(a, "time")?.clamp(0.0, 3600.0);
            if let Some(n) = a["mate"].as_str() {
                let id = cad.asm.as_ref().and_then(|x| x.a.mates.iter().find(|m| m.name == n && m.kind.has_value())).map(|m| m.id).ok_or_else(|| format!("There is no distance or angle mate {n}."))?;
                crate::assembly::add_key(cad, Target::Mate(id), t, V::Number(number(a, "value")?));
            } else {
                let id = component(cad, word(a, "component")?)?;
                let deg = |k: usize| a["rotation_deg"][k].as_f64().unwrap_or(0.0).to_radians();
                let at = spot(a, "position")?.ok_or("Give a mate and its value, or a component and its position.")?;
                let q = DQuat::from_rotation_z(deg(2)) * DQuat::from_rotation_y(deg(1)) * DQuat::from_rotation_x(deg(0));
                crate::assembly::add_key(cad, Target::Place(id), t, V::Pose(mendy_document::assembly::Pose { t: at, q }));
            }
            commands::rebuild(cad, kernel);
            json!({ "ok": true })
        }
        "run_motion" => {
            // The study of an assembly just opened is not in front yet.
            if cad.asm.as_ref().is_some_and(|x| x.study().is_none() && !x.a.studies.is_empty()) {
                crate::assembly::open_first_study(cad);
            }
            let now = cad.asm.as_ref().and_then(|x| x.study().map(|s| (s.duration, s.fps))).ok_or("There is no motion study in front. Use add_motor or add_motion_key first.")?;
            if !a["duration"].is_null() || !a["fps"].is_null() {
                crate::assembly::set_study(cad, or(a, "duration", now.0)?, or(a, "fps", now.1)?);
            }
            commands::rebuild(cad, kernel);
            let r = crate::assembly::calculate_now(cad);
            let times: Vec<Value> = a["times"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_f64)
                .map(|t| {
                    let mut at = json!({ "time": t, "components": crate::assembly::places_at(cad, t).into_iter().map(|(n, p)| json!({ "name": n, "position": xyz(p.t), "rotation": [p.q.x, p.q.y, p.q.z, p.q.w] })).collect::<Vec<_>>() });
                    crate::assembly::show_time(cad, t);
                    let springs = crate::assembly::springs_now(cad);
                    if !springs.is_empty() {
                        at["springs"] = springs.into_iter().map(|(n, l, f)| json!({ "name": n, "length": l, "force_n": f })).collect::<Vec<_>>().into();
                    }
                    at
                })
                .collect();
            let asked: Vec<f64> = a["times"].as_array().into_iter().flatten().filter_map(Value::as_f64).collect();
            let took: Vec<Value> = crate::assembly::took(cad, &asked).into_iter().map(|(n, u, most, t, at)| json!({ "name": n, "unit": u, "most": most, "at_time": t, "at_times": at })).collect();
            crate::assembly::show_time(cad, or(a, "show_at", 0.0)?);
            let mut out = json!({ "stopped": r.err(), "at": times });
            if !took.is_empty() {
                out["analysis"] = took.into();
            }
            out
        }
        "make_drawing" => {
            let mut fresh = cad.drawing.is_none();
            super::slow::new_drawing(fresh);
            let mut note = None;
            crate::drawing::make(cad);
            if !cad.in_drawing {
                return Err("There is no body to draw yet.".into());
            }
            if let Some(p) = a["paper"].as_str() {
                if fresh {
                    crate::drawing::ai::restandard(cad, p)?;
                } else if let Some(name) = crate::drawing::ai::another(cad, p)? {
                    note = Some(format!("There was a drawing already, on other paper: {name} is a new sheet of it on {p}. The sheets before are as they were; drawing_sheet name goes to one."));
                    fresh = true;
                }
            }
            if let Some(list) = a["dimension_views"].as_array() {
                let names: Vec<String> = list.iter().filter_map(|v| v.as_str().map(String::from)).collect();
                crate::drawing::ai::choose_views(cad, &names)?;
            }
            super::slow::drawing(cad, kernel, a, fresh, note)?
        }
        "drawing_sheet" => crate::drawing::ai::sheet(cad, a)?,
        "drawing_view" => crate::drawing::ai::view(cad, a)?,
        "drawing_note" => crate::drawing::ai::note(cad, a)?,
        "drawing_table" => crate::drawing::ai::rows(cad, a)?,
        "drawing_line" => crate::drawing::ai::line(cad, a)?,
        "drawing_group_sheets" => {
            let mut list: Vec<String> = names(a, "names")?.into_iter().map(String::from).collect();
            if list.is_empty() {
                list = crate::drawing::groups::routes(cad);
            }
            if list.is_empty() {
                return Err("This assembly has no routes and no groups. See component_group.".into());
            }
            let made = crate::drawing::groups::sheets(cad, kernel, &list)?;
            json!({ "ok": true, "sheets": made, "drawing": crate::drawing::ai::summary(cad), "hint": "render_view shows the sheet in front; drawing_sheet name goes to another." })
        }
        "back_to_model" => {
            if cad.in_drawing {
                cad.in_drawing = false;
            } else if cad.asm.as_ref().is_some_and(|x| x.way_back().is_some()) {
                if cad.drawing.as_ref().is_some_and(|d| d.dirty) {
                    return Err("The drawing of this part has unsaved changes.".into());
                }
                crate::assembly::back(cad);
                commands::rebuild(cad, kernel);
            }
            state(cad)
        }
        "box" | "cylinder" => primitive(cad, kernel, tool, a)?,
        _ => build(cad, kernel, tool, a)?,
    };
    let linked = super::args::link(cad, tool, &prep, &done)?;
    if !linked.is_empty() {
        done["linked"] = linked.into();
    }
    if done["id"].is_u64() && !prep.args["name"].is_null() {
        done["created"] = done["id"].as_u64().map(|i| cad.feature_name(FeatureId(i as u32))).into();
    }
    Ok(text(done.to_string()))
}

thread_local! {
    /// Arguments of the command running that were expressions (JSON pointers).
    static EXPRS: std::cell::RefCell<Vec<String>> = const { std::cell::RefCell::new(vec![]) };
    /// The same, with the expressions.
    static SOURCES: std::cell::RefCell<Vec<(String, String)>> = const { std::cell::RefCell::new(vec![]) };
}

/// An argument as it was given: its expression if it was one, else its number.
fn given(at: &str, v: &Value) -> Value {
    SOURCES.with_borrow(|s| s.iter().find(|x| x.0 == at).map(|x| json!(x.1))).unwrap_or_else(|| v.clone())
}

/// `-x`, for a number or an expression.
fn negated(v: &Value) -> Value {
    match v {
        Value::String(e) => json!(format!("-({e})")),
        v => json!(-v.as_f64().unwrap_or(0.0)),
    }
}

/// `a + k * b`, for numbers or expressions.
fn sum(a: &Value, k: f64, b: &Value) -> Value {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => json!(x.as_f64().unwrap_or(0.0) + k * y.as_f64().unwrap_or(0.0)),
        _ => {
            let e = |v: &Value| v.as_str().map_or_else(|| v.as_f64().unwrap_or(0.0).to_string(), String::from);
            json!(format!("({}) + {k} * ({})", e(a), e(b)))
        }
    }
}

/// A box or a cylinder: a sketch on a standard plane and an extrusion from
/// it, both made by the commands themselves, so that expressions link.
fn primitive(cad: &mut Cad, kernel: &mut Kernel, tool: &str, a: Args) -> Result<Value> {
    // Each argument as given (an expression stays one).
    let g = |at: &str, v: &Value| given(at, v);
    let three = |key: &str| -> Result<[Value; 3]> {
        let v = &a[key];
        if v.as_array().is_none_or(|l| l.len() != 3) {
            return Err(format!("{key} must be [x, y, z]."));
        }
        Ok([0, 1, 2].map(|i| g(&format!("/{key}/{i}"), &v[i])))
    };
    // The sketch plane, the place on it, and the offset along its normal.
    let (plane, at, offset, size, depth, shape) = if tool == "box" {
        let size = three("size")?;
        if (0..3).any(|i| a["size"][i].as_f64().is_none_or(|x| x <= 0.0)) {
            return Err("size must be three lengths above 0.".into());
        }
        let (c, z0) = if !a["corner"].is_null() {
            let k = three("corner")?;
            ([sum(&k[0], 0.5, &size[0]), sum(&k[1], 0.5, &size[1])], k[2].clone())
        } else if !a["center"].is_null() {
            let c = three("center")?;
            ([c[0].clone(), c[1].clone()], sum(&c[2], -0.5, &size[2]))
        } else {
            return Err("Give center or corner.".into());
        };
        ("front", c, z0, [size[0].clone(), size[1].clone()], size[2].clone(), "rectangle")
    } else {
        let b = three("base")?;
        let [x, y, z] = b;
        let d = g("/diameter", &a["diameter"]);
        let (plane, at, off) = match a["axis"].as_str().unwrap_or("z") {
            // Planes and their sketch axes: front x = X, y = Y; right x = -Z,
            // y = Y; top x = X, y = -Z.
            "z" => ("front", [x, y], z),
            "x" => ("right", [negated(&z), y], x),
            "y" => ("top", [x, negated(&z)], y),
            o => return Err(format!("axis must be x, y or z, not {o}.")),
        };
        (plane, at, off, [d.clone(), d], g("/height", &a["height"]), "circle")
    };
    let entity = if shape == "rectangle" { json!({ "type": "rectangle", "center": at, "width": size[0], "height": size[1] }) } else { json!({ "type": "circle", "center": at, "diameter": size[0] }) };
    let sk = call(cad, kernel, "create_sketch", &json!({ "plane": plane, "entities": [entity] }))?;
    let sk = brief(&sk);
    let name = sk["created"].as_str().ok_or("The sketch was not made.")?.to_string();
    let cut = flag(a, "cut");
    let mut ex = json!({ "sketch": name, "depth": depth, "cut": cut, "merge": a["merge"].as_bool().unwrap_or(true) });
    // A cut goes against the normal unless reversed; this one goes along it.
    if cut {
        ex["reverse"] = true.into();
    }
    if offset.is_string() || offset.as_f64() != Some(0.0) {
        ex["start_offset"] = offset;
    }
    let v = call(cad, kernel, "extrude", &ex)?;
    let mut v = brief(&v);
    v["sketch"] = name.into();
    if let Some(l) = sk.get("linked") {
        v["linked_sketch"] = l.clone();
    }
    Ok(v)
}

/// A sketch on the face under the positions of a hole, with a point at each.
fn hole_points(cad: &mut Cad, kernel: &mut Kernel, a: Args) -> Result<FeatureId> {
    let mut list: Vec<Value> = a["positions"].as_array().cloned().unwrap_or_default();
    if !a["position"].is_null() {
        list.push(a["position"].clone());
    }
    if list.is_empty() {
        return Err("Give position [x, y, z] on the face, positions, or a sketch with points.".into());
    }
    let mut face: Option<usize> = None;
    let mut at = vec![];
    for p in &list {
        let f = super::pick::face(cad, p)?;
        let info = &cad.out.faces[f];
        if !info.planar {
            return Err(format!("{p} is on a face that is not flat. Holes start on flat faces."));
        }
        // Several faces of one plane will do (a flange split in two by a
        // boss), as the Hole Wizard's sketch takes any point of its plane.
        let f = face.unwrap_or(f);
        let fr = cad.out.faces[f].frame();
        let here = info.frame();
        if here.normal().dot(fr.normal()) < 1.0 - 1e-9 || (here.origin - fr.origin).dot(fr.normal()).abs() > 1e-6 {
            return Err("The positions of one hole command must lie on one face, or on faces of one plane.".into());
        }
        face = Some(f);
        let q = super::pick::point(p).ok_or("A position is [x, y, z].")? - fr.origin;
        at.push(json!({ "type": "point", "at": [round(q.dot(fr.x)), round(q.dot(fr.y))] }));
    }
    let f = face.unwrap();
    let plane = json!({ "face": f });
    let keep = EXPRS.with_borrow(|e| e.clone());
    let made = create_sketch(cad, kernel, &json!({ "plane": plane, "entities": at }));
    EXPRS.with_borrow_mut(|e| *e = keep);
    let v = made?;
    v["id"].as_u64().map(|i| FeatureId(i as u32)).ok_or_else(|| "The sketch for the hole was not made.".into())
}

// ---------------------------------------------------------------------
// Arguments
// ---------------------------------------------------------------------

/// Instances to skip, as the user counts them (from 1), made cells from 0.
fn skips(a: Args, rows: bool) -> Vec<(u32, u32)> {
    let n = |v: &Value| v.as_u64().map(|n| n.saturating_sub(1) as u32);
    a["skip"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|v| if rows { Some((n(&v[0])?, n(&v[1]).unwrap_or(0))) } else { Some((n(v)?, 0)) })
        .filter(|c| *c != (0, 0))
        .collect()
}

fn round(v: f64) -> f64 {
    let r = (v * 1e6).round() / 1e6;
    // No minus before a zero.
    if r == 0.0 { 0.0 } else { r }
}

fn xyz(p: DVec3) -> Value {
    json!(p.to_array().map(round))
}

fn word<'a>(a: Args<'a>, key: &str) -> Result<&'a str> {
    a[key].as_str().ok_or_else(|| format!("{key} must be a text."))
}

fn number(a: Args, key: &str) -> Result<f64> {
    a[key].as_f64().filter(|v| v.abs() < 1e7).ok_or_else(|| format!("{key} must be a number."))
}

fn or(a: Args, key: &str, other: f64) -> Result<f64> {
    if a[key].is_null() { Ok(other) } else { number(a, key) }
}

fn positive(a: Args, key: &str) -> Result<f64> {
    number(a, key).and_then(|v| if v > 1e-6 { Ok(v) } else { Err(format!("{key} must be greater than zero.")) })
}

fn flag(a: Args, key: &str) -> bool {
    a[key].as_bool().unwrap_or(false)
}

fn count(a: Args, key: &str) -> Result<u32> {
    a[key].as_u64().filter(|n| (1..=1000).contains(n)).map(|n| n as u32).ok_or_else(|| format!("{key} must be a whole number from 1 to 1000."))
}

fn place2(v: &Value, what: &str) -> Result<DVec2> {
    let n = |i: usize| v[i].as_f64().filter(|x| x.abs() < 1e7);
    n(0).zip(n(1)).map(|(x, y)| DVec2::new(x, y)).ok_or_else(|| format!("{what} must be [x, y]."))
}

fn spot(a: Args, key: &str) -> Result<Option<DVec3>> {
    if a[key].is_null() {
        return Ok(None);
    }
    let n = |i: usize| a[key][i].as_f64().filter(|x| x.abs() < 1e7).ok_or_else(|| format!("{key} must be [x, y, z]."));
    Ok(Some(DVec3::new(n(0)?, n(1)?, n(2)?)))
}

fn by_name<'a>(cad: &'a Cad, name: &str) -> Result<&'a Feature> {
    cad.doc.features.iter().find(|f| f.name.eq_ignore_ascii_case(name)).ok_or_else(|| format!("There is no feature {name}. See get_state."))
}

fn feature<'a>(cad: &'a Cad, a: Args, key: &str) -> Result<&'a Feature> {
    by_name(cad, word(a, key)?)
}

fn sketch(cad: &Cad, a: Args) -> Result<FeatureId> {
    let f = feature(cad, a, "sketch")?;
    if matches!(f.kind, FeatureKind::Sketch { .. }) { Ok(f.id) } else { Err(format!("{} is not a sketch.", f.name)) }
}

fn features(cad: &Cad, a: Args) -> Result<Vec<FeatureId>> {
    let names = a["features"].as_array().map_or(&[][..], |v| v);
    names.iter().map(|n| by_name(cad, n.as_str().unwrap_or_default()).and_then(|f| if f.kind.is_tool_feature() { Ok(f.id) } else { Err(format!("{} cannot be repeated.", f.name)) })).collect()
}

/// In the parameters of add_feature: indexes of faces, edges and bodies, and
/// names of sketches, features and planes, as the document holds them.
fn resolve_refs(cad: &Cad, v: &mut Value, key: &str) -> Result<()> {
    // A profile of a structural member drawn in a sketch, or a saved one.
    if key == "profile" && v.is_object() && v["own"].is_null() {
        if let Some(name) = v["saved"].as_str() {
            *v = json!(crate::weld_profiles::find(name)?);
            return Ok(());
        }
        if let Some(s) = v["sketch"].as_str() {
            let f = by_name(cad, s)?;
            let k = cad.doc.sketch(f.id).ok_or_else(|| format!("{s} is not a sketch."))?;
            let word = |k: &str, or: &str| v[k].as_str().unwrap_or(or).to_string();
            *v = json!(mendy_document::weld::Profile::drawn(k, &word("folder", "My Profiles"), &word("type", "Profile"), &word("size", s), v["centered"].as_bool().unwrap_or(false))?);
            return Ok(());
        }
    }
    let one = |cad: &Cad, key: &str, x: &Value| -> Result<Option<Value>> {
        let id = |x: &Value| by_name(cad, x.as_str().unwrap_or_default()).map(|f| json!(f.id));
        let body = |x: &Value| {
            let b = x.as_u64().and_then(|i| cad.out.bodies.get(i as usize)).ok_or_else(|| format!("There is no body {x}. See get_state."))?;
            Ok::<Value, String>(json!(BodyMark { center: b.home, volume: b.volume, surface: b.surface }))
        };
        Ok(match key {
            "face" if x.is_u64() || super::pick::point(x).is_some() => Some(json!(face_at(cad, x)?)),
            "edge" if x.is_u64() || super::pick::point(x).is_some() => Some(json!(edge_at(cad, x)?)),
            "faces" if x.is_u64() => Some(json!(face_at(cad, x)?)),
            "edges" if x.is_u64() => Some(json!(edge_at(cad, x)?)),
            "bodies" | "body" | "target" | "tools" if x.is_u64() => Some(body(x)?),
            "sketch" | "sketches" | "sketches2" | "profile" | "path" | "from" | "to" | "curve" | "features" | "guides" | "centerline" | "Sketch" | "Curve" if x.is_string() => Some(id(x)?),
            "plane" | "base" | "neutral" | "boundary" | "Plane" if x.is_string() || x["face"].is_u64() || x["feature"].is_string() => Some(json!(plane(cad, x)?)),
            // Coordinate System: "x", "y" or "z" is that axis; [x, y, z] an edge there.
            "x" | "z" if x.as_str().is_some_and(|a| ["x", "y", "z"].contains(&a.to_lowercase().as_str())) => Some(json!({ "Std": x.as_str().unwrap().to_uppercase() })),
            "x" | "z" if super::pick::point(x).is_some() => Some(json!({ "Edge": edge_at(cad, x)? })),
            // Plane Through: {"Edge": [x, y, z]} is an edge at that point.
            "Edge" if super::pick::point(x).is_some() => Some(json!(edge_at(cad, x)?)),
            "Face" if super::pick::point(x).is_some() => Some(json!(face_at(cad, x)?)),
            "Round" if super::pick::point(x).is_some() => Some(json!(face_at(cad, x)?)),
            _ => None,
        })
    };
    if let Some(n) = one(cad, key, v)? {
        *v = n;
        return Ok(());
    }
    match v {
        Value::Array(list) => {
            for x in list {
                // A list of faces or edges may hold points.
                match key {
                    "faces" if super::pick::point(x).is_some() => *x = json!(face_at(cad, x)?),
                    "edges" if super::pick::point(x).is_some() => *x = json!(edge_at(cad, x)?),
                    _ => resolve_refs(cad, x, key)?,
                }
            }
        }
        Value::Object(map) => {
            for (k, x) in map.iter_mut() {
                resolve_refs(cad, x, k)?;
            }
        }
        _ => {}
    }
    Ok(())
}

/// A face: a point on it [x, y, z] (it snaps to the nearest face), or its index.
fn face_at(cad: &Cad, v: &Value) -> Result<FaceRef> {
    Ok(cad.out.faces[super::pick::face(cad, v)?].face_ref())
}

/// An edge: a point on it [x, y, z] (it snaps to the nearest edge), or its index.
fn edge_at(cad: &Cad, v: &Value) -> Result<EdgeRef> {
    Ok(cad.out.edges[super::pick::edge(cad, v)?].edge_ref())
}

fn all_of<T>(cad: &Cad, v: &Value, f: fn(&Cad, &Value) -> Result<T>) -> Result<Vec<T>> {
    v.as_array().map_or(&[][..], |v| v).iter().map(|x| f(cad, x)).collect()
}

fn std_plane(v: &Value) -> Option<StdPlane> {
    match v.as_str()?.to_lowercase().trim_end_matches(" plane") {
        "front" => Some(StdPlane::Front),
        "top" => Some(StdPlane::Top),
        "right" => Some(StdPlane::Right),
        _ => None,
    }
}

pub fn plane(cad: &Cad, v: &Value) -> Result<PlaneRef> {
    if let Some(p) = std_plane(v) {
        return Ok(PlaneRef::Std(p));
    }
    if !v["face"].is_null() {
        let f = &cad.out.faces[super::pick::face(cad, &v["face"])?];
        return if f.planar { Ok(PlaneRef::Face(f.face_ref())) } else { Err("That face is not flat.".into()) };
    }
    let f = by_name(cad, v["feature"].as_str().or(v.as_str()).unwrap_or_default())?;
    if f.kind.is_plane() { Ok(PlaneRef::Feature(f.id)) } else { Err(format!("{} is not a plane.", f.name)) }
}

/// What an extrusion can end at: a plane, or a flat or round face.
fn end_surface(cad: &Cad, v: &Value) -> Result<PlaneRef> {
    if !v["face"].is_null() {
        let f = &cad.out.faces[super::pick::face(cad, &v["face"])?];
        if f.ball.is_some() || f.axis.is_some() && !f.cone {
            return Ok(PlaneRef::Face(f.face_ref()));
        }
    }
    plane(cad, v)
}

fn axis(cad: &Cad, v: &Value) -> Result<AxisRef> {
    match v.as_str().map(str::to_lowercase).as_deref() {
        Some("x") => return Ok(AxisRef::Std(StdAxis::X)),
        Some("y") => return Ok(AxisRef::Std(StdAxis::Y)),
        Some("z") => return Ok(AxisRef::Std(StdAxis::Z)),
        _ => {}
    }
    if !v["edge"].is_null() {
        return Ok(AxisRef::Edge(edge_at(cad, &v["edge"])?));
    }
    if !v["face"].is_null() {
        return Ok(AxisRef::Face(face_at(cad, &v["face"])?));
    }
    Err("A direction is \"x\", \"y\", \"z\", {\"edge\": [x, y, z] on it, or index} or {\"face\": [x, y, z] on it, or index}.".into())
}

fn view(a: Args) -> Result<StdView> {
    Ok(match a["view"].as_str().unwrap_or("isometric") {
        "front" => StdView::Front,
        "back" => StdView::Back,
        "left" => StdView::Left,
        "right" => StdView::Right,
        "top" => StdView::Top,
        "bottom" => StdView::Bottom,
        "isometric" => StdView::Isometric,
        "trimetric" => StdView::Trimetric,
        v => return Err(format!("There is no view {v}.")),
    })
}

fn path(a: Args, ext: &[&str]) -> Result<PathBuf> {
    let p = PathBuf::from(word(a, "path")?);
    if !p.is_absolute() {
        return Err("The path must be absolute.".into());
    }
    let e = p.extension().and_then(|e| e.to_str()).unwrap_or_default().to_lowercase();
    if ext.contains(&e.as_str()) { Ok(p) } else { Err(format!("The file must end in .{}.", ext.join(" or ."))) }
}

fn may_write(p: &Path, own: Option<&Path>, a: Args) -> Result<()> {
    if p.exists() && own != Some(p) && !flag(a, "overwrite") {
        return Err(format!("{} exists already. Give overwrite: true to replace it, if the user wants that.", p.display()));
    }
    Ok(())
}

/// Is there work the user has not saved?
pub fn unsaved(cad: &Cad) -> bool {
    cad.dirty_file || cad.drawing.as_ref().is_some_and(|d| d.dirty) || cad.asm.as_ref().is_some_and(|x| x.unsaved())
}

/// Not at the cost of what the user has not saved.
fn keep_work(cad: &Cad, a: Args) -> Result<()> {
    if unsaved(cad) && !flag(a, "discard_changes") {
        return Err("The open document has unsaved changes. Save it, or ask the user and give discard_changes: true.".into());
    }
    Ok(())
}

/// Changes of a JSON value, into it.
fn merge(to: &mut Value, from: &Value) {
    match (to, from) {
        (Value::Object(t), Value::Object(f)) => {
            for (k, v) in f {
                merge(t.entry(k).or_insert(Value::Null), v);
            }
        }
        (t, f) => *t = f.clone(),
    }
}

fn component(cad: &Cad, name: &str) -> Result<u32> {
    let a = &cad.asm.as_ref().ok_or("No assembly is open.")?.a;
    a.comps.iter().find(|c| a.comp_name(c.id).eq_ignore_ascii_case(name)).map(|c| c.id).ok_or_else(|| format!("There is no component {name}. See get_state."))
}

/// The dimensions and the Bill of Materials of make_drawing, once its views
/// are there, and its answer. `fresh`: the sheet is new.
pub fn annotated(cad: &mut Cad, kernel: &mut Kernel, a: Args, fresh: bool, note: Option<String>) -> Value {
    let n = if a["dimensions"] == false || cad.in_assembly() { 0 } else { crate::drawing::put_dimensions(cad, kernel) };
    let bom = a["bill_of_materials"] == true && cad.in_drawing;
    // On a new sheet the views make room for the table; on one that
    // was there they stay as the user put them.
    let balloons = a["balloons"] != false;
    let (own, without) = if bom && fresh && a["dimension_views"].is_null() && n == 0 {
        crate::drawing::bill_of_materials_fitted(cad, kernel, a["paper"].is_null(), balloons)
    } else {
        (None, if bom { crate::drawing::bill_of_materials(cad, kernel, balloons) } else { 0 })
    };
    let balloons = (without > 0).then(|| format!("Left out: {without} of them have no room on this sheet. Use a larger paper, or a view of a part of the assembly."));
    let rows = if bom { crate::drawing::bom_rows(cad) } else { vec![] };
    json!({ "ok": true, "note": note, "dimensions_added": n, "bill_of_materials_on": own, "balloons": balloons, "bill_of_materials": rows.iter().map(|r| json!({ "item": r[0], "part_number": r[1], "description": r[2], "material": r[3], "quantity": r[4] })).collect::<Vec<_>>(), "drawing": crate::drawing::ai::summary(cad), "hint": "render_view shows the sheet." })
}

/// What Interference Detection found, for its answer.
pub fn overlaps(cad: &Cad, v: &[mendy_kernel::extra::Clash]) -> Value {
    // Like a fasteners folder: a screw is drawn at its full size, a tapped
    // hole at the tap drill's.
    let (fasteners, others): (Vec<_>, Vec<_>) = v.iter().filter(|c| !cad.one_component(c.a, c.b)).partition(|c| cad.is_fastener(c.a) || cad.is_fastener(c.b));
    let list = |v: &[&mendy_kernel::extra::Clash]| v.iter().map(|c| json!({ "a": cad.body_name(c.a), "b": cad.body_name(c.b), "volume_mm3": round(c.volume), "center": xyz(c.center), "box": [xyz(c.lo), xyz(c.hi)] })).collect::<Vec<_>>();
    json!({ "overlaps": list(&others), "fasteners": list(&fasteners), "note": "fasteners: overlaps of screws, nuts, washers and pins from the Toolbox, as in tapped holes; overlaps: the others. center and box: where the overlap is." })
}

/// An answer in the form of the tools.
pub fn told(v: Value) -> Value {
    text(v.to_string())
}

/// Where a plane of a component is now: {"component": .., "plane": ..}.
pub fn component_plane(cad: &Cad, p: &Value) -> Result<mendy_document::Frame> {
    let (c, s) = (component(cad, word(p, "component")?)?, std_plane(&p["plane"]).ok_or("plane must be front, top or right.")?);
    Ok(cad.asm.as_ref().and_then(|x| x.plane_frame(c, s)).ok_or("That component is not shown.")?)
}

/// A tool for sketches, on those of the assembly itself: they come to the
/// front, as they do when the user draws one, and the assembly after it.
fn in_layout(cad: &mut Cad, kernel: &mut Kernel, tool: &str, a: Args) -> Result<Value> {
    use crate::assembly::layout;
    let mut a = a.clone();
    // On a flat face or a plane of a component: where that is now.
    let p = &a["plane"];
    let place = if tool != "create_sketch" {
        None
    } else if !p["face"].is_null() {
        let f = &cad.out.faces[super::pick::face(cad, &p["face"])?];
        if !f.planar {
            return Err("That face is not flat.".into());
        }
        Some((f.center, f.normal))
    } else if !p["component"].is_null() {
        let f = component_plane(cad, p)?;
        Some((f.origin, f.normal()))
    } else {
        None
    };
    if !layout::open(cad) {
        return Err("The assembly is busy.".into());
    }
    let before = cad.doc.clone();
    if let Some((c, n)) = place {
        cad.checkpoint();
        let id = commands::plane_at(cad, c, n);
        a["plane"] = json!({ "feature": cad.feature_name(id) });
    }
    let done = call(cad, kernel, tool, &a);
    if done.is_err() {
        cad.doc = before;
        cad.undo.clear();
    }
    layout::close(cad);
    cad.needs_rebuild = true;
    commands::rebuild(cad, kernel);
    let answer = done?;
    // (The answer is JSON in a text. What it says of bodies is of a part.)
    let Some(mut v) = answer["content"][0]["text"].as_str().and_then(|t| serde_json::from_str::<Value>(t).ok()).filter(|v| v.is_object()) else { return Ok(answer) };
    if let Some(m) = v.as_object_mut() {
        ["bodies", "volume_mm3", "bounding_box"].iter().for_each(|k| drop(m.remove(*k)));
    }
    if let Some(x) = &cad.asm {
        let bad: Vec<Value> = x.a.mates.iter().filter_map(|m| Some(json!({ "name": m.name, "error": x.error(m.id)? }))).collect();
        if !bad.is_empty() {
            v["mates_with_errors"] = bad.into();
        }
    }
    Ok(text(v.to_string()))
}

fn mate_part(cad: &Cad, v: &Value) -> Result<Sel> {
    // A line, circle or point of a sketch of the assembly itself.
    if let Some(n) = v["sketch"].as_str() {
        let id = by_name(cad, n)?.id;
        let sk = cad.doc.sketch(id).ok_or_else(|| format!("{n} is not a sketch."))?;
        let number = |key: &str| {
            let mut x = v[key].clone();
            named_ids(&mut x);
            x.as_u64().map(|x| x as usize)
        };
        return match (number("point"), number("entity")) {
            (Some(p), _) if sk.points.get(p).is_some_and(|x| !x.deleted) => Ok(Sel::SketchPoint(id, p)),
            (None, Some(e)) if sk.entities.get(e).is_some_and(|x| !x.deleted) => Ok(Sel::SketchLine(id, e)),
            _ => Err(format!("Give an entity (\"e0\") or a point (\"p1\") of {n}; get_feature lists them.")),
        };
    }
    if !v["face"].is_null() {
        return Ok(Sel::Face(super::pick::face(cad, &v["face"])?));
    }
    if !v["edge"].is_null() {
        return Ok(Sel::Edge(super::pick::edge(cad, &v["edge"])?));
    }
    let p = if v["plane"].is_null() { None } else { Some(std_plane(&v["plane"]).ok_or("plane must be front, top or right.")?) };
    if let (Some(c), Some(n)) = (v["component"].as_str(), v["coordinate_system"].as_str()) {
        let c = component(cad, c)?;
        return cad.asm.as_ref().and_then(|a| a.system(c, n)).ok_or(format!("There is no coordinate system {n} in that component."));
    }
    match (v["component"].as_str(), p) {
        (Some(c), Some(p)) => Ok(Sel::CompPlane(component(cad, c)?, p)),
        (Some(c), None) => Ok(Sel::CompOrigin(component(cad, c)?)),
        (None, Some(p)) => Ok(Sel::Plane(p)),
        (None, None) => Err("Give a face, an edge, or a component and one of its planes.".into()),
    }
}

// ---------------------------------------------------------------------
// Looking
// ---------------------------------------------------------------------

pub fn state(cad: &Cad) -> Value {
    if cad.home {
        return json!({ "document": null, "hint": "No document is open. Use new_document or open_document." });
    }
    let kind = if cad.in_drawing { "drawing" } else if cad.in_assembly() { "assembly" } else { "part" };
    let mut v = json!({
        "document": cad.doc.name,
        "kind": kind,
        "path": cad.path,
        "unsaved_changes": cad.dirty_file,
        "shown_in": format!("{} and {}; but tools always use mm", cad.units().length.name(), cad.units().mass.name()),
        "features": cad.doc.features.iter().map(|f| {
            let mut x = json!({ "name": f.name, "id": f.id, "type": f.kind.base_name() });
            if f.suppressed { x["suppressed"] = true.into(); }
            if let Some(e) = cad.out.errors.get(&f.id) { x["error"] = e.clone().into(); }
            if let FeatureKind::Sketch { sketch, .. } = &f.kind {
                x["state"] = match sketch.state() {
                    DefinitionState::UnderDefined => "under defined",
                    DefinitionState::FullyDefined => "fully defined",
                    DefinitionState::OverDefined => "over defined",
                }.into();
            }
            x
        }).collect::<Vec<_>>(),
        "bodies": cad.out.bodies.iter().enumerate().map(|(i, b)| json!({ "index": i, "name": cad.body_name(i), "volume_mm3": round(b.volume), "center": xyz(b.center), "surface": b.surface, "hidden": cad.body_hidden(i) })).collect::<Vec<_>>(),
        "bounding_box": cad.out.bbox.map(|(a, b)| json!([xyz(a), xyz(b)])),
        "material": cad.doc.material,
        "user_selection": cad.selection.iter().filter_map(|s| match s {
            Sel::Face(i) => Some(json!({ "face": i })),
            Sel::Edge(i) => Some(json!({ "edge": i })),
            Sel::Body(i) => Some(json!({ "body": i })),
            Sel::Feature(id) => Some(json!({ "feature": cad.feature_name(*id) })),
            Sel::Plane(p) => Some(json!({ "plane": p.name() })),
            _ => None,
        }).collect::<Vec<_>>(),
        "user_is_busy": blocked(cad, "").is_some(),
    });
    if let Some(a) = cad.asm.as_ref().filter(|_| cad.in_assembly()) {
        v["components"] = a.a.comps.iter().map(|c| json!({ "ports": port_list(&crate::plugins::edit::ports(&a.a, c)), "name": a.a.comp_name(c.id), "position": xyz(c.pose.t), "group": c.group, "fixed": c.fixed, "hidden": c.hidden, "suppressed": c.suppressed, "fully_defined": a.is_defined(c.id), "file": a.a.slot(c.part).and_then(|s| s.path.clone()) })).collect();
        if !a.a.patterns.is_empty() {
            v["component_patterns"] = a.a.patterns.iter().map(|p| json!({ "name": p.name, "of": p.seeds.iter().map(|s| a.a.comp_name(*s)).collect::<Vec<_>>(), "count": p.count, "error": a.error(p.id) })).collect();
        }
        v["mates"] = a.a.mates.iter().map(|m| json!({ "name": m.name, "kind": m.kind.label(), "value": m.kind.has_value().then_some(m.value), "error": a.error(m.id) })).collect();
    }
    if !cad.in_assembly() && !cad.doc.ports.is_empty() {
        v["ports"] = port_list(&cad.doc.ports);
    }
    let made = crate::plugins::feature::told(cad);
    if !made.is_empty() {
        v["plugin_features"] = made.into();
    }
    let cut = crate::weld_ui::cut_list(cad);
    if !cut.is_empty() {
        v["cut_list"] = cut.iter().enumerate().map(|(n, c)| json!({ "item": n + 1, "qty": c.qty(), "description": c.description, "length_mm": (c.length > 0.0).then_some(round(c.length)) })).collect();
    }
    v
}

/// Ports as get_state tells them; null for none.
fn port_list(all: &[mendy_document::plugin::Port]) -> Value {
    if all.is_empty() {
        return Value::Null;
    }
    all.iter().map(|p| json!({ "name": p.name, "at": xyz(DVec3::from_array(p.at)), "direction": xyz(DVec3::from_array(p.direction)), "size": p.size, "kind": p.kind, "depth": p.depth })).collect::<Vec<_>>().into()
}

/// Something the user can pick: its name for them, and what it is for an AI.
pub fn describe(cad: &Cad, s: &Sel) -> (String, Value) {
    let comp = |c: &u32| cad.asm.as_ref().map(|a| a.a.comp_name(*c)).unwrap_or_default();
    let sketch = || cad.sketch.as_ref().map(|s| cad.feature_name(s.feature)).unwrap_or_default();
    match s {
        Sel::Face(i) => (format!("Face<{}>", i + 1), cad.out.faces.get(*i).map_or(Value::Null, |f| json!({ "face": face(cad, *i, f) }))),
        Sel::Edge(i) => (format!("Edge<{}>", i + 1), cad.out.edges.get(*i).map_or(Value::Null, |e| json!({ "edge": edge(cad, *i, e) }))),
        Sel::Body(i) => (cad.body_name(*i), json!({ "body": i, "name": cad.body_name(*i) })),
        Sel::Feature(id) => (cad.feature_name(*id), json!({ "feature": cad.feature_name(*id) })),
        Sel::SketchLine(f, e) => (format!("Line{} of {}", e + 1, cad.feature_name(*f)), json!({ "sketch": cad.feature_name(*f), "entity": e })),
        Sel::SketchPoint(f, p) => (format!("Point{} of {}", p + 1, cad.feature_name(*f)), json!({ "sketch": cad.feature_name(*f), "point": p })),
        Sel::Plane(p) => (p.name().into(), json!({ "plane": p.name() })),
        Sel::Origin => ("Origin".into(), json!("origin")),
        Sel::SkEntity(e) => (format!("Entity{} of {}", e + 1, sketch()), json!({ "sketch": sketch(), "entity": e })),
        Sel::SkPoint(p) => (format!("Point{} of {}", p + 1, sketch()), json!({ "sketch": sketch(), "point": p })),
        Sel::SkConstraint(c) => (format!("Relation or dimension of {}", sketch()), json!({ "sketch": sketch(), "relation": c })),
        Sel::Comp(c) => (comp(c), json!({ "component": comp(c) })),
        Sel::CompPlane(c, p) => (format!("{} of {}", p.name(), comp(c)), json!({ "component": comp(c), "plane": p.name() })),
        Sel::CompOrigin(c) => (format!("Origin of {}", comp(c)), json!({ "component": comp(c), "point": "origin" })),
        Sel::CompFeature(c, f) => {
            let n = cad.asm.as_ref().and_then(|a| a.a.comp(*c).and_then(|x| a.a.slot(x.part)).and_then(|s| s.doc.get(*f).map(|x| x.name.clone()))).unwrap_or_default();
            (format!("{n} of {}", comp(c)), json!({ "component": comp(c), "feature": n }))
        }
        Sel::Mate(m) => {
            let n = cad.asm.as_ref().and_then(|a| a.a.mates.iter().find(|x| x.id == *m)).map(|m| m.name.clone()).unwrap_or_default();
            (n.clone(), json!({ "mate": n }))
        }
        Sel::CompPattern(p) => {
            let n = cad.asm.as_ref().and_then(|a| a.a.patterns.iter().find(|x| x.id == *p)).map(|p| p.name.clone()).unwrap_or_default();
            (n.clone(), json!({ "component_pattern": n }))
        }
    }
}

fn face(cad: &Cad, i: usize, f: &mendy_kernel::FaceInfo) -> Value {
    let kind = match (f.planar, f.axis.is_some(), f.ball.is_some()) {
        (true, ..) => "plane",
        // Cones have a radius, too, but not the same one everywhere.
        (_, true, _) => "cylinder",
        (_, _, true) => "sphere",
        _ => "surface",
    };
    let mut v = json!({ "index": i, "kind": kind, "center": xyz(f.center), "area": round(f.area), "body": f.solid });
    if f.planar {
        let fr = f.frame();
        v["normal"] = xyz(f.normal);
        v["sketch_origin"] = xyz(fr.origin);
        v["sketch_x"] = xyz(fr.x);
        v["sketch_y"] = xyz(fr.y);
    }
    if let Some(r) = f.radius {
        v["radius"] = round(r).into();
    }
    if let Some((o, d)) = f.axis {
        v["axis_point"] = xyz(o);
        v["axis"] = xyz(d);
    }
    if let Some(l) = cad.out.labels.get(f.solid) {
        v["component"] = l.name.clone().into();
    }
    v
}

fn faces(cad: &Cad, a: Args) -> Value {
    let only = a["body"].as_u64().map(|b| b as usize);
    let radius = a["radius"].as_f64();
    let mut list: Vec<Value> = cad
        .out
        .faces
        .iter()
        .enumerate()
        .filter(|(_, f)| only.is_none_or(|b| f.solid == b) && of_component(cad, a, f.solid))
        .map(|(i, f)| face(cad, i, f))
        .filter(|v| a["kind"].as_str().is_none_or(|k| v["kind"] == k))
        .filter(|v| radius.is_none_or(|r| v["radius"].as_f64().is_some_and(|x| (x - r).abs() <= 0.01_f64.max(r * 1e-6))))
        .collect();
    // Nearest first: big parts have more faces than are listed. How far
    // the face itself is, not its centre: a point on a big face is nearer
    // to it than to a small one beside it.
    if let Some(p) = super::pick::point(&a["near"]) {
        let far = super::pick::face_distances(cad, p);
        let d = |v: &Value| {
            let on = v["index"].as_u64().and_then(|i| far.get(i as usize)).copied().unwrap_or(f64::MAX);
            (on, super::pick::point(&v["center"]).map_or(f64::INFINITY, |c| c.distance(p)))
        };
        list.sort_by(|x, y| {
            let (a, b) = (d(x), d(y));
            a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1))
        });
    }
    cut(list, "faces")
}

/// Answers must stay of a size that can be read.
fn cut(mut list: Vec<Value>, name: &str) -> Value {
    let all = list.len();
    list.truncate(400);
    let mut v = json!({ "count": all });
    if all > list.len() {
        v["note"] = format!("Only {} of {all} are listed. Narrow it: body, component, kind, radius, or near [x, y, z] (nearest first).", list.len()).into();
    }
    v[name] = list.into();
    v
}

fn edge(cad: &Cad, i: usize, e: &mendy_kernel::EdgeInfo) -> Value {
    let _ = cad;
    let r = e.edge_ref();
    let len = e.length();
    let mut v = json!({ "index": i, "from": xyz(r.a), "to": xyz(r.b), "middle": xyz(r.mid), "length": round(len), "body": e.solid });
    if (r.a.distance(r.b) - len).abs() < 1e-6 * len.max(1.0) {
        v["kind"] = "line".into();
    } else if let Some((c, radius)) = crate::evaluate::circle(e) {
        v["kind"] = "circle".into();
        v["center"] = xyz(c);
        v["radius"] = round(radius).into();
    } else {
        v["kind"] = "curve".into();
    }
    v
}

/// What measure is given: a face, an edge or a point.
#[derive(Clone, Copy)]
enum Spot {
    Face(usize),
    Edge(usize),
    Point(DVec3),
}

fn measured(cad: &Cad, v: &Value) -> Result<Spot> {
    if !v["face"].is_null() {
        return Ok(Spot::Face(super::pick::face(cad, &v["face"])?));
    }
    if !v["edge"].is_null() {
        return Ok(Spot::Edge(super::pick::edge(cad, &v["edge"])?));
    }
    super::pick::point(&v["point"]).or_else(|| super::pick::point(v)).map(Spot::Point).ok_or_else(|| "Give {\"face\": [x, y, z]}, {\"edge\": [x, y, z]} or {\"point\": [x, y, z]}.".into())
}

/// The measure tool: one face or edge, or the distances and the angle
/// between two of them or points, as Evaluate > Measure shows them.
fn measure(cad: &Cad, a: Args) -> Result<Value> {
    if cad.out.faces.is_empty() && cad.out.edges.is_empty() {
        return Err("There is no model to measure.".into());
    }
    let one = measured(cad, &a["a"])?;
    let two = if a["b"].is_null() { None } else { Some(measured(cad, &a["b"])?) };
    let about = |s: Spot| -> Value {
        match s {
            Spot::Face(i) => {
                let f = &cad.out.faces[i];
                let mut v = face(cad, i, f);
                if let Some(r) = f.radius.filter(|_| f.axis.is_some() || f.ball.is_some()) {
                    v["diameter"] = round(2.0 * r).into();
                }
                v
            }
            Spot::Edge(i) => {
                let mut v = edge(cad, i, &cad.out.edges[i]);
                if let Some(r) = v["radius"].as_f64() {
                    v["diameter"] = round(2.0 * r).into();
                }
                v
            }
            Spot::Point(p) => json!({ "point": xyz(p) }),
        }
    };
    let mut out = json!({ "a": about(one) });
    let Some(two) = two else { return Ok(out) };
    out["b"] = about(two);
    // The smallest distance, from the triangles and lines shown.
    let shape = |s: Spot| match s {
        Spot::Point(p) => Some((vec![p], vec![[p, p, p]])),
        Spot::Face(i) => crate::evaluate::shape_of(cad, &Sel::Face(i)),
        Spot::Edge(i) => crate::evaluate::shape_of(cad, &Sel::Edge(i)),
    };
    if let (Some(x), Some(y)) = (shape(one), shape(two)) {
        if let Some(d) = crate::evaluate::nearest(&x, &y).filter(|d| d.is_finite()) {
            out["distance"] = round(d).into();
        }
    }
    // Flat faces by their normals, straight edges by their directions.
    let flat = |s: Spot| match s {
        Spot::Face(i) => cad.out.faces.get(i).filter(|f| f.planar).map(|f| (f.center, f.normal.normalize_or_zero())),
        _ => None,
    };
    let line = |s: Spot| match s {
        Spot::Edge(i) => {
            let e = cad.out.edges.get(i)?;
            let r = e.edge_ref();
            let len = e.length();
            ((r.a.distance(r.b) - len).abs() < 1e-6 * len.max(1.0) && len > 0.0).then(|| (r.a, (r.b - r.a).normalize_or_zero()))
        }
        _ => None,
    };
    let pair = match (flat(one), flat(two)) {
        (Some(x), Some(y)) => Some((x, y, true)),
        _ => match (line(one), line(two)) {
            (Some(x), Some(y)) => Some((x, y, false)),
            _ => None,
        },
    };
    if let Some(((p, n), (q, m), planes)) = pair {
        if n.cross(m).length() < 1e-6 {
            let w = q - p;
            out["normal_distance"] = round(if planes { w.dot(n).abs() } else { (w - n * w.dot(n)).length() }).into();
        } else {
            let c = if planes { n.dot(m) } else { n.dot(m).abs() };
            out["angle_deg"] = round(c.clamp(-1.0, 1.0).acos().to_degrees()).into();
        }
    }
    // Round faces with parallel axes: how far apart the axes are.
    let axis = |s: Spot| match s {
        Spot::Face(i) => cad.out.faces.get(i).and_then(|f| f.axis).map(|(o, d)| (o, d.normalize_or_zero())),
        _ => None,
    };
    if let (Some((o1, d1)), Some((o2, d2))) = (axis(one), axis(two)) {
        if d1.cross(d2).length() < 1e-6 {
            let w = o2 - o1;
            out["axis_distance"] = round((w - d1 * w.dot(d1)).length()).into();
        } else {
            out["axis_angle_deg"] = round(d1.dot(d2).abs().clamp(0.0, 1.0).acos().to_degrees()).into();
        }
    }
    // Centers of circles, and points.
    let center = |s: Spot| match s {
        Spot::Point(p) => Some(p),
        Spot::Edge(i) => cad.out.edges.get(i).and_then(crate::evaluate::circle).map(|c| c.0),
        _ => None,
    };
    if let (Some(p), Some(q)) = (center(one), center(two)) {
        out["center_distance"] = round(p.distance(q)).into();
        out["delta"] = xyz(q - p);
    }
    Ok(out)
}

fn edges(cad: &Cad, a: Args) -> Value {
    let only = a["body"].as_u64().map(|b| b as usize);
    let around = if a["face"].is_null() { None } else { super::pick::face(cad, &a["face"]).ok().map(|i| cad.out.faces[i].edges.clone()) };
    let list: Vec<Value> = cad
        .out
        .edges
        .iter()
        .enumerate()
        .filter(|(i, e)| only.is_none_or(|b| e.solid == b) && around.as_ref().is_none_or(|v| v.contains(i)) && of_component(cad, a, e.solid))
        .map(|(i, e)| edge(cad, i, e))
        .filter(|v| a["kind"].as_str().is_none_or(|k| v["kind"] == k))
        .collect();
    cut(list, "edges")
}

/// Whether a body belongs to the component asked for (`component`), if any.
fn of_component(cad: &Cad, a: Args, body: usize) -> bool {
    a["component"].as_str().is_none_or(|c| cad.out.labels.get(body).is_some_and(|l| l.name.eq_ignore_ascii_case(c)))
}

fn mass(cad: &Cad, kernel: &Kernel) -> Value {
    let all = kernel.body_props();
    let vol: f64 = all.iter().map(|b| b.volume).sum();
    let area: f64 = all.iter().map(|b| b.area).sum();
    let known = !all.is_empty() && (0..all.len()).all(|i| cad.density(i).is_some());
    let weight = |i: usize| all[i].volume * if known { cad.density(i).unwrap_or(0.0) * 1e-6 } else { 1.0 };
    let total: f64 = (0..all.len()).map(weight).sum();
    let center = (0..all.len()).map(|i| all[i].center * weight(i)).sum::<DVec3>() / total.max(1e-12);
    json!({ "volume_mm3": round(vol), "area_mm2": round(area), "mass_g": known.then(|| round(total)), "center_of_mass": xyz(center), "bounding_box": cad.out.bbox.map(|(a, b)| json!([xyz(a), xyz(b)])), "bodies": all.len(), "note": (!known).then_some("No material is set, so there is no mass. See set_appearance.") })
}

/// What a picture shows, and from where.
fn shot(cad: &Cad, a: Args) -> Result<crate::recent::Shot> {
    let view: Quat = match spot(a, "from")? {
        None => view(a)?.rotation(),
        Some(d) if d.length() < 1e-9 => return Err("from must point from the model to the eye, as [1, 0.5, 1].".into()),
        // (Straight up or down, as the views Top and Bottom.)
        Some(d) if d.x.hypot(d.z) < 1e-6 * d.length() => if d.y > 0.0 { StdView::Top } else { StdView::Bottom }.rotation(),
        Some(d) => crate::camera::from_side(d.normalize().as_vec3()),
    };
    let mut bodies: Vec<usize> = vec![];
    for b in a["bodies"].as_array().into_iter().flatten() {
        bodies.push(b.as_u64().map(|b| b as usize).filter(|b| *b < cad.out.bodies.len()).ok_or("There is no such body. See get_state.")?);
    }
    for c in names(a, "components")? {
        let id = component(cad, c)?;
        bodies.extend(cad.asm.iter().flat_map(|x| x.bodies_of(id)));
    }
    let area = match a["box"].as_array() {
        None => None,
        Some(b) if b.len() == 2 => {
            let at = |i: usize| -> Result<DVec3> { spot(&json!({ "box": b[i] }), "box")?.ok_or_else(|| "box must be [[x, y, z], [x, y, z]].".into()) };
            let (p, q) = (at(0)?, at(1)?);
            Some((p.min(q), p.max(q)))
        }
        Some(_) => return Err("box must be [[x, y, z], [x, y, z]].".into()),
    };
    let asked = !bodies.is_empty();
    if flag(a, "alone") && !asked {
        return Err("alone needs components or bodies.".into());
    }
    if asked && bodies.iter().all(|b| cad.body_hidden(*b)) {
        return Err("Those are hidden: nothing of them can be seen.".into());
    }
    Ok(crate::recent::Shot { view, area, bodies: asked.then_some(bodies), alone: flag(a, "alone") })
}

/// A list of names; none when it is left out.
fn names<'a>(a: Args<'a>, key: &str) -> Result<Vec<&'a str>> {
    match &a[key] {
        Value::Null => Ok(vec![]),
        Value::String(s) => Ok(vec![s.as_str()]),
        Value::Array(v) => v.iter().map(|x| x.as_str().ok_or_else(|| format!("{key} must be a list of names."))).collect(),
        _ => Err(format!("{key} must be a list of names.")),
    }
}

fn render(cad: &mut Cad, kernel: &Kernel, a: Args) -> Result<Value> {
    let size = |k: &str, d: u64, most: u64| a[k].as_u64().unwrap_or(d).clamp(64, most) as usize;
    let (w, h) = (size("width", 800, 1600), size("height", 600, 1200));
    let px = if cad.in_drawing {
        let page = crate::drawing::front_page(cad, kernel).ok_or("There is no drawing.")?;
        crate::recent::sheet(&page, w, h)
    } else {
        let shot = shot(cad, a)?;
        // Appearances set since the last frame (or with no window at all)
        // are found again, so the picture shows them.
        crate::looks::resolve(cad);
        crate::recent::draw(cad, &shot, w, h, &[], None)
    };
    Ok(json!({ "content": [{ "type": "image", "data": png::base64(&png::encode(w, h, &px)), "mimeType": "image/png" }] }))
}

// ---------------------------------------------------------------------
// Files
// ---------------------------------------------------------------------

fn save(cad: &mut Cad, a: Args) -> Result<Value> {
    let ext = if cad.in_drawing { mendy_document::files::DRAWINGS } else if cad.in_assembly() { mendy_document::files::ASSEMBLIES } else { mendy_document::files::PARTS };
    let own = if cad.in_drawing { cad.drawing.as_ref().and_then(|d| d.path.clone()) } else { cad.path.clone() };
    let to = if a["path"].is_null() {
        own.clone().ok_or_else(|| format!("This document has no file yet: give the path of a .{} file.", ext[0]))?
    } else {
        path(a, ext)?
    };
    may_write(&to, own.as_deref(), a)?;
    if cad.in_drawing {
        // It leads to its model, so that must have a file.
        if cad.path.is_none() {
            return Err("Save the model first: use back_to_model, then save_document.".into());
        }
        if let Some(d) = &mut cad.drawing {
            d.path = Some(to.clone());
        }
        crate::drawing::save(cad, false);
        if cad.drawing.as_ref().is_some_and(|d| d.dirty) {
            return Err(cad.status.clone());
        }
    } else {
        let old = cad.path.replace(to.clone());
        commands::save_doc(cad, false);
        if cad.dirty_file || !to.exists() {
            cad.path = old;
            return Err(cad.status.clone());
        }
    }
    Ok(json!({ "saved": to }))
}

fn export(cad: &mut Cad, kernel: &Kernel, a: Args) -> Result<Value> {
    let to = path(a, &["step", "stp", "stl", "obj", "3mf", "ifc", "glb", "pdf", "dxf"])?;
    may_write(&to, None, a)?;
    match to.extension().and_then(|e| e.to_str()).unwrap_or_default().to_lowercase().as_str() {
        e @ ("pdf" | "dxf") => {
            if e == "dxf" && !cad.in_drawing && !cad.in_assembly() && kernel.has_sheet() {
                let flat = commands::flat_dxf(&kernel.flat_pattern()?);
                std::fs::write(&to, flat).map_err(|e| e.to_string())?;
                return Ok(json!({ "exported": to, "what": "flat pattern" }));
            }
            if !cad.in_drawing {
                return Err("A drawing must be in front for that. See make_drawing.".into());
            }
            crate::drawing::write(cad, kernel, &to, e == "pdf")?;
        }
        e => {
            if kernel.body_count() == 0 {
                return Err("There is no solid body to export.".into());
            }
            let _ = e;
            let f = commands::Format::of_path(&to).ok_or("Unknown file type.")?;
            std::fs::write(&to, commands::export_bytes(cad, kernel, f)?).map_err(|e| e.to_string())?;
        }
    }
    Ok(json!({ "exported": to }))
}

// ---------------------------------------------------------------------
// Sketches
// ---------------------------------------------------------------------

struct Pen {
    s: Sketch,
    made: Vec<Value>,
    /// Dimensions of concentric circles should not lie on one line.
    turn: usize,
    /// Arguments given as expressions (JSON pointers): their dimensions are
    /// linked to them, places get dimensions from the origin.
    want: Vec<String>,
    /// The dimension each argument of the item being drawn made.
    dims: serde_json::Map<String, Value>,
    halved: Vec<&'static str>,
}

impl Pen {
    /// A point there: the one there is, if there is one.
    fn point(&mut self, p: DVec2) -> PointId {
        match self.s.points.iter().position(|q| !q.deleted && q.pos.distance(p) < 1e-6) {
            Some(i) => i,
            None => self.s.add_point(p),
        }
    }

    fn line(&mut self, a: DVec2, b: DVec2, construction: bool) -> Result<usize> {
        let (x, y) = (self.point(a), self.point(b));
        if x == y {
            return Err("A line has no length.".into());
        }
        Ok(self.s.add_line(x, y, construction))
    }

    fn dim(&mut self, c: Constraint, label: DVec2) -> usize {
        self.s.add_constraint(c, label)
    }

    /// The dimension `field` of the item made.
    fn note(&mut self, field: &str, c: usize) {
        self.dims.insert(field.into(), json!(c));
    }

    /// A point placed by expressions: dimensions from the origin hold it.
    fn place(&mut self, item: usize, field: &str, p: PointId, at: DVec2) {
        for (k, orient) in [(0, DistOrient::Horizontal), (1, DistOrient::Vertical)] {
            let v = if k == 0 { at.x } else { at.y };
            if p == mendy_document::sketch::ORIGIN || v.abs() < 1e-9 || !self.want.contains(&format!("/entities/{item}/{field}/{k}")) {
                continue;
            }
            let label = if k == 0 { DVec2::new(at.x / 2.0, at.y + 3.0) } else { DVec2::new(at.x + 3.0, at.y / 2.0) };
            let c = self.dim(Constraint::Distance { a: mendy_document::sketch::ORIGIN, b: p, value: v.abs(), orient }, label);
            self.note(&format!("{field}/{k}"), c);
        }
    }

    fn add(&mut self, item: usize, e: &Value) -> Result<()> {
        self.dims = serde_json::Map::new();
        self.halved.clear();
        let kind = word(e, "type")?;
        let construction = flag(e, "construction");
        let first = self.s.entities.len();
        match kind {
            "line" => {
                let (a, b) = (place2(&e["from"], "from")?, place2(&e["to"], "to")?);
                self.line(a, b, construction)?;
                let (p, q) = (self.point(a), self.point(b));
                self.place(item, "from", p, a);
                self.place(item, "to", q, b);
            }
            "polyline" | "spline" => {
                let pts: Vec<DVec2> = e["points"].as_array().ok_or("points are missing.")?.iter().map(|p| place2(p, "A point")).collect::<Result<_>>()?;
                let closed = flag(e, "closed");
                if pts.len() < 2 || pts.len() > 2000 {
                    return Err("There must be from 2 to 2000 points.".into());
                }
                if kind == "spline" {
                    let mut points: Vec<PointId> = pts.iter().map(|p| self.point(*p)).collect();
                    points.dedup();
                    if points.len() < if closed { 3 } else { 2 } {
                        return Err("The spline has too few points.".into());
                    }
                    self.s.splines.push(sketch::SplineData::new(points, closed));
                    let id = self.s.splines.len() - 1;
                    self.s.add_entity(EntityKind::Spline { id }, construction);
                } else {
                    for w in pts.windows(2) {
                        self.line(w[0], w[1], construction)?;
                    }
                    if closed && pts.len() > 2 && pts[0].distance(pts[pts.len() - 1]) > 1e-6 {
                        self.line(pts[pts.len() - 1], pts[0], construction)?;
                    }
                }
            }
            "rectangle" => {
                let size = DVec2::new(positive(e, "width")?, positive(e, "height")?);
                let o = if e["corner"].is_null() { place2(&e["center"], "center")? - size / 2.0 } else { place2(&e["corner"], "corner")? };
                let c = [o, o + DVec2::new(size.x, 0.0), o + size, o + DVec2::new(0.0, size.y)];
                for i in 0..4 {
                    let l = self.line(c[i], c[(i + 1) % 4], construction)?;
                    self.dim(if i % 2 == 0 { Constraint::Horizontal(l) } else { Constraint::Vertical(l) }, DVec2::ZERO);
                }
                let p = c.map(|c| self.point(c));
                let off = (size.max_element() * 0.12).max(2.0);
                let w = self.dim(Constraint::Distance { a: p[0], b: p[1], value: size.x, orient: DistOrient::Horizontal }, DVec2::new(o.x + size.x / 2.0, o.y - off));
                let h = self.dim(Constraint::Distance { a: p[1], b: p[2], value: size.y, orient: DistOrient::Vertical }, DVec2::new(o.x + size.x + off, o.y + size.y / 2.0));
                self.note("width", w);
                self.note("height", h);
                if e["corner"].is_null() {
                    // A center rectangle keeps its center, as SolidWorks':
                    // a construction diagonal with the center at its middle.
                    let m = o + size / 2.0;
                    let diag = self.line(c[0], c[2], true)?;
                    let center = self.point(m);
                    if center != mendy_document::sketch::ORIGIN {
                        self.s.add_entity(EntityKind::Point { p: center }, true);
                    }
                    self.dim(Constraint::Midpoint(center, diag), DVec2::ZERO);
                    self.place(item, "center", center, m);
                } else {
                    self.place(item, "corner", p[0], o);
                }
            }
            "circle" => {
                let (c, d) = (place2(&e["center"], "center")?, positive(e, "diameter")?);
                let center = self.point(c);
                let id = self.s.add_entity(EntityKind::Circle { center, radius: d / 2.0 }, construction);
                let k = self.dim(Constraint::Diameter { e: id, value: d }, c + DVec2::from_angle(0.6 + (self.turn + id) as f64 * 1.1) * (d / 2.0 + 8.0));
                self.note("diameter", k);
                self.place(item, "center", center, c);
            }
            "arc" => {
                let (c, a, b) = (place2(&e["center"], "center")?, place2(&e["start"], "start")?, place2(&e["end"], "end")?);
                if (c.distance(a) - c.distance(b)).abs() > 1e-3 || c.distance(a) < 1e-6 {
                    return Err("The start and the end of an arc must be equally far from its center.".into());
                }
                let (center, start, end) = (self.point(c), self.point(a), self.point(b));
                self.s.add_entity(EntityKind::Arc { center, start, end }, construction);
                self.place(item, "center", center, c);
            }
            "polygon" => {
                let (c, d) = (place2(&e["center"], "center")?, positive(e, "diameter")?);
                let n = e["sides"].as_u64().filter(|n| (3..=100).contains(n)).ok_or("sides must be from 3 to 100.")?;
                let at = |i: u64| c + DVec2::from_angle(std::f64::consts::TAU * (i % n) as f64 / n as f64) * d / 2.0;
                for i in 0..n {
                    self.line(at(i), at(i + 1), construction)?;
                }
            }
            "slot" => {
                let (a, b, w) = (place2(&e["from"], "from")?, place2(&e["to"], "to")?, positive(e, "width")?);
                if a.distance(b) < 1e-6 {
                    return Err("The slot has no length.".into());
                }
                let n = (b - a).normalize().perp() * w / 2.0;
                let (x, y) = (self.line(a - n, b - n, construction)?, self.line(b + n, a + n, construction)?);
                let p = [b, a].map(|c| self.point(c));
                let q = [b - n, b + n, a + n, a - n].map(|c| self.point(c));
                let r = self.s.add_entity(EntityKind::Arc { center: p[0], start: q[0], end: q[1] }, construction);
                let l = self.s.add_entity(EntityKind::Arc { center: p[1], start: q[2], end: q[3] }, construction);
                for (line, arc) in [(x, r), (y, r), (y, l), (x, l)] {
                    self.dim(Constraint::Tangent(line, arc), DVec2::ZERO);
                }
                // Labels just outside the slot, as wide or narrow as it is:
                // the length on one side, the radius off the far end.
                let side = n.normalize();
                let along = (b - a).normalize();
                self.dim(Constraint::Distance { a: p[1], b: p[0], value: a.distance(b), orient: DistOrient::Aligned }, (a + b) / 2.0 - side * (w / 2.0 + 8.0));
                let k = self.dim(Constraint::Radius { e: r, value: w / 2.0 }, b + (along + side).normalize() * (w / 2.0 + 8.0));
                self.note("width", k);
                self.halved.push("width");
                self.place(item, "from", p[1], a);
                self.place(item, "to", p[0], b);
            }
            "point" => {
                let at = place2(&e["at"], "at")?;
                let p = self.point(at);
                self.s.add_entity(EntityKind::Point { p }, construction);
                self.place(item, "at", p, at);
            }
            "text" => {
                use mendy_document::text::{SketchText, TextAlign, font_exists};
                let words = e["text"].as_str().filter(|t| !t.trim().is_empty()).ok_or("text is missing: the letters to write.")?;
                let at = if e["at"].is_null() { DVec2::ZERO } else { place2(&e["at"], "at")? };
                let p = self.s.add_point(at);
                let anchor = self.s.add_entity(EntityKind::Point { p }, true);
                let mut t = SketchText::new(anchor);
                (t.text, t.resolved) = (words.to_string(), words.to_string());
                if let Some(h) = e["height"].as_f64() {
                    t.height = if h > 0.0 && h < 1e5 { h } else { return Err("height must be above 0.".into()) };
                }
                if let Some(f) = e["font"].as_str() {
                    if !font_exists(f) {
                        return Err(format!("There is no font {f}. Leave it out for the default font."));
                    }
                    t.font = f.to_string();
                }
                t.align = match e["align"].as_str() {
                    Some("center") => TextAlign::Center,
                    Some("right") => TextAlign::Right,
                    _ => TextAlign::Left,
                };
                t.angle_deg = e["angle_deg"].as_f64().unwrap_or(0.0);
                t.mirrored = flag(e, "mirrored");
                self.s.texts.push(t);
                if let Some(n) = e["along"].as_u64() {
                    let on = self.made.get(n as usize).and_then(|m| m["entities"][0].as_u64()).ok_or("along: there is no such item before this one.")?;
                    let i = self.s.texts.len() - 1;
                    if !self.s.attach_text(i, on as usize) {
                        return Err("along must be a line, an arc or a circle.".into());
                    }
                }
            }
            k => return Err(format!("There is no entity of type {k}.")),
        }
        let ids: Vec<usize> = (first..self.s.entities.len()).collect();
        let points: Vec<Vec<PointId>> = ids.iter().map(|i| self.s.entity_points(*i)).collect();
        let mut made = json!({ "type": kind, "entities": ids, "points": points });
        if !self.dims.is_empty() {
            made["dims"] = Value::Object(std::mem::take(&mut self.dims));
        }
        if !self.halved.is_empty() {
            made["halved"] = json!(self.halved);
        }
        self.made.push(made);
        Ok(())
    }
}

fn create_sketch(cad: &mut Cad, kernel: &mut Kernel, a: Args) -> Result<Value> {
    let plane = plane(cad, &a["plane"])?;
    let list = a["entities"].as_array().ok_or("entities must be a list.")?;
    if list.is_empty() {
        return Err("The sketch is empty.".into());
    }
    let want = EXPRS.with_borrow(|w| w.clone());
    let mut pen = Pen { s: Sketch::new(), made: vec![], turn: cad.doc.features.len(), want, dims: Default::default(), halved: vec![] };
    for (i, e) in list.iter().enumerate() {
        pen.add(i, e).map_err(|err| format!("entities[{i}] ({}): {err}", e["type"].as_str().unwrap_or("?")))?;
    }
    pen.s.solve();
    // Shapes that share a side hold it twice. All was drawn from the numbers
    // given, so nothing can contradict: what says a thing again only
    // measures it, or goes if it is a relation.
    for _ in 0..200 {
        let Some(c) = (pen.s.state() == DefinitionState::OverDefined).then(|| pen.s.report.bad_constraints.iter().max().copied()).flatten() else { break };
        let c = &mut pen.s.constraints[c];
        if c.kind.is_dimension() { c.driven = true } else { c.deleted = true }
        pen.s.solve();
    }
    let state = pen.s.state();
    if state == DefinitionState::OverDefined {
        return Err("The entities contradict each other.".into());
    }
    let before = cad.out.errors.len();
    cad.checkpoint();
    let id = cad.doc.add_feature(FeatureKind::Sketch { plane, sketch: pen.s });
    let mut v = rebuilt(cad, kernel, before)?;
    v["created"] = cad.feature_name(id).into();
    v["id"] = json!(id);
    v["drawn"] = pen.made.into();
    Ok(v)
}

fn relations(cad: &mut Cad, kernel: &mut Kernel, a: Args) -> Result<Value> {
    let id = sketch(cad, a)?;
    let list: Vec<Constraint> = a["relations"]
        .as_array()
        .ok_or("relations must be a list.")?
        .iter()
        .map(|r| {
            let mut r = r.clone();
            named_ids(&mut r);
            // Angles are given in degrees, and kept in radians.
            if let Some(v) = r.pointer_mut("/Angle/value") {
                *v = json!(v.as_f64().unwrap_or(0.0).to_radians());
            }
            serde_json::from_value(r.clone()).map_err(|e| format!("{r} is not a relation: {e}. Example: {{\"Distance\":{{\"a\":\"origin\",\"b\":\"p4\",\"value\":20,\"orient\":\"Horizontal\"}}}}"))
        })
        .collect::<Result<_>>()?;
    let before = cad.out.errors.len();
    cad.checkpoint();
    let sk = cad.doc.sketch_mut(id).ok_or("The sketch is gone.")?;
    for c in list {
        suits(sk, &c)?;
        let label = label_of(sk, &c);
        sk.add_constraint(c, label);
    }
    sk.solve();
    if sk.state() == DefinitionState::OverDefined {
        return Err("These relations contradict those there are: the sketch would be over defined.".into());
    }
    let defined = sk.state() == DefinitionState::FullyDefined;
    let mut v = rebuilt(cad, kernel, before)?;
    v["fully_defined"] = defined.into();
    Ok(v)
}

/// "origin", "p3", "e2" (and "l2", "c2"), as the numbers relations take.
fn named_ids(v: &mut Value) {
    match v {
        Value::String(s) => {
            let t = s.trim().to_lowercase();
            let n = if t == "origin" { Some(0) } else { t.strip_prefix(['p', 'e', 'l', 'c']).and_then(|d| d.parse::<u64>().ok()) };
            if let Some(n) = n {
                *v = json!(n);
            }
        }
        Value::Array(l) => l.iter_mut().for_each(named_ids),
        Value::Object(m) => {
            for (k, x) in m.iter_mut() {
                if k != "orient" {
                    named_ids(x);
                }
            }
        }
        _ => {}
    }
}

fn problems(list: &[mendy_document::repair::Problem]) -> Value {
    json!({ "count": list.len(), "problems": list.iter().take(200).map(|p| json!({ "what": p.title(), "at": [round(p.at.x), round(p.at.y)], "size": round(p.size), "entities": p.entities, "can_be_repaired": p.fixable() })).collect::<Vec<_>>() })
}

/// Do a relation's numbers stand for things of the right kind?
fn suits(s: &Sketch, c: &Constraint) -> Result<()> {
    let wrong = |what: &str, i: usize| Err(format!("{c:?}: there is no {what} {i} in the sketch. See get_feature."));
    if let Some(p) = c.points().into_iter().find(|p| s.points.get(*p).is_none_or(|p| p.deleted)) {
        return wrong("point", p);
    }
    if let Some(e) = c.entities().into_iter().find(|e| s.entities.get(*e).is_none_or(|e| e.deleted)) {
        return wrong("entity", e);
    }
    let line = |e: usize| s.line_points(e).is_some();
    let round = |e: usize| s.radius(e).is_some();
    let fine = match c {
        Constraint::Horizontal(e) | Constraint::Vertical(e) | Constraint::Midpoint(_, e) | Constraint::PointOnLine(_, e) | Constraint::Symmetric(_, _, e) | Constraint::PointLineDistance { line: e, .. } => line(*e),
        Constraint::Parallel(a, b) | Constraint::Perpendicular(a, b) | Constraint::Collinear(a, b) | Constraint::Angle { l1: a, l2: b, .. } => a != b && line(*a) && line(*b),
        Constraint::Equal(a, b) => a != b && ((line(*a) && line(*b)) || (round(*a) && round(*b))),
        Constraint::Tangent(a, b) => a != b && (round(*a) || round(*b)) && [a, b].iter().all(|e| line(**e) || round(**e)),
        Constraint::Concentric(a, b) => a != b && round(*a) && round(*b),
        Constraint::PointOnCircle(_, e) | Constraint::Diameter { e, .. } | Constraint::Radius { e, .. } => round(*e),
        Constraint::Distance { a, b, .. } | Constraint::Coincident(a, b) | Constraint::HorizontalPoints(a, b) | Constraint::VerticalPoints(a, b) => a != b,
        Constraint::FixPoint(..) => true,
        Constraint::Between(m, a, b) => m != a && m != b && a != b,
        Constraint::Offset { .. } => return Err("Offsets cannot be added this way.".into()),
    };
    let size = c.display_value().is_none_or(|v| v.is_finite() && (0.0..1e7).contains(&v));
    if fine && size { Ok(()) } else { Err(format!("{c:?} does not fit these entities.")) }
}

fn label_of(s: &Sketch, c: &Constraint) -> DVec2 {
    let mut pts: Vec<DVec2> = c.points().iter().map(|p| s.p(*p)).collect();
    pts.extend(c.entities().iter().flat_map(|e| s.entity_points(*e)).map(|p| s.p(p)));
    let mid = pts.iter().copied().sum::<DVec2>() / pts.len().max(1) as f64;
    let size = s.bounds().map_or(20.0, |(a, b)| (b - a).max_element());
    mid + DVec2::new(0.06, 0.1) * size.max(10.0)
}

// ---------------------------------------------------------------------
// Features
// ---------------------------------------------------------------------

/// Build, and report. Fails if there are more errors than before.
/// The Equations table.
fn equations(cad: &Cad) -> Value {
    use mendy_document::equation::VarKind;
    let doc = &cad.doc;
    let globals: Vec<Value> = doc
        .globals
        .iter()
        .map(|g| {
            let value = match g.kind {
                VarKind::Number => doc.eval_value(&format!("\"{}\"", g.name)).map(|v| v.show(None)),
                VarKind::Text => Ok(g.source.clone()),
            };
            json!({ "name": g.name, "text": g.kind == VarKind::Text, "expression": g.source, "value": value.as_ref().ok(), "error": value.err(), "comment": (!g.comment.is_empty()).then_some(&g.comment) })
        })
        .collect();
    let dims: Vec<Value> = doc.dims().iter().filter_map(|d| doc.link(d.key).map(|e| json!({ "name": d.name, "equation": e, "value": round(d.value) }))).collect();
    let suppress: Vec<Value> = doc.suppress.iter().filter_map(|l| doc.get(l.feature).map(|f| json!({ "feature": f.name, "equation": l.expr }))).collect();
    json!({ "globals": globals, "dimensions": dims, "suppress": suppress, "errors": cad.eq_errors })
}

/// The ConfigurationManager and Design Table, and custom properties.
fn configurations(cad: &Cad) -> Value {
    let d = &cad.doc;
    let columns: Vec<String> = d.configs.items.iter().map(|i| d.item_label(i)).collect();
    let rows: Vec<Value> = d
        .configs
        .list
        .iter()
        .map(|c| {
            let values: serde_json::Map<String, Value> = columns.iter().cloned().zip(c.cells.iter().map(|v| json!(v))).collect();
            json!({ "name": c.name, "description": c.description, "part_number": if c.part_number.is_empty() { d.name.clone() } else { c.part_number.clone() }, "values": values })
        })
        .collect();
    let props: serde_json::Map<String, Value> = d.props.iter().map(|p| (p.name.clone(), json!(p.value))).collect();
    json!({ "shown": d.config_name(), "columns": columns, "configurations": if rows.is_empty() { vec![json!({ "name": "Default" })] } else { rows }, "properties": props })
}

/// A column of the Design Table from its header.
fn config_item(cad: &Cad, label: &str) -> Result<mendy_document::config::Item> {
    use mendy_document::config::Item;
    let l = label.trim().trim_matches('"');
    if l.eq_ignore_ascii_case("$material") || l.eq_ignore_ascii_case("material") {
        return Ok(Item::Material);
    }
    if let Some(f) = l.strip_prefix("$STATE@").or_else(|| l.strip_prefix("$state@")) {
        let f = cad.doc.features.iter().find(|x| x.name.eq_ignore_ascii_case(f.trim())).ok_or_else(|| format!("There is no feature {f}."))?;
        return Ok(Item::Suppress(f.id));
    }
    if l.contains('@') {
        let d = cad.doc.dims().into_iter().find(|d| d.name.eq_ignore_ascii_case(l)).ok_or_else(|| format!("There is no dimension {l}. See list_dimensions."))?;
        return Ok(Item::Dim(d.key));
    }
    if let Some(g) = cad.doc.globals.iter().find(|g| g.name.eq_ignore_ascii_case(l)) {
        return Ok(Item::Var(g.name.clone()));
    }
    Err(format!("{l} is neither a dimension (D1@Feature), $STATE@Feature, $MATERIAL nor a global variable."))
}

fn set_configurations(cad: &mut Cad, a: Args) -> Result<()> {
    let names = |k: &str| -> Vec<String> { a[k].as_array().into_iter().flatten().filter_map(|v| v.as_str().map(String::from)).collect() };
    let text = |v: &Value| match v {
        Value::String(s) => s.clone(),
        Value::Number(n) => n.to_string(),
        Value::Bool(b) => if *b { "S" } else { "U" }.to_string(),
        _ => String::new(),
    };
    for n in names("add") {
        cad.doc.add_config(&n)?;
    }
    for c in names("configure") {
        let item = config_item(cad, &c)?;
        cad.doc.configure(item)?;
    }
    for c in names("unconfigure") {
        let item = config_item(cad, &c)?;
        let col = cad.doc.configured(&item).ok_or_else(|| format!("{c} is not configured."))?;
        cad.doc.unconfigure(col);
    }
    let row_of = |cad: &Cad, n: &str| cad.doc.configs.list.iter().position(|c| c.name.eq_ignore_ascii_case(n.trim())).ok_or_else(|| format!("There is no configuration {n}. There are: {}.", cad.doc.config_names().join(", ")));
    for (n, cells) in a["values"].as_object().into_iter().flatten() {
        let row = row_of(cad, n)?;
        for (col, v) in cells.as_object().ok_or("values: {configuration: {column: value}}.")? {
            let item = config_item(cad, col)?;
            let c = match cad.doc.configured(&item) {
                Some(c) => c,
                None => cad.doc.configure(item)?,
            };
            let errors = cad.doc.set_config_cell(row, c, &text(v));
            if let Some(e) = errors.first() {
                return Err(e.clone());
            }
        }
    }
    for (n, p) in a["configuration_properties"].as_object().into_iter().flatten() {
        let row = row_of(cad, n)?;
        let c = &mut cad.doc.configs.list[row];
        if let Some(d) = p["description"].as_str() {
            c.description = d.to_string();
        }
        if let Some(d) = p["part_number"].as_str() {
            c.part_number = d.to_string();
        }
    }
    for (n, v) in a["properties"].as_object().into_iter().flatten() {
        cad.doc.set_prop(n, &text(v));
    }
    for n in names("delete") {
        let row = row_of(cad, &n)?;
        cad.doc.delete_config(row)?;
    }
    if let Some(n) = a["show"].as_str() {
        let errors = cad.doc.activate_config_named(n)?;
        if let Some(e) = errors.first() {
            return Err(e.clone());
        }
    } else if !cad.doc.configs.is_empty() {
        // The values of the one shown, as the table now says.
        let errors = cad.doc.apply_config();
        if let Some(e) = errors.first() {
            return Err(e.clone());
        }
    }
    Ok(())
}

fn set_equations(cad: &mut Cad, a: Args) -> Result<()> {
    use mendy_document::equation::{GlobalVar, VarKind};
    for n in a["remove"].as_array().into_iter().flatten() {
        let n = n.as_str().ok_or("remove: names of global variables.")?.trim().trim_matches('"');
        let at = cad.doc.globals.iter().position(|g| g.name.eq_ignore_ascii_case(n)).ok_or_else(|| format!("There is no global variable {n}."))?;
        cad.doc.globals.remove(at);
    }
    for g in a["globals"].as_array().into_iter().flatten() {
        let name = g["name"].as_str().map(|n| n.trim().trim_matches('"').trim().to_string()).filter(|n| !n.is_empty()).ok_or("Each global needs a name.")?;
        if name.contains('@') {
            return Err(format!("{name}: a global variable's name has no @; dimensions go into dimensions."));
        }
        let source = match &g["value"] {
            Value::String(s) => s.trim().trim_start_matches('=').trim().to_string(),
            Value::Number(n) => n.to_string(),
            _ => return Err(format!("{name}: give value, an expression or a number.")),
        };
        let kind = if g["text"].as_bool().unwrap_or(false) { VarKind::Text } else { VarKind::Number };
        let comment = g["comment"].as_str().map(String::from);
        match cad.doc.globals.iter_mut().find(|x| x.name.eq_ignore_ascii_case(&name)) {
            Some(x) => {
                x.source = source;
                x.kind = kind;
                if let Some(c) = comment {
                    x.comment = c;
                }
            }
            None => cad.doc.globals.push(GlobalVar { name, kind, source, comment: comment.unwrap_or_default() }),
        }
    }
    let dims = cad.doc.dims();
    for d in a["dimensions"].as_array().into_iter().flatten() {
        let name = d["name"].as_str().unwrap_or_default().trim().trim_matches('"');
        let key = dims.iter().find(|x| x.name.eq_ignore_ascii_case(name)).map(|x| x.key).ok_or_else(|| format!("There is no dimension {name}. See list_dimensions."))?;
        let eq = match &d["equation"] {
            Value::String(s) => s.clone(),
            Value::Number(n) => n.to_string(),
            _ => String::new(),
        };
        cad.doc.set_link(key, &eq);
    }
    Ok(())
}

fn rebuilt(cad: &mut Cad, kernel: &mut Kernel, before: usize) -> Result<Value> {
    cad.selection.clear();
    cad.hover = None;
    cad.needs_rebuild = true;
    let empty = cad.out.bbox.is_none();
    commands::rebuild(cad, kernel);
    if empty && cad.out.bbox.is_some() {
        cad.view_requests.push(commands::ViewRequest::Std(StdView::Trimetric));
    }
    let errors: Vec<String> = cad.out.errors.iter().map(|(id, e)| format!("{}: {e}", cad.feature_name(*id))).collect();
    if cad.out.errors.len() > before {
        return Err(errors.join("\n"));
    }
    Ok(json!({ "ok": true, "bodies": cad.out.bodies.len(), "volume_mm3": round(cad.out.volume), "bounding_box": cad.out.bbox.map(|(a, b)| json!([xyz(a), xyz(b)])), "errors": errors }))
}

/// Numbers that would take forever, or make no sense.
fn valid(k: &FeatureKind) -> Result<()> {
    let many = |n: u32| if (1..=1000).contains(&n) { Ok(()) } else { Err("The count must be from 1 to 1000.".to_string()) };
    match k {
        FeatureKind::LinearPattern { count, dir2, .. } => {
            many(*count)?;
            dir2.map_or(Ok(()), |d| many(d.3).and_then(|_| many(d.3.saturating_mul(*count))))
        }
        FeatureKind::CircularPattern { count, .. } | FeatureKind::CopyBody { count, .. } => many(*count),
        _ => Ok(()),
    }
}

fn add(cad: &mut Cad, kernel: &mut Kernel, kind: FeatureKind, merge: bool, name: Option<&str>) -> Result<Value> {
    valid(&kind)?;
    let before = cad.out.errors.len();
    cad.checkpoint();
    let id = cad.doc.add_feature(kind);
    if let Some(f) = cad.doc.get_mut(id) {
        f.scope.separate = !merge && f.kind.has_scope();
    }
    // Named before it is built, so that an error names it as it was asked
    // for (a name taken is refused afterwards, by the linking).
    if let Some(n) = name.map(str::trim).filter(|n| !n.is_empty() && !cad.doc.features.iter().any(|f| f.name.eq_ignore_ascii_case(n))) {
        cad.doc.rename_feature(id, n);
    }
    let mut v = rebuilt(cad, kernel, before)?;
    v["created"] = cad.feature_name(id).into();
    v["id"] = json!(id);
    Ok(v)
}

fn build(cad: &mut Cad, kernel: &mut Kernel, tool: &str, a: Args) -> Result<Value> {
    let merge = a["merge"].as_bool().unwrap_or(true);
    let kind = match tool {
        "extrude" => {
            let end = match a["end"].as_str().unwrap_or("blind") {
                "blind" => EndCondition::Blind,
                "through_all" => EndCondition::ThroughAll,
                "mid_plane" => EndCondition::MidPlane,
                "up_to_surface" => EndCondition::UpToSurface,
                "offset_from_surface" => EndCondition::OffsetFromSurface,
                e => return Err(format!("There is no end condition {e}.")),
            };
            let up_to = if end.at_surface() {
                if a["to"].is_null() {
                    return Err("Give the surface to end at in \"to\".".into());
                }
                Some(UpTo::Surface(end_surface(cad, &a["to"])?))
            } else {
                None
            };
            let up_to_offset = if end == EndCondition::OffsetFromSurface { positive(a, "offset")? } else { 0.0 };
            let depth = if end == EndCondition::ThroughAll || end.at_surface() { 10.0 } else { positive(a, "depth")? };
            let thin = if a["thin"].is_null() { None } else { Some(Thin { thickness: positive(a, "thin")?, mid_plane: false, reverse: false }) };
            let dir2 = if a["depth2"].is_null() { None } else { Some((EndCondition::Blind, positive(a, "depth2")?)) };
            FeatureKind::Extrude { sketch: sketch(cad, a)?, cut: flag(a, "cut"), params: ExtrudeParams { end, depth, reverse: flag(a, "reverse"), dir2, merge, draft_deg: or(a, "draft_deg", 0.0)?, thin, start_offset: or(a, "start_offset", 0.0)?, up_to, up_to_offset, beyond: [flag(a, "reverse_offset"), false], translate: [flag(a, "translate_surface"), false], ..Default::default() } }
        }
        "revolve" => {
            let thin = if a["thin"].is_null() { None } else { Some(Thin { thickness: positive(a, "thin")?, mid_plane: false, reverse: false }) };
            let angle2_deg = if a["angle2_deg"].is_null() { None } else { Some(positive(a, "angle2_deg")?) };
            // The numbers create_sketch gives back (drawn[].entities), from 0.
            let axis = a["axis_line"].as_u64().map(|n| n as usize);
            if let Some(n) = axis {
                let s = cad.doc.get(sketch(cad, a)?).and_then(|f| if let FeatureKind::Sketch { sketch: s, .. } = &f.kind { Some(s) } else { None });
                if s.is_some_and(|s| s.line_points(n).is_none()) {
                    return Err(format!("axis_line {n} is not a line of the sketch: give the number create_sketch gave the line (drawn[].entities, from 0)."));
                }
            }
            FeatureKind::Revolve { sketch: sketch(cad, a)?, cut: flag(a, "cut"), angle_deg: or(a, "angle_deg", 360.0)?, axis, reverse: flag(a, "reverse"), mid_plane: false, edge_axis: None, more: RevolveMore { angle2_deg, thin, ..Default::default() } }
        }
        "fillet" | "chamfer" => {
            let (edges, faces) = (all_of(cad, &a["edges"], edge_at)?, all_of(cad, &a["faces"], face_at)?);
            if edges.is_empty() && faces.is_empty() {
                return Err("Give edges or faces.".into());
            }
            if tool == "fillet" {
                let radii = a["radii"].as_array().map(|l| l.iter().filter_map(Value::as_f64).collect()).unwrap_or_default();
                let end_radius = if a["end_radius"].is_null() { None } else { Some(positive(a, "end_radius")?) };
                FeatureKind::Fillet { radius: positive(a, "radius")?, edges, faces, more: FilletMore { radii, end_radius, ..Default::default() } }
            } else {
                let (kind, second) = match a["type"].as_str().unwrap_or("distance") {
                    "distance" => (ChamferKind::Distance, 0.0),
                    "angle_distance" => (ChamferKind::AngleDistance, or(a, "angle_deg", 45.0)?),
                    "distance_distance" => (ChamferKind::DistanceDistance, positive(a, "distance2")?),
                    t => return Err(format!("There is no chamfer of type {t}.")),
                };
                FeatureKind::Chamfer { distance: positive(a, "distance")?, edges, faces, more: ChamferMore { kind, second, flip: flag(a, "flip"), ..Default::default() } }
            }
        }
        "shell" => FeatureKind::Shell { thickness: positive(a, "thickness")?, faces: all_of(cad, &a["faces"], face_at)?, outward: flag(a, "outward"), thick: vec![] },
        "hole" => {
            let kind = match a["kind"].as_str().unwrap_or("simple") {
                "simple" => HoleType::Simple,
                "counterbore" => HoleType::Counterbore,
                "countersink" => HoleType::Countersink,
                k => return Err(format!("There is no hole of kind {k}.")),
            };
            // A screw size sizes the hole as the Hole Wizard does.
            // ("M6" in capitals; inch ones as "1/4" and "#10".)
            let size = a["size"].as_str().map(|x| x.trim()).filter(|x| !x.is_empty()).map(|x| if mendy_document::extra::HOLE_SIZES_INCH.iter().any(|r| r.0 == x) { x.to_string() } else { x.to_uppercase() });
            let mut sized = HoleParams { kind, size: size.clone().unwrap_or_default(), tapped: flag(a, "tapped"), insert: flag(a, "insert"), ..HoleParams::default() };
            if sized.insert && (kind != HoleType::Simple || sized.tapped || !mendy_document::extra::INSERT_SIZES.iter().any(|r| r.0 == sized.size)) {
                return Err(format!("An insert goes in a simple hole that is not tapped, of size {}.", mendy_document::extra::INSERT_SIZES.map(|r| r.0).join(", ")));
            }
            let teardrop = match a["teardrop"].as_str() {
                None => None,
                Some(k @ ("pointed" | "flat")) => {
                    let up = a["up"].as_str().unwrap_or("+Y");
                    let up = mendy_document::Teardrop::UPS.iter().position(|u| u.eq_ignore_ascii_case(up)).ok_or("up: +X, -X, +Y, -Y, +Z or -Z.")?;
                    Some(mendy_document::Teardrop { flat: k == "flat", up: up as u8, ..Default::default() })
                }
                Some(k) => return Err(format!("There is no teardrop {k}: pointed or flat.")),
            };
            if let Some(n) = &size {
                let all: Vec<&str> = [false, true].into_iter().flat_map(mendy_document::extra::hole_size_names).collect();
                if !all.contains(&n.as_str()) {
                    return Err(format!("There is no hole size {n}. There are: {}.", all.join(", ")));
                }
                sized.apply_size();
            } else if sized.tapped {
                return Err("A tapped hole needs its size, like \"M6\".".into());
            }
            if a["diameter"].is_null() && size.is_none() {
                let props: Value = TOOLS.iter().find(|t| t.name == "hole").and_then(|t| serde_json::from_str(t.args).ok()).unwrap_or_default();
                return Err(format!("The argument diameter is missing (or give size, like \"M6\"). hole takes: {props}"));
            }
            let d = if a["diameter"].is_null() { sized.diameter } else { positive(a, "diameter")? };
            let (head, head_depth) = if size.is_some() { (if kind == HoleType::Countersink { sized.csk_diameter } else { sized.cbore_diameter }, sized.cbore_depth) } else { (d * 1.8, d) };
            let head = or(a, "head_diameter", head)?;
            let on = if a["sketch"].is_null() { hole_points(cad, kernel, a)? } else { sketch(cad, a)? };
            let blind = sized.insert || !a["depth"].is_null();
            FeatureKind::Hole {
                sketch: on,
                params: HoleParams {
                    kind,
                    diameter: d,
                    depth: or(a, "depth", if sized.insert { sized.depth } else { 10.0 })?,
                    through_all: !blind,
                    clearance: or(a, "clearance", 0.0)?,
                    teardrop,
                    insert: sized.insert,
                    cbore_diameter: head,
                    cbore_depth: or(a, "head_depth", head_depth)?,
                    csk_diameter: head,
                    csk_angle_deg: or(a, "head_angle_deg", 90.0)?,
                    drill_tip: blind && sized.tapped,
                    // The size names the thread even when the drill is given.
                    size: sized.size,
                    fit: 1,
                    tapped: sized.tapped,
                    thread_depth: or(a, "thread_depth", 0.0)?,
                    inch: sized.inch,
                    ..Default::default()
                },
            }
        }
        "linear_pattern" => {
            let dir2 = if a["direction2"].is_null() { None } else { Some((axis(cad, &a["direction2"])?, false, positive(a, "spacing2")?, count(a, "count2")?)) };
            FeatureKind::LinearPattern { features: features(cad, a)?, dir: axis(cad, &a["direction"])?, reverse: flag(a, "reverse"), spacing: positive(a, "spacing")?, count: count(a, "count")?, dir2, more: PatternMore { skip: skips(a, true), ..Default::default() } }
        }
        "circular_pattern" => {
            let angle = or(a, "angle_deg", 360.0)?;
            FeatureKind::CircularPattern { features: features(cad, a)?, axis: axis(cad, &a["axis"])?, reverse: angle < 0.0, angle_deg: angle.abs(), count: count(a, "count")?, equal_spacing: true, more: PatternMore { skip: skips(a, false), ..Default::default() } }
        }
        "mirror" => FeatureKind::Mirror { features: features(cad, a)?, plane: plane(cad, &a["plane"])?, alone: false, bodies: vec![], more: Default::default() },
        "reference_plane" => FeatureKind::RefPlane { base: plane(cad, &a["base"])?, offset: number(a, "offset")?, flip: flag(a, "flip") },
        "add_feature" => {
            let mut given = a["kind"].clone();
            resolve_refs(cad, &mut given, "")?;
            let mut kind: FeatureKind = serde_json::from_value(given).map_err(|e| format!("These parameters do not fit: {e}"))?;
            // What a forming tool presses comes from its file.
            if let FeatureKind::Extra(mendy_document::extra::Extra::Form { part, path, .. }) = &mut kind {
                if !path.is_empty() && part.features.is_empty() {
                    let text = std::fs::read_to_string(path.as_str()).map_err(|e| format!("{path}: {e}"))?;
                    let mut doc = Document::from_json(&text).map_err(|e| format!("{path}: {e}"))?;
                    doc.counters.clear();
                    *part = std::sync::Arc::new(doc);
                }
            }
            if let FeatureKind::Extra(mendy_document::extra::Extra::ConnectPoint(c)) = &mut kind {
                let given = &a["kind"]["Extra"]["ConnectPoint"];
                crate::connect_ui::suggest(cad, c, given["kind"].is_null(), given["size"].is_null(), given["depth"].is_null());
            }
            kind
        }
        _ => return Err(format!("There is no tool {tool}.")),
    };
    if matches!(&kind, FeatureKind::LinearPattern { features, .. } | FeatureKind::CircularPattern { features, .. } if features.is_empty()) {
        return Err("Give the features to repeat.".into());
    }
    add(cad, kernel, kind, merge, a["name"].as_str())
}

fn appearance(cad: &mut Cad, a: Args) -> Result<Value> {
    if !a["components"].is_null() {
        if !cad.in_assembly() {
            return Err("components is for assemblies.".into());
        }
        if ["material", "faces", "body", "feature"].iter().any(|k| !a[*k].is_null()) {
            return Err("Components take an appearance or a color. For a material, or for faces, bodies and features, open the part.".into());
        }
        let ids: Vec<u32> = names(a, "components")?.into_iter().map(|c| component(cad, c)).collect::<Result<_>>()?;
        if ids.is_empty() {
            return Err("Give the names of the components.".into());
        }
        let look = match a["appearance"].as_str() {
            Some(n) if n.eq_ignore_ascii_case("none") => None,
            Some(n) => Some(looks::find(n).ok_or_else(|| format!("There is no appearance like this. There are: {}.", looks::library().into_iter().flat_map(|g| g.1).map(|a| a.name).collect::<Vec<_>>().join(", ")))?),
            None if a["color"].is_array() => Some(crate::looks::plain([0.7; 3])),
            None => return Err("Give an appearance or a color for the components.".into()),
        };
        let look = match (look, a["color"].is_null()) {
            (Some(mut l), false) => {
                l.color = serde_json::from_value(a["color"].clone()).map_err(|_| "color must be [red, green, blue], each 0 to 1.")?;
                Some(l.sound())
            }
            (l, _) => l,
        };
        crate::assembly::set_look(cad, &ids, look);
    }
    if let Some(n) = a["scene"].as_str() {
        let all: Vec<looks::Scene> = looks::scenes().into_iter().flat_map(|g| g.1).collect();
        let s = all.iter().find(|s| s.name.eq_ignore_ascii_case(n)).cloned().ok_or_else(|| format!("There is no scene like this. There are: {}.", all.iter().map(|s| s.name.as_str()).collect::<Vec<_>>().join(", ")))?;
        crate::looks::set_scene(cad, s);
    }
    // For faces or a body, a color alone is an appearance, too.
    if cad.in_assembly() {
        return Ok(json!({ "ok": true }));
    }
    let only_there = a["body"].is_u64() || a["feature"].is_string() || a["faces"].as_array().is_some_and(|f| !f.is_empty());
    let named = a["appearance"].as_str().or((only_there && a["color"].is_array()).then_some("color"));
    if only_there && named.is_none() {
        return Err("Give an appearance or a color for the faces, the body or the feature.".into());
    }
    if let Some(n) = named {
        let mut look = if a["appearance"].is_null() { Some(crate::looks::plain([0.7; 3])) } else { looks::find(n) }.ok_or_else(|| format!("There is no appearance like this. There are: {}.", looks::library().into_iter().flat_map(|g| g.1).map(|a| a.name).collect::<Vec<_>>().join(", ")))?;
        if let Some(c) = a["color"].as_array().filter(|c| c.len() == 3) {
            look.color = [0, 1, 2].map(|i| c[i].as_f64().unwrap_or(0.5) as f32);
            look = look.sound();
        }
        let mut on = vec![];
        for f in a["faces"].as_array().into_iter().flatten() {
            on.push(looks::Target::Face(face_at(cad, f)?));
        }
        if let Some(b) = a["body"].as_u64() {
            on.push(crate::looks::body_target(&cad.out, b as usize).ok_or("There is no such body.")?);
        }
        if let Some(n) = a["feature"].as_str() {
            // Every face the feature made, as it is rebuilt.
            let id = cad.doc.features.iter().find(|f| f.name.eq_ignore_ascii_case(n)).map(|f| f.id).ok_or_else(|| format!("There is no feature named {n}."))?;
            on.push(looks::Target::Feature(id));
            cad.needs_rebuild = true;
        }
        cad.checkpoint();
        if on.is_empty() {
            cad.doc.color = look.color;
            cad.doc.look = Some(look);
        } else {
            on.into_iter().for_each(|t| crate::looks_ui::paint(cad, t, look.clone()));
        }
        cad.dirty_file = true;
        if a["material"].is_null() {
            return Ok(json!({ "ok": true }));
        }
    } else if a["material"].is_null() && a["color"].is_null() && a["scene"].is_string() {
        return Ok(json!({ "ok": true }));
    }

    let material = match a["material"].as_str() {
        Some(m) => Some(MATERIALS.iter().position(|x| x.0.eq_ignore_ascii_case(m)).ok_or_else(|| format!("The material must be one of: {}.", MATERIALS.map(|x| x.0).join(", ")))?),
        None => None,
    };
    let color = if a["color"].is_null() {
        None
    } else {
        let c: [f32; 3] = serde_json::from_value(a["color"].clone()).map_err(|_| "color must be [red, green, blue].")?;
        Some(c.map(|v| v.clamp(0.0, 1.0)))
    };
    if material.is_none() && color.is_none() {
        return Err("Give a material, a color, or both.".into());
    }
    if let Some(m) = material {
        crate::evaluate::set_material(cad, Some(m));
    } else {
        cad.checkpoint();
    }
    if let Some(c) = color {
        cad.doc.color = c;
    }
    Ok(json!({ "material": cad.doc.material, "color": cad.doc.color }))
}

/// `rotation_deg`: about x, then y, then z.
fn turn_of(a: Args) -> Option<DQuat> {
    let deg = |k: usize| a["rotation_deg"][k].as_f64().unwrap_or(0.0).to_radians();
    a["rotation_deg"].is_array().then(|| DQuat::from_rotation_z(deg(2)) * DQuat::from_rotation_y(deg(1)) * DQuat::from_rotation_x(deg(0)))
}

fn hw_kind(v: &Value) -> Result<mendy_document::hardware::Kind> {
    let t = v.as_str().unwrap_or_default();
    mendy_document::hardware::Kind::parse(t).ok_or_else(|| format!("There is no hardware like {t}. Kinds: {}.", mendy_document::hardware::Kind::ALL.iter().map(|k| format!("{} ({})", k.label(), k.standard())).collect::<Vec<_>>().join(", ")))
}

fn stack_of(a: Args) -> Result<crate::assembly::fasten::Stack> {
    let opt = |key: &str| -> Result<Option<mendy_document::hardware::Kind>> {
        match a[key].as_str() {
            None | Some("none") => Ok(None),
            Some(_) => hw_kind(&a[key]).map(Some),
        }
    };
    let standard = match a["standard"].as_str() {
        None => None,
        Some(t) => Some(mendy_document::hardware::Standard::parse(t).ok_or_else(|| format!("standard is one of iso, ansi (inch), ansi metric, as, bsi, din, gb, is, jis, ks; not {t}."))?),
    };
    Ok(crate::assembly::fasten::Stack { top_washer: opt("top_washer")?, bottom_washer: opt("bottom_washer")?, nut: opt("nut")?, standard })
}

/// insert_hardware: a piece (and its washers and nut) in a hole.
fn hardware(cad: &mut Cad, kernel: &mut Kernel, a: Args) -> Result<Value> {
    use crate::assembly::fasten;
    let kind = hw_kind(&a["kind"])?;
    let at = super::pick::point(&a["hole"]).ok_or("hole must be [x, y, z].")?;
    let face = super::pick::face(cad, &a["hole"])?;
    let eye = spot(a, "from")?.unwrap_or(DVec3::Z).normalize_or(DVec3::Z);
    let bearing = kind == mendy_document::hardware::Kind::BallBearing;
    let h = fasten::hole_at(cad, face, at, eye, bearing).ok_or("There is no round hole there. Give a point on the face around it or on its wall.")?;
    let fits = fasten::fits(&h, kind, &stack_of(a)?, a["length"].as_f64(), a["size"].as_str())?;
    let names: Vec<String> = fits.iter().map(|f| f.spec.name()).collect();
    let made = fasten::put(cad, kernel, fits)?;
    let asm = cad.asm.as_ref().ok_or("No assembly is open.")?;
    let comps: Vec<String> = made.iter().map(|c| asm.a.comp_name(*c)).collect();
    let hole = json!({ "diameter": round(2.0 * h.radius), "grip": round(h.grip), "blind_depth": h.bottom.map(|b| round(b.0)), "counterbore": h.cbore, "countersink": h.csk });
    Ok(json!({ "added": names, "components": comps, "hole": hole }))
}

fn insert(cad: &mut Cad, kernel: &mut Kernel, a: Args) -> Result<Value> {
    let p = path(a, mendy_document::files::COMPONENTS)?;
    // (A DXF is not always Unicode; it is read again as it is.)
    let content = String::from_utf8_lossy(&std::fs::read(&p).map_err(|e| format!("{}: {e}", p.display()))?).into_owned();
    let turn = turn_of(a);
    let many = match &a["positions"] {
        Value::Null => None,
        Value::Array(v) if !v.is_empty() && v.len() <= 5000 => Some(
            v.iter()
                .map(|x| {
                    let one = if x.is_array() { json!({ "position": x }) } else { x.clone() };
                    let at = spot(&one, "position")?.ok_or("Each of positions is [x, y, z] or {\"position\": [x, y, z], \"rotation_deg\": [x, y, z]}.")?;
                    Ok((Some(at), turn_of(&one).or(turn)))
                })
                .collect::<Result<Vec<_>>>()?,
        ),
        _ => return Err("positions must be a list of 1 to 5000 places.".into()),
    };
    if many.is_some() && !a["position"].is_null() {
        return Err("Give position or positions, not both.".into());
    }
    let places = match &many {
        Some(m) => m.clone(),
        None => vec![(spot(a, "position")?, turn)],
    };
    let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    cad.set_status("");
    crate::assembly::inserted(cad, platform::Opened { pick: platform::Pick::Component, name, path: Some(p), text: Ok(content), bytes: None });
    if cad.insert_next.is_none() {
        return Err(cad.status.clone());
    }
    let ids = crate::assembly::place_inserted_at(cad, kernel, &places, a["fixed"].as_bool());
    commands::rebuild(cad, kernel);
    let asm = &cad.asm.as_ref().ok_or("No assembly is open.")?.a;
    let made: Vec<String> = ids.iter().map(|id| asm.comp_name(*id)).collect();
    let all = asm.comps.len();
    if many.is_some() {
        // (Not all that is in it: hundreds are easily asked for.)
        return Ok(json!({ "created": made, "components_in_all": all }));
    }
    let mut v = state(cad);
    v["created"] = made.first().cloned().ok_or("Nothing was inserted.")?.into();
    Ok(v)
}

/// Component patterns, as Insert > Component Pattern makes them.
fn pattern(cad: &mut Cad, kernel: &mut Kernel, a: Args) -> Result<Value> {
    use mendy_document::assembly::{Along, Driven, Pattern};
    let seeds: Vec<u32> = names(a, "components")?.into_iter().map(|c| component(cad, c)).collect::<Result<_>>()?;
    if seeds.is_empty() {
        return Err("Give the names of the components to repeat.".into());
    }
    let kind = a["kind"].as_str().unwrap_or("linear");
    let base = Pattern { id: 0, name: String::new(), circular: false, along: Along::Std(StdAxis::X), reverse: flag(a, "reverse"), step: 1.0, count: 2, seeds: seeds.clone(), mirror: None, driven: None };
    let count = || a["count"].as_u64().filter(|n| (2..=5000).contains(n)).map(|n| n as u32).ok_or("count is how many there are in the end, with the original: 2 to 5000.");
    let along = |key: &str| -> Result<Along> {
        Ok(match a[key].as_str().map(str::to_lowercase).as_deref() {
            Some("x") => Along::Std(StdAxis::X),
            Some("y") => Along::Std(StdAxis::Y),
            Some("z") => Along::Std(StdAxis::Z),
            _ if a[key].is_object() => Along::Ref(crate::assembly::motor_ref(cad, &mate_part(cad, &a[key])?).ok_or("That gives no direction.")?),
            _ => return Err(format!("{key} is \"x\", \"y\", \"z\", {{\"edge\": [x, y, z] on it}} or {{\"face\": [x, y, z] on it}}.")),
        })
    };
    let p = match kind {
        "linear" => Pattern { along: along("direction")?, step: a["spacing"].as_f64().filter(|s| *s > 0.0 && s.is_finite()).ok_or("spacing must be above 0; reverse goes the other way.")?, count: count()?, ..base },
        "circular" => {
            let (n, all) = (count()?, a["angle_deg"].as_f64().unwrap_or(360.0));
            if !(all.abs() > 1e-6 && all.abs() <= 360.0) {
                return Err("angle_deg is the angle all of them take, up to 360.".into());
            }
            // All around: the last is a step before the first.
            let step = all.abs() / if all.abs() > 359.999 { n as f64 } else { (n - 1) as f64 };
            Pattern { circular: true, along: along("axis")?, step, count: n, reverse: base.reverse != (all < 0.0), ..base }
        }
        "follow" => {
            let of = &a["follow"];
            let comp = component(cad, of["component"].as_str().ok_or("follow needs the component, and a pattern or a sketch of its part.")?)?;
            let name = of["feature"].as_str().or(of["sketch"].as_str()).ok_or("follow needs the feature: a linear or circular pattern of the part, or a sketch with points.")?;
            let asm = &cad.asm.as_ref().ok_or("No assembly is open.")?.a;
            let doc = asm.comp(comp).and_then(|c| asm.slot(c.part)).map(|s| s.doc.clone()).ok_or("That component has no part.")?;
            let f = doc.features.iter().find(|f| f.name.eq_ignore_ascii_case(name)).ok_or_else(|| format!("Its part has no feature named {name}."))?;
            let driven = match f.kind {
                FeatureKind::Sketch { .. } => Driven::Sketch { comp, sketch: f.id, origin: false },
                FeatureKind::LinearPattern { .. } | FeatureKind::CircularPattern { .. } => Driven::Feature { comp, feature: f.id },
                _ => return Err(format!("{} is no linear or circular pattern, and no sketch.", f.name)),
            };
            Pattern { driven: Some(driven), ..base }
        }
        k => return Err(format!("There is no kind {k}: linear, circular or follow.")),
    };
    let id = crate::assembly::add_pattern(cad, p);
    commands::rebuild(cad, kernel);
    let x = cad.asm.as_ref().ok_or("No assembly is open.")?;
    if let Some(e) = x.error(id) {
        return Err(e.clone());
    }
    let p = x.a.patterns.iter().find(|p| p.id == id).ok_or("Nothing was made.")?;
    let made: Vec<String> = x.a.comps.iter().filter(|c| c.made_by.is_some_and(|m| m.pattern == id)).map(|c| x.a.comp_name(c.id)).collect();
    Ok(json!({ "pattern": p.name, "count": p.count, "created": made, "components_in_all": x.a.comps.len() }))
}
