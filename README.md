<p align="center">
  <img src="docs/images/banner.png" alt="Mendy CAD" width="760">
</p>

<p align="center">
  A parametric 3D CAD program for Windows and Linux: parts, assemblies and drawings.<br>
  Free, open source, written in Rust.
</p>

<p align="center">
  <a href="https://github.com/mendylivium/MendyCAD/releases/latest"><b>Download</b></a> ·
  <a href="https://cad.mendyfi.site/app/">Try in the browser (Beta)</a> ·
  <a href="#showcase">Showcase</a> ·
  <a href="#features">Features</a> ·
  <a href="#build-from-source">Build</a> ·
  <a href="https://discord.gg/XekzHcygUK">Discord</a> ·
  <a href="#help-with-the-development">Donate</a> ·
  <a href="#independence-and-trademarks">Independence</a>
</p>

---

Mendy CAD lets you draw a constrained sketch, turn it into a solid, and go back
to change any dimension later. Put parts together in an assembly, make them move,
and make drawings of them. If you have used SolidWorks, the workflow will
feel familiar: a feature tree, a PropertyManager, smart dimensions and the same
mouse and keyboard habits.

![A planetary gear turning in a motion study](docs/images/hero.webp)

> **Early software.** Mendy CAD is at version 0.12. Save often, and keep a STEP
> export of anything important.

## Showcase

### Parts with a history

Every feature stays in the tree, to be edited, reordered, suppressed, put in
folders or rolled back.

![A cast pump body and its feature tree](docs/images/part.webp)

### Sketches with relations and dimensions

Sketches turn fully defined as you add relations and driving dimensions.
Double-click a dimension to change it, or drive it with an equation.

![Editing a sketch of the pump body](docs/images/sketch.webp)

### Assemblies

Mates decide what may move: standard mates, gear, cam, screw, rack and pinion,
hinge and slot mates, with limits. Screws, nuts, washers, pins and bearings come
from the Design Library and drop into holes.

![A planetary gear and its mates](docs/images/assembly.webp)

### Motion studies

Motors, springs and keys over time, played in the window and saved as video.

![A rotary engine turning](docs/images/motion.webp)

As a Motion Analysis the parts have weight too: gravity, forces, springs with
damping, and parts that hit and rub against each other, with plots of what the
motors and mates bear.

### Simulation

The Simulation tab answers what a part or an assembly bears before it is made: stress
and factor of safety, vibration, buckling, temperatures, fatigue, a fall on the
floor, the push of the wind, and how it can be made lighter. The answer comes in
plain words beside the colored model. It is a guide for design, not a certificate.

![Air flowing around a bar](docs/images/simulation.webp)

### CAM (experimental)

The CAM tab turns a part into programs for a CNC mill, router or lathe: say how
it is held and which tools you have, and it plans the operations, makes the
toolpaths, tries them on the stock and shows what they leave or cut too deep.
It writes no G-code while it finds something wrong. **No part has been cut with
it yet.** Check every program, and run it in the air first.

### Drawings

Standard, section and detail views come from the model and follow it. Drag
views from the View Palette, add dimensions, notes and a title block, and
export PDF or DXF.

![A drawing of a pump housing with the View Palette](docs/images/drawing.webp)

### Realistic renders

Render Tools trace light on the CPU, with the appearances, a floor, shadows and
reflections.

![A rendered FPV quad drone](docs/images/render.webp)

### 3D printing

Post Process ▸ 3D Printing opens a part, some of its bodies or a whole assembly in
the slicer you use: Bambu Studio, OrcaSlicer, Prusa EasyPrint, or another you choose.

### AI Assistant

A chat beside the model that builds and changes what you describe. It works with
your Claude subscription through Claude Code, or with your own API key.

![The AI Assistant panel beside a part](docs/images/ai.webp)

### AI skills and access

A built-in MCP server lets Claude Code, Claude Desktop, Cursor and other AI
programs work in the open window, if you allow it. Nine skills teach them how
to model, change, check, assemble, simulate, draw, bend sheet metal and print with
Mendy CAD (Help → AI Skills). The skills are in [`skills`](skills).

![The skills in the AI Access window](docs/images/skills.webp)

### Start page

![Start page with recent parts, assemblies and drawings](docs/images/home.webp)

Examples are included in [examples](examples). The models in these pictures
were built through the MCP commands by the programs in
[crates/app/showcases](crates/app/showcases).

## Features

| Area | What you can do |
|---|---|
| **Sketch** | Lines, arcs, circles, rectangles, slots, polygons, ellipses, splines with tangent handles, and text; trim, extend, offset (with an outer silhouette of letters and faces, for keychain bases), mirror, fillet, chamfer, linked patterns, convert entities, intersection curves; pictures and DXF in a sketch; 3D sketches |
| **Relations** | Coincident, horizontal, vertical, parallel, perpendicular, collinear, tangent, concentric, equal, midpoint, symmetric, fix |
| **Boss and cut** | Extrude, revolve, sweep, loft (with guides, centerline and end constraints); draft, thin walls, two directions, up to a surface or vertex |
| **Applied features** | Fillet (also variable), chamfer, shell, rib, draft, dome, thread, wrap, indent, Hole Wizard, Move Face, split line, scale, flex (bend, twist, taper, stretch); mounting bosses, snap hooks, vents, lips and grooves for plastic parts |
| **Patterns** | Linear, circular, curve driven, sketch driven, fill, mirror |
| **Bodies** | Multibody parts, split, combine, move/copy, delete/keep, hide/show, Feature Scope |
| **Surfaces** | Extruded, revolved, swept, lofted, boundary, filled, planar, offset, mid and ruled surfaces, Freeform; knit, extend, trim, untrim; thicken and thickened cut, cut with surface, replace face; fillet, chamfer, patterns and mirror, delete face |
| **Sheet metal** | Base flange (plate, bent or rolled strip), lofted bends (hoods, transitions), edge, miter and swept flanges, hems, sketched bends, jogs, closed corners, reliefs and corner holes, tabs and slots, louvers, beads, dimples and forming tools of your own, K-factor and bend tables, Convert to Sheet Metal, Flatten, flat pattern as DXF with its bend lines |
| **Weldments** | Structural members from standard profiles (tubes, pipes, angles, channels, beams, bars) or your own, saved from a sketch, trim and extend, gussets, end caps, cut list |
| **Reference geometry** | Planes, axes, points, coordinate systems, connection points for pipes and other parts, helices, curves through points, projected curves |
| **Equations and configurations** | Global variables, text variables, equations that drive dimensions, also typed into any field; configurations, design tables and custom properties |
| **Evaluate** | Measure, mass properties, section view (hatched, with the part cut away faintly in sight), interference and clearance, geometry check, draft and thickness analysis, zebra stripes and curvature, compare documents |
| **Assemblies** | Insert parts, drag and rotate them, Move and Rotate Component; rigid or flexible subassemblies; coincident, parallel, perpendicular, tangent, concentric, lock, distance, angle, width, gear, cam, screw, rack and pinion, hinge and slot mates, with limits; linear, circular and feature, sketch, curve or chain driven component patterns; mirrored components (also opposite hand); edit a part among its neighbours; layout sketches in the assembly, to mate components to; replace components, Pack and Go; Save Bodies; exploded view, interference, drawings with a bill of materials |
| **Design Library** | One pane with standard hardware (ISO and inch screws, nuts, washers, pins and bearings), folders of your own parts, and the parts of plugins, with one search; drag them into holes, or let Smart Fasteners fill every hole |
| **Motion studies** | Rotary and linear motors (constant speed, distance, oscillating, data points), also relative to another component; springs; keys over time for positions, distance and angle mates, appearance, exploded view and camera; Autokey; animation wizard; video (MP4, needs ffmpeg), animated GIF or pictures. Motion Analysis: gravity, forces and torques, springs with damping, contact with friction and bounce; plots of motor torque and power, mate and contact forces, speeds and energy |
| **Simulation** | Static stress (displacement, factor of safety, animated bending), fatigue life, frequency, buckling, thermal, drop test, airflow (drag, pressure, flow lines) and topology (less material, saved as STL); fixtures, forces, pressure, torque, bearing loads, gravity, spin and heat; assemblies that are bonded, in contact with friction, or bolted |
| **CAM (experimental)** | 2.5 axis milling (face, pocket, slot mill and peel mill in loops, contour with tabs, side and spring passes, drill, tap and ream, helical bore, chamfer, thread mill, engrave, V-carve), 3 axis (adaptive clearance, flat area, parallel, Z level, constant stepover, radial, spiral, pencil mill, curve project), 4 axis (a part in a rotary axis, cut all round while it turns), 5 axis (a ball that leans along the shape, swarf milling of leaning walls), rest machining: each operation takes only what those before it left; operations sorted in the usual order, contain and avoid areas, linear, circular and mirrored patterns of operations, slower feed in corners, wear compensation (G41, G42), a tool library for every part, vises, clamps, screws and chucks that the tools go around, any orientation, several setups that go on with what the one before left, tilt tables, turning (face, rough, finish, bore, groove, thread, cut off); speeds and feeds by material; simulation of the stock, with checks for gouges, rapid moves into material and the holder; G-code for GRBL, LinuxCNC, Mach3, Fanuc, Haas and Sinumerik; a job report to print for each setup, with pictures, zero, fixtures and the tools of each program |
| **Drawings** | Standard, projected, auxiliary, section, detail, broken-out, broken, cropped and exploded views, of the open model or any other; View Palette; dimensions that can drive the part; notes, balloons, hole callouts, geometric tolerances, surface finish and weld symbols; hole, revision, body and cut list tables; title block with your own logo (PNG, JPEG, SVG), several sheets |
| **Appearance** | A library of appearances (metal, plastic, wood, glass, textures) for parts, bodies, features and faces, dragged onto the model or picked; decals, scenes with lights and reflections; shaded, hidden lines removed or visible, wireframe |
| **Render** | Final Render: a path tracer with a floor, shadows, reflections and denoising; saved as PNG |
| **3D printing** | Opens the part, the bodies or components picked, or the assembly without its screws in Bambu Studio, OrcaSlicer, Prusa EasyPrint or another slicer you choose; STL and 3MF |
| **Plugins** | Programs that add commands, such as the included Gear Generator; they can change parts and assemblies, follow what you move, add panels, file formats and themes; more from the plugin catalog under Options |
| **AI assistant** | Chat beside the model: say what to build, and it does it. With Claude Code (your Claude subscription), or your own API key for Claude, ChatGPT, Gemini, OpenRouter or a local model (Ollama). Right-click a face, edge, feature or component to attach a comment for it; attach pictures and text files |
| **AI access** | A built-in MCP server lets Claude and other AI programs build models in the open window, if you allow it (Tools → AI Access), with skills that teach them Mendy CAD |
| **Preferences** | System Options and Document Properties: units (MMGS, CGS, MKS, IPS or custom) for each document, colors, light or dark theme, floor grid and view cube, a View Selector around the model (Space), background, graphics, mouse, sketch and drawing defaults; a user profile for each person at the computer; type any unit anywhere (1in, 3/8", 2.5cm) |
| **Import** | STEP, BREP, STL, OBJ and 3MF as solids; meshes converted into real faces (Convert Mesh); DXF as a sketch; DWG where LibreDWG or the ODA File Converter is installed |
| **Files** | Native `.mcpart` parts, `.mcasm` assemblies and `.mcdrw` drawings, in tabs; PDF and DXF of drawings; STEP, STL, OBJ, 3MF, IFC and GLB (web pages) export, including one STL per body |
| **Updates** | Click the version in the title bar to download and install a new one |

A new document starts in millimeters. Equations are always in millimeters.

### Not available yet

Nothing that is curved two ways can be unrolled exactly: Lofted Bend is made of
flat facets, and Wrap on a ball keeps the lengths from the middle of its sketch.
Freeform pushes a face at points and leaves its edges where they are. A sheet metal
body that is mirrored joins its mirror image in the flat pattern only where their
first panels meet. A part for the forming tool must have one body that can be made
thicker by the sheet, so round its edges. Scale is the same in all directions.
A static simulation makes its mesh finer by itself where holes and fillets bear the
most; against textbook cases stress comes within about 4 % and bending within 3 %.
A simulation takes materials as springy: it tells when they yield, not what happens
after. CAM checks only the fixtures that are given to it, as simple shapes, and
takes hollows beneath the stock of a turned over setup as full; it does not know
the chuck of a rotary axis, nor the table of a 5 axis machine. IGES files are not read or written.

## Install

1. Get the latest archive from [Releases](https://github.com/mendylivium/MendyCAD/releases/latest):
   - **Windows:** `mendy-cad-windows-x64-setup.exe` (or the `.zip`, to run it without installing)
   - **Linux:** `mendy-cad-linux-x64.tar.gz`
   - **macOS (Experimental):** `mendy-cad-macos.dmg`, for Apple silicon and Intel
2. On Windows, run the installer. It needs no administrator, opens `.mcpart`,
   `.mcasm` and `.mcdrw` files by double-click, and shows them with a picture
   of the model in Explorer. Windows may warn about a program it does not know. On
   Linux, extract the archive.

On Linux, the included script adds Mendy CAD and its icon to the applications
menu, opens `.mcpart`, `.mcasm` and `.mcdrw` files by double-click, and shows
them with a picture of the model in file managers such as GNOME Files:

```bash
tar -xzf mendy-cad-linux-x64.tar.gz
./mendy-cad/install.sh
```

A file saved before version 0.14.7, or in the browser version, gets its picture when
it is opened. For whole folders at once: `mendy-cad --pictures <files or folders>`.

To undo it, run `./mendy-cad/install.sh --remove`. You can also run
`./mendy-cad/mendy-cad` without installing.

### On a Mac (Experimental)

Open the `.dmg` and drag Mendy CAD to Applications. It needs macOS 12 or later.

Mendy CAD is not registered with Apple, so the first start is refused with "Apple
could not verify…". This is needed once:

1. Click **Done** in that message (not *Move to Trash*).
2. Within the hour, open **System Settings ▸ Privacy & Security**, scroll down to
   the message about Mendy CAD, and click **Open Anyway**.
3. Confirm with your password or Touch ID. From then on it opens as any program.

Cmd does what Ctrl does on the other systems; Quit is Cmd + Q, so Force Rebuild
stays Ctrl + Q. Without a middle button, two fingers on the trackpad turn the
view, with Cmd they pan it, and pinching zooms. New versions are not installed by
the program itself: download the `.dmg` again. It is tested only on machines of
GitHub, so please [report](https://github.com/mendylivium/MendyCAD/issues) what
does not work on yours.

### In the browser (Beta)

[cad.mendyfi.site/app](https://cad.mendyfi.site/app/) runs Mendy CAD in
Chrome, Edge, Firefox or Safari, with nothing to install. It runs on your
computer, and nothing is uploaded. Save keeps parts, assemblies and drawings in
the browser, where Open finds them again; File > Download a Copy saves one as a
file, and Open > From this computer opens one. Files kept in the browser are
lost if its data is cleared. Unsaved work is kept as well, and offered back
when the page is opened again. The first start loads about 20 MB. The desktop program is
faster and has the AI assistant. The source is in [`web`](web).

## Controls

| Input | Action |
|---|---|
| Middle drag | Rotate |
| Ctrl + middle drag | Pan |
| Wheel, or Shift + middle drag | Zoom |
| F | Zoom to fit |
| Space | View orientation |
| Ctrl + 1 to 7 | Standard views |
| Ctrl + 8 | Normal to; again for the other side |
| S | Shortcut bar |
| Enter | Repeat the last command |
| Ctrl + B | Rebuild |

The full list is under **Help** in the application.

## Build from source

You need a current stable [Rust toolchain](https://rustup.rs), a C++17 compiler,
and an internet connection for the first build, which downloads prebuilt
OpenCASCADE libraries.

On Ubuntu or Debian, install the system libraries first:

```bash
sudo apt-get install g++ pkg-config libasound2-dev libudev-dev libwayland-dev libxkbcommon-dev
```

Then:

```bash
git clone https://github.com/mendylivium/MendyCAD.git
cd MendyCAD
cargo run --release
```

## How it is built

The application is written in Rust: the interface, the sketch constraint solver,
the parametric document and the feature logic. The exact solid geometry
underneath comes from OpenCASCADE, an open-source C++ kernel.

mendy-brep, a modelling kernel of our own in plain Rust, is in the desktop
version as an experiment: choose it under Tools ▸ Options ▸ General ▸ Modeling
kernel. Some shapes can still come out wrong with it, and what it cannot build is
built by OpenCASCADE. The browser version has OpenCASCADE alone.

| Part | Role |
|---|---|
| [`crates/document`](crates/document) | Pure Rust model: sketches, constraint solver, equations, features |
| [`crates/brep`](crates/brep) | mendy-brep, our own modelling kernel (experimental); also by itself in [mendylivium/mendy-brep](https://github.com/mendylivium/mendy-brep) |
| [`crates/kernel`](crates/kernel) | Rebuilds the features into solids, on OpenCASCADE |
| [`crates/kernel-brep`](crates/kernel-brep), [`crates/engine`](crates/engine) | The same on mendy-brep, and which of the two the application uses |
| [`crates/fea`](crates/fea) | Simulation: the mesher and the solvers |
| [`crates/cam`](crates/cam) | CAM: toolpaths, their check, and the programs for the machines (experimental) |
| [`crates/app`](crates/app) | User interface and 3D view |
| [`vendor/cadrum`](vendor/cadrum) | Rust bindings to OpenCASCADE, with small additions in Rust and C++ |

Built on [Bevy](https://bevyengine.org), [egui](https://github.com/emilk/egui),
[cadrum](https://github.com/lzpel/cadrum) and
[OpenCASCADE](https://dev.opencascade.org).

To build with mendy-brep alone, without OpenCASCADE and its C++:

```bash
cargo run --release --no-default-features --features own
```

## Website

The source of the website is in [`website`](website), with how to publish it on
Cloudflare Pages.

## Help with the development

If you like using Mendy CAD, you can help its development by
[donating on Ko-fi](https://ko-fi.com/mendyliv). Donations go into new features
and fixes for everyone who uses it. Bug reports and ideas are just as welcome.

## Bug reports and ideas

[Issues](https://github.com/mendylivium/MendyCAD/issues) are open to everyone: bugs,
questions, and features that you miss. For a bug, it helps to say

- the version (the number at the top right of the window) and your system,
- what you did, what happened, and what you expected,
- if you can, a screenshot and the file it happens with.

**Pull requests are not accepted**, and are closed without a review, so please do not
spend your time on one. Open an issue instead, and describe what is wrong or what you
would like. You are free to change your own copy, and to share it, as the
[license](#license) says.

## Independence and trademarks

Mendy CAD is a clean-room project made by a SolidWorks enthusiast who wanted a
familiar way of modeling in an open-source program.

- **It is not a copy of SolidWorks.** The workflow is inspired by using
  SolidWorks, but the code was written independently.
- **No SolidWorks material is used.** It contains no SolidWorks source code,
  binaries or artwork, and nothing was decompiled or reverse engineered to make
  it. The logo and icons are its own.
- **It has its own file format.** Mendy CAD does not read or write SolidWorks
  files. Exchange geometry through STEP or STL.

Mendy CAD is not affiliated with, endorsed by or sponsored by Dassault Systèmes.
SOLIDWORKS is a registered trademark of Dassault Systèmes SolidWorks
Corporation. The name is used here only to describe the inspiration for the
workflow.

## License

Mendy CAD is licensed under the [GNU General Public License v3.0](LICENSE.txt).
cadrum is licensed under [MIT](vendor/cadrum/LICENSE). Compiled binaries include
OpenCASCADE Technology, which is licensed under the LGPL 2.1 with an exception.
