export const REPO = 'https://github.com/mendylivium/MendyCAD'
export const LATEST = `${REPO}/releases/latest`
export const WINDOWS = `${LATEST}/download/mendy-cad-windows-x64-setup.exe`
export const WINDOWS_ZIP = `${LATEST}/download/mendy-cad-windows-x64.zip`
export const LINUX = `${LATEST}/download/mendy-cad-linux-x64.tar.gz`
export const MAC = `${LATEST}/download/mendy-cad-macos.dmg`
// The browser version, served by functions/app.
export const WEB_APP = '/app/'
export const DISCORD = 'https://discord.gg/XekzHcygUK'
export const KOFI = 'https://ko-fi.com/mendyliv'
export const EMAIL = 'contact@mendyfi.site'
export const VERSION = __VERSION__

export const PLUGINS = 'https://github.com/mendylivium/mendycad-plugins'

// The page of the plugins (plugins/index.html); piping comes first there.
export const piping = [
  ['Click two ports', 'Pick a port of the pump and one of the tank. Auto Route finds a square way between them, round what stands in between, and Solution shows the other ways there are.'],
  ['It follows the equipment', 'A route is a feature in the tree. Move the pump, and the pipes, elbows, flanges and valves come along. Any size can be changed later.'],
  ['Valves, tees and saddle clamps', 'Click where they go: the pipe is cut for them, and they keep their place when the route changes. A saddle clamp only drills the pipe. A tee or a clamp is a port to start the next route from, turned to the side you choose.'],
  ['Bolted together', 'Each joint of two flanges gets its bolts, washers and nuts, in the right size and number, counted in the bill of materials.'],
  ['A library to drag from', 'Flanges, valves, tees, reducers, elbows, caps, pumps and tanks. Drop one on a port and it takes the size of the port.'],
  ['Ready for the shop', 'The cut list gives the length and mass of each pipe, with stock lengths and weld gaps taken into account. Check Routes finds pipes that run into something, and each route can have its own color.'],
]
export const pipingFacts = [
  ['Steel', 'DN15 to DN200 (1/2 to 8 in): EN 10220 with PN16 flanges, or ASME B36.10 Schedule 40 and 80 with Class 150'],
  ['Plastic', 'Glued PVC-U in PN10 and PN16, with sockets, union ball valves and flange adapters'],
  ['Elbows', '90° and 45°, long or short radius, or a radius of your own'],
  ['AI', 'The AI assistant can lay the routes too'],
]
export const plugins = [
  {
    id: 'gears',
    title: 'Gear Generator',
    note: 'Comes with Mendy CAD',
    text: 'Spur, helical, herringbone and internal gears, racks, straight bevel gears, worms and worm wheels, with true involute teeth. Choose the module, the teeth, the face width and the bore; the gear is made as a part with its features, so it can be changed like any other.',
    alt: 'A helical gear made by the Gear Generator',
  },
  {
    id: 'keychain',
    title: 'Keychain Generator',
    note: 'From the catalog',
    text: 'Name keychains to 3D print. Type a name and pick a font: the letters stand on a base that follows them, in one piece, with a key ring and a border. The base and the letters are separate bodies, each in its own color.',
    alt: 'A two-color name keychain made by the Keychain Generator',
  },
]

// In the order of a real part: each is a row of the feature tree.
export const clips = [
  { id: 'sketch', row: 'Sketch1', title: 'Draw it, then dimension it', text: 'Lines, arcs, splines, slots and text, held together by relations. Geometry turns from blue to black as it becomes fully defined.' },
  { id: 'extrude', row: 'Boss-Extrude1', title: 'See the feature before you accept it', text: 'Type a depth and the yellow preview follows. Nothing is built until you press the check mark, and any value can be changed later.' },
  { id: 'indent', row: 'Indent1', title: 'Form one body around another', text: 'Indent makes a pocket in the shape of a tool body, with its own thickness and clearance. A section view shows the result.' },
  { id: 'assembly', row: 'Coupling.mcasm', title: 'Put parts together and move them', text: 'Mates decide what may move: here the shaft slides along its bore. Explode the assembly to see how it is put together.' },
  { id: 'motion', row: 'Motion Study 1', title: 'Make it move, and save it as a video', text: 'Key points on a time line move the components along their mates: here four drawers slide out on their rails and close again. Play it in the program, or save it as MP4 or GIF.' },
  { id: 'looks', row: 'Appearances', title: 'Make it look like the real thing', text: 'Plastics, metals, woods and glass for a part, a body or one face, under fourteen scenes with light and reflections.' },
  { id: 'drawing', row: 'Flange.mcdrw', title: 'Turn it into a drawing', text: 'Standard views come from the model. Draw a cutting line and place the section, then export to PDF or DXF.' },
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
  ['Simulation', 'Stress, factor of safety, fatigue, vibration, buckling, temperatures, drop tests, airflow and lighter shapes, of parts and bolted assemblies; motion with gravity, forces and contact'],
  ['CAM (experimental)', 'Toolpaths for CNC mills, routers and lathes: pockets, contours, holes, threads, engraving and 3D shapes, around vises and clamps, side after side; tried on the stock first, then written as G-code, with a job report to print for each setup. No part has been cut with it yet: run every program in the air first'],
  ['Drawings', 'Projected, section, detail, broken-out and cropped views; notes, balloons, tolerances, weld symbols; bill of materials, cut lists and hole tables'],
  ['Evaluate', 'Measure, mass properties, section view, interference and clearance checks, compare two parts, geometry check, draft and thickness analysis, zebra stripes and curvature'],
  ['Appearance', 'Appearances, decals and scenes; shaded, hidden lines removed or visible, wireframe'],
  ['Render', 'Photo-real pictures of parts and assemblies, traced on your own computer and denoised, with shadows and reflections on the floor; saved as PNG'],
  ['Working', 'Several documents open in tabs, named views, a selection filter, loops and tangent chains in one pick; unsaved work is kept and offered again after a crash'],
  ['Units', 'MMGS, CGS, MKS, IPS or custom for each document; type 1in, 3/8" or 2.5cm anywhere'],
  ['Plugins', 'Piping, gears and name keychains; installed from a catalog in the program, with their own tabs, features and part libraries. A plugin can be written in any language'],
  ['AI', 'A chat that builds in the open model, through Claude Code, Codex, Gemini CLI or another agent you have, your own API key, or a local model. Each step shows as it is done, every answer can be undone, chats are kept, and another assistant takes over if one fails. A built-in MCP server for other AI programs, off until you allow it'],
  ['Open', 'STEP, BREP, STL, OBJ and 3MF as solids; DXF as a sketch'],
  ['Save', 'Parts, assemblies and drawings; STEP, STL, OBJ and 3MF; GLB for web pages; PDF and DXF of drawings; videos of motion studies; renders as PNG'],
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
