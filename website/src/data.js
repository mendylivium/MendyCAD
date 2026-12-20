export const REPO = 'https://github.com/mendylivium/MendyCAD'
// The modelling kernel, in a repository of its own.
export const KERNEL = 'https://github.com/mendylivium/mendy-brep'
export const LATEST = `${REPO}/releases/latest`
export const WINDOWS = `${LATEST}/download/mendy-cad-windows-x64-setup.exe`
export const WINDOWS_ZIP = `${LATEST}/download/mendy-cad-windows-x64.zip`
export const LINUX = `${LATEST}/download/mendy-cad-linux-x64.tar.gz`
// The browser version, served by functions/app.
export const WEB_APP = '/app/'
export const KOFI = 'https://ko-fi.com/mendyliv'
export const VERSION = __VERSION__

// In the order of a real part: each is a row of the feature tree.
export const clips = [
  { id: 'sketch', row: 'Sketch1', title: 'Draw it, then dimension it', text: 'Lines, arcs, splines, slots and text, held together by relations. Geometry turns from blue to black as it becomes fully defined.' },
  { id: 'extrude', row: 'Boss-Extrude1', title: 'See the feature before you accept it', text: 'Type a depth and the yellow preview follows. Nothing is built until you press the check mark, and any value can be changed later.' },
  { id: 'indent', row: 'Indent1', title: 'Form one body around another', text: 'Indent makes a pocket in the shape of a tool body, with its own thickness and clearance. A section view shows the result.' },
  { id: 'assembly', row: 'Coupling.mendyasm', title: 'Put parts together and move them', text: 'Mates decide what may move: here the shaft slides along its bore. Explode the assembly to see how it is put together.' },
  { id: 'motion', row: 'Motion Study 1', title: 'Make it move, and save it as a video', text: 'Key points on a time line move the components along their mates: here four drawers slide out on their rails and close again. Play it in the program, or save it as MP4 or GIF.' },
  { id: 'looks', row: 'Appearances', title: 'Make it look like the real thing', text: 'Plastics, metals, woods and glass for a part, a body or one face, under fourteen scenes with light and reflections.' },
  { id: 'drawing', row: 'Flange.mendydrw', title: 'Turn it into a drawing', text: 'Standard views come from the model. Draw a cutting line and place the section, then export to PDF or DXF.' },
]

export const shots = [
  { id: 'exploded', alt: 'A flanged coupling, exploded, with its bolts and nuts', title: 'Exploded assembly' },
  { id: 'section', alt: 'Section view through the hub of a flange', title: 'Section view' },
  { id: 'looks', alt: 'A blue flange in the Rooftop scene', title: 'Appearance and scene' },
  { id: 'drawing', alt: 'An A4 drawing of a flange with section A-A', title: 'Drawing with a section' },
  { id: 'part', alt: 'A flange and its feature tree', title: 'Part and feature tree' },
  { id: 'sketch', alt: 'A sketch with two dimensioned circles', title: 'Sketch' },
  { id: 'home', alt: 'The start page with recent parts', title: 'Start page' },
  { id: 'ai', alt: 'The AI Assistant panel beside an assembly', title: 'AI Assistant' },
  { id: 'style', alt: 'The list of display styles', title: 'Display styles' },
]

export const areas = [
  ['Sketch', 'Lines, arcs, rectangles, slots, polygons, ellipses, splines, text; fillets and chamfers; five ways to trim, offset with capped ends, mirror, linear and circular patterns that stay linked to the first; relations and driving dimensions; pictures and DXF files to trace; save a sketch as DXF'],
  ['3D sketch', 'Lines drawn in space, snapped along X, Y and Z, onto the sketch and the model; paths for sweeps and weldments. Intersection and projected curves'],
  ['Features', 'Extrude, revolve, sweep, loft; fillet with several sizes or a variable size, chamfer by distances or angle, shell, rib, thread, wrap, indent, flex, draft, split line, move face; Hole Wizard with standard sizes; reference planes, axes, points and coordinate systems'],
  ['Plastic parts', 'Mounting bosses, snap hooks, vents, lip and groove'],
  ['Sheet metal', 'Base flange, rolled sheets, lofted bends, edge and miter flanges, hems, jogs, louvers, beads and own forming tools, K-factor; flatten, and the flat pattern as DXF with its bend lines'],
  ['Weldments', 'Structural members from standard tubes, pipes, angles, channels and beams along a sketch; trim and extend, gussets, end caps; a cut list'],
  ['Surfaces', 'Extruded, revolved, swept, lofted, boundary, filled, offset and ruled surfaces, Freeform; knit, trim, extend, thicken, cut with surface, replace face'],
  ['Patterns', 'Linear, circular, curve driven, sketch driven, fill, mirror'],
  ['Bodies', 'Multibody parts: split, combine, move or copy, delete or keep, Feature Scope, Save Bodies'],
  ['Design tables', 'Global variables, equations in any field, configurations with their own sizes, suppressed features and materials, custom properties'],
  ['Assemblies', 'Standard mates, distance and angle with limits, width, gear, cam, screw, rack and pinion, hinge, slot; component patterns, rigid and flexible subassemblies, exploded view; replace components, Pack and Go; make a component see-through to look inside'],
  ['Hardware', 'Screws, nuts, washers, pins and bearings in ISO and inch sizes. Drag one onto a hole and it takes the size and length, or let Smart Fasteners fill every hole'],
  ['Motion', 'Motion studies with key points and motors along the mates; play them, or save them as MP4, GIF or pictures'],
  ['Drawings', 'Projected, section, detail, broken-out and cropped views; notes, balloons, tolerances, weld symbols; bill of materials, cut lists and hole tables'],
  ['Evaluate', 'Measure, mass properties, section view, interference and clearance checks, compare two parts, geometry check, draft and thickness analysis, zebra stripes and curvature'],
  ['Appearance', 'Appearances, decals and scenes; shaded, hidden lines removed or visible, wireframe'],
  ['Render', 'Photo-real pictures of parts and assemblies, traced on your own computer and denoised, with shadows and reflections on the floor; saved as PNG'],
  ['Working', 'Several documents open in tabs, named views, a selection filter, loops and tangent chains in one pick; unsaved work is kept and offered again after a crash'],
  ['Units', 'MMGS, CGS, MKS, IPS or custom for each document; type 1in, 3/8" or 2.5cm anywhere'],
  ['AI', 'A chat that builds in the open model, through Claude Code, Codex, Gemini CLI or another agent you have, your own API key, or a local model. Each step shows as it is done, every answer can be undone, chats are kept, and another assistant takes over if one fails. A built-in MCP server for other AI programs, off until you allow it'],
  ['Open', 'STEP, BREP, STL, OBJ and 3MF as solids; DXF as a sketch'],
  ['Save', 'Parts, assemblies and drawings; STEP, STL, OBJ and 3MF; PDF and DXF of drawings; videos of motion studies; renders as PNG'],
]

// What mendy-brep, our own kernel, does, beside the text about it.
export const kernel = [
  ['Exact', 'Planes, cylinders, cones, spheres, tori and NURBS stay what they are: a hole is a cylinder, not a ring of triangles'],
  ['Solids', 'Extrude, revolve, sweep and loft with guide curves, helices and threads; union, cut and intersection; split by a surface'],
  ['Edges', 'Fillets of one size or a changing one, chamfers, around corners and over the faces beside them'],
  ['Walls', 'Shell, offset, draft, thicken, and surfaces that are knit into solids'],
  ['Files', 'Reads and writes STEP; meshes for STL, OBJ, 3MF and the screen'],
  ['Speed', 'Heavy operations and the parts of an assembly are shared out between the cores. Our 268 test parts, from brackets to a jeepney engine, are rebuilt in under a minute, where OpenCASCADE takes almost six'],
  ['Language', 'Rust throughout, without unsafe code and without C++. License GPL-3.0'],
]

// Whole projects made in the program, from the first sketch to the drawing.
export const projects = [
  {
    id: 'transmission',
    kind: 'Assembly, motion and drawing',
    title: '5-speed manual transmission',
    text: 'A car gearbox with all five speeds synchronized and reverse by an idler gear. The input shaft drives a countershaft cluster, which turns the speed gears free on the mainshaft. Three synchronizers with brass blocker rings, slid by forks on three shift rails, lock one gear at a time to the mainshaft. The lever moves through an H pattern, 1-2-3-4-5, neutral, then reverse. The case is see-through so the sleeves can be seen engaging and the output can be seen changing speed and direction.',
    facts: [
      ['Ratios', '3.73, 2.47, 1.57, 1.00, 0.85 and reverse 3.14; module 3 involute gears'],
      ['Parts', '27 parts, 75 components, 123 mates, bearings and screws from Hardware, no interference in any gear'],
      ['Used', 'Gear mates with ratios, distance mates driven by the motion study, Hardware, A1 drawings with sections, a detail, an exploded view and a bill of materials'],
    ],
    label: 'A see-through manual transmission shifting through first to fifth, neutral and reverse, its gears turning and its synchronizer sleeves sliding',
    shots: [
      { id: 'transmission-drawing', alt: 'An A1 general arrangement drawing of the manual transmission with views, an isometric view with balloons and a bill of materials', title: 'Drawing', w: 1600, h: 1131 },
      { id: 'transmission-sections', alt: 'An A1 drawing with sections through the transmission\'s shafts and gears, a detail of a synchronizer and the transmission data', title: 'Sections', w: 1600, h: 1131 },
    ],
  },
  {
    id: 'jeepney-engine',
    kind: 'Assembly, motion and drawing',
    title: 'Jeepney diesel engine',
    text: 'A four-cylinder direct-injection diesel of our own design, sized like the second-hand truck engines that power most Philippine jeepneys. A crankshaft with its rods and pistons, a camshaft in the block driven by gears, tappets, pushrods and rockers that open the valves in the firing order 1-3-4-2, an in-line injection pump with its lines and injectors, both manifolds, the oil pan and filter, and a belt that turns the water pump, the fan and the alternator. The block and head are see-through to show the valve train moving.',
    facts: [
      ['Size', '102 mm bore, 100 mm stroke, 3,268 cc'],
      ['Parts', '50 parts, 160 components, 202 mates'],
      ['Used', 'Cam and gear mates, patterns, sweeps, Hardware, motion study, A1 drawing with sections and a bill of materials'],
    ],
    label: 'A four-cylinder jeepney diesel engine turning, its block and head see-through: pistons, crankshaft, gears and valves moving',
    shots: [
      { id: 'jeepney-drawing', alt: 'An A1 general arrangement drawing of the jeepney engine with four views, a bill of materials and balloons', title: 'Drawing', w: 1600, h: 968 },
      { id: 'jeepney-app', alt: 'The jeepney diesel engine assembly and its feature tree in Mendy CAD', title: 'In the program', w: 1600, h: 968 },
    ],
  },
  {
    id: 'engine',
    kind: 'Assembly, motion and drawing',
    title: 'Single-cylinder four-stroke engine',
    text: 'A 163 cc air-cooled engine: a finned block and head, a piston with its rings and pin, a connecting rod with a bolted cap, a crankshaft with counterweights, an overhead camshaft turned at half speed by a timing belt, two valves, a spring, a spark plug and a flywheel. The block and head are made see-through to show the parts moving inside, then hidden.',
    facts: [
      ['Size', '68 mm bore, 45 mm stroke'],
      ['Parts', '17 parts with materials, 35 mates, standard M8 screws, bolts and nuts'],
      ['Used', 'Revolve, fins by pattern, gear and cam mates, Hardware, motion study, render, A3 drawing with a bill of materials'],
    ],
    label: 'A single-cylinder engine turning: first with its block and head see-through, then without them',
    shots: [
      { id: 'engine-render', alt: 'A render of the single-cylinder engine in aluminum, with its timing belt and flywheel', title: 'Render', w: 1600, h: 900 },
      { id: 'engine-drawing', alt: 'An A3 drawing of the engine with three views, a bill of materials and balloons', title: 'Drawing', w: 1600, h: 1000 },
    ],
  },
  {
    id: 'drone',
    kind: 'Parts, assembly and render',
    title: '5-inch FPV quad drone',
    text: 'A racing quad with carbon plates and arms, four 2306 motors, three-blade propellers lofted through airfoil sections, a flight stack, a camera, an antenna and a 6S battery held by a strap. Each part was modelled through the same tools the AI assistant uses, put together with mates, checked for interference, spun up in a motion study and rendered.',
    facts: [
      ['Size', '226 mm from motor to motor'],
      ['Parts', '11 parts, 23 components, no interference'],
      ['Used', 'Lofts through splines, text on faces, patterns, mates, motion study, render'],
    ],
    label: 'The quad drone being put together, its propellers turning, and a render of it',
    shots: [
      { id: 'drone-render', alt: 'A render of the quad drone with red propellers and blue motors', title: 'Render', w: 1600, h: 1000 },
      { id: 'drone-app', alt: 'The quad drone assembly and its feature tree in Mendy CAD', title: 'In the program', w: 1600, h: 1000 },
    ],
  },
]

export const keys = [
  ['Middle drag', 'Rotate'],
  ['Ctrl + middle drag', 'Pan'],
  ['Wheel', 'Zoom'],
  ['F', 'Zoom to fit'],
  ['Space', 'View orientation'],
  ['Ctrl + 1 to 7', 'Standard views'],
  ['Ctrl + 8', 'Normal to, and again for the other side'],
  ['S', 'Shortcut bar'],
  ['Enter', 'Repeat the last command'],
  ['Ctrl + B', 'Rebuild'],
]
