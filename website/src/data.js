export const REPO = 'https://github.com/mendylivium/MendyCAD'
export const LATEST = `${REPO}/releases/latest`
export const WINDOWS = `${LATEST}/download/mendy-cad-windows-x64-setup.exe`
export const WINDOWS_ZIP = `${LATEST}/download/mendy-cad-windows-x64.zip`
export const LINUX = `${LATEST}/download/mendy-cad-linux-x64.tar.gz`
// The browser version (Beta), served by functions/app.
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
  ['Sketch', 'Lines, arcs, rectangles, slots, polygons, ellipses, splines, text; fillets and chamfers; five ways to trim, offset, mirror, linear and circular patterns, repair; relations and driving dimensions; other sketches and model edges to convert and snap to'],
  ['Features', 'Extrude, revolve, sweep, loft; fillet with several sizes or a variable size, chamfer by distances or angle, shell, rib, thread, wrap, indent, flex, Hole Wizard with standard sizes; draft and thin walls'],
  ['Sheet metal', 'Base flange, rolled sheets, lofted bends, edge and miter flanges, hems, jogs, louvers, beads and own forming tools, K-factor; flatten, and the flat pattern as DXF with its bend lines'],
  ['Surfaces', 'Extruded, revolved, swept, lofted, boundary, filled, offset and ruled surfaces, Freeform; knit, trim, extend, thicken, cut with surface, replace face'],
  ['Patterns', 'Linear, circular, curve driven, sketch driven, fill, mirror'],
  ['Bodies', 'Multibody parts: split, combine, move or copy, delete or keep, Feature Scope, Save Bodies'],
  ['Equations', 'Global variables, text variables, equations that drive dimensions'],
  ['Assemblies', 'Standard mates, distance and angle with limits, width, gear, cam; component patterns, rigid and flexible subassemblies, exploded view, interference detection'],
  ['Motion', 'Motion studies with key points and motors along the mates; play them, or save them as MP4, GIF or pictures'],
  ['Drawings', 'Projected, section, detail, broken-out and cropped views; notes, balloons, tolerances, weld symbols; bill of materials and hole tables'],
  ['Evaluate', 'Measure, mass properties, section view, geometry check, draft and thickness analysis'],
  ['Appearance', 'Appearances, decals and scenes; shaded, hidden lines removed or visible, wireframe'],
  ['Units', 'MMGS, CGS, MKS, IPS or custom for each document; type 1in, 3/8" or 2.5cm anywhere'],
  ['AI', 'A chat that builds in the open model, through Claude Code, Codex, Gemini CLI or another agent you have, your own API key, or a local model. Each step shows as it is done, every answer can be undone, chats are kept, and another assistant takes over if one fails. A built-in MCP server for other AI programs, off until you allow it'],
  ['Open', 'STEP, BREP, STL, OBJ and 3MF as solids; DXF as a sketch'],
  ['Save', 'Parts, assemblies and drawings; STEP and STL; PDF and DXF of drawings; videos of motion studies'],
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
