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
  <a href="#help-with-the-development">Donate</a> ·
  <a href="#independence-and-trademarks">Independence</a>
</p>

---

Mendy CAD lets you draw a constrained sketch, turn it into a solid, and go back
to change any dimension later. Put parts together in an assembly, and make
drawings of them. If you have used SolidWorks, the workflow will
feel familiar: a feature tree, a PropertyManager, smart dimensions and the same
mouse and keyboard habits.

![A coupling that is moved and then exploded](docs/images/assembly.webp)

> **Early software.** Mendy CAD is at version 0.6.0. Save often, and keep a STEP
> export of anything important.

## Showcase

### Sketch with relations and dimensions

Sketches turn fully defined as you add relations and driving dimensions.
Double-click a dimension to change it, or drive it with an equation.

![A sketch with two dimensioned circles](docs/images/sketch.webp)

### Features with a live preview

Set the parameters in the PropertyManager, or drag the arrow in the view.
Nothing is built until you press the check mark.

![Boss-Extrude with its preview](docs/images/extrude.webp)

### Parts with a history

Every feature stays in the tree, to be edited, reordered, suppressed or rolled
back. The section view looks inside.

| Part | Section view |
|---|---|
| ![A flange and its feature tree](docs/images/part.webp) | ![Section view of the flange](docs/images/section.webp) |

### Assemblies

Mates decide what may move. Drag a component, look for interference, or explode
the assembly.

![An exploded coupling](docs/images/exploded.webp)

### Drawings

Standard views and sections come from the model, and follow it.

![A drawing of a flange with section A-A](docs/images/drawing.webp)

### Appearances and scenes

![A flange in blue plastic in the Rooftop scene](docs/images/looks.webp)

### Indent

Forms a body around another one.

![Section through an indent](docs/images/indent.webp)

### AI Assistant

A chat beside the model that builds what you describe, with your own API key or
a local model.

![The AI Assistant panel](docs/images/ai.webp)

### Start page

![Start page](docs/images/home.webp)

An example is included as [examples/flange.mendy](examples/flange.mendy).

## Features

| Area | What you can do |
|---|---|
| **Sketch** | Lines, arcs, circles, rectangles, slots, polygons, ellipses, splines and text; trim, extend, offset (with an outer silhouette of letters and faces, for keychain bases), mirror, fillet, chamfer, convert entities |
| **Relations** | Coincident, horizontal, vertical, parallel, perpendicular, collinear, tangent, concentric, equal, midpoint, symmetric, fix |
| **Boss and cut** | Extrude, revolve, sweep, loft; draft, thin walls, two directions, up to a surface or vertex |
| **Applied features** | Fillet, chamfer, shell, rib, thread, wrap, indent, Hole Wizard, scale, flex (bend, twist, taper, stretch) |
| **Patterns** | Linear, circular, curve driven, sketch driven, fill, mirror |
| **Bodies** | Multibody parts, split, combine, move/copy, delete/keep, hide/show, Feature Scope |
| **Surfaces** | Extruded, revolved, swept, lofted, boundary, filled, planar, offset, mid and ruled surfaces, Freeform; knit, extend, trim, untrim; thicken and thickened cut, cut with surface, replace face; fillet, chamfer, patterns and mirror, delete face, STEP and STL export |
| **Sheet metal** | Base flange (plate, bent or rolled strip), lofted bends (hoods, transitions), edge and miter flanges, hems, sketched bends, jogs, reliefs and corner holes, louvers, beads, dimples and forming tools of your own, K-factor, Flatten, flat pattern as DXF with its bend lines |
| **Reference geometry** | Planes, axes, helices, curves through points |
| **Equations** | Global variables, text variables, equations that drive dimensions |
| **Evaluate** | Measure, mass properties, section view, interference detection, geometry check, draft and thickness analysis |
| **Assemblies** | Insert parts, drag and rotate them; rigid or flexible subassemblies; coincident, parallel, perpendicular, tangent, concentric, lock, distance, angle, width, gear and cam mates, with limits; linear and circular component patterns, mirrored components (also opposite hand); edit a part among its neighbours; Save Bodies, which turns the bodies of a part into linked parts and an assembly; exploded view, interference, drawings with a bill of materials |
| **Motion studies** | Rotary and linear motors (constant speed, distance, oscillating, data points), also relative to another component; keys over time for positions, distance and angle mates, appearance, exploded view and camera; Autokey; animation wizard; video (MP4, needs ffmpeg), animated GIF or pictures. No forces, gravity or contact yet: the mates decide what moves |
| **Drawings** | Standard, projected, auxiliary, section, detail, broken-out, broken, cropped and exploded views; dimensions that can drive the part; notes, balloons, hole callouts, geometric tolerances, surface finish and weld symbols; hole, revision and body tables; title block, several sheets |
| **Start page** | Recent parts, assemblies and drawings, each with a picture |
| **AI access** | A built-in MCP server lets Claude and other AI programs build models in the open window, if you allow it (Tools → AI Access) |
| **AI assistant** | Chat beside the model: say what to build, and it does it. With your own API key for Claude, ChatGPT, Gemini, OpenRouter or a local model (Ollama). Right-click a face, edge, feature or component to attach a comment for it; attach pictures and text files |
| **Preferences** | System Options and Document Properties: units (MMGS, CGS, MKS, IPS or custom) for each document, colors, background, graphics, mouse, sketch and drawing defaults; type any unit anywhere (1in, 3/8", 2.5cm) |
| **Appearance** | DisplayManager: a library of appearances for parts, bodies and faces (metal, plastic, wood, glass, textures), decals, scenes with lights and reflections; shaded, hidden lines removed or visible, wireframe |
| **Import** | STEP, BREP, STL, OBJ and 3MF as solids; DXF as a sketch; DWG where LibreDWG or the ODA File Converter is installed |
| **Files** | Native `.mendy` parts, `.mendyasm` assemblies and `.mendydrw` drawings; PDF and DXF of drawings; STEP and STL export, including one STL per body |

A new document starts in millimeters. Equations are always in millimeters.

### Not available yet

Nothing that is curved two ways can be unrolled exactly: Lofted Bend is made of
flat facets, and Wrap on a ball keeps the lengths from the middle of its sketch.
Freeform pushes a face at points and leaves its edges where they are. A sheet metal
body that is mirrored joins its mirror image in the flat pattern only where their
first panels meet. A part for the forming tool must have one body that can be made
thicker by the sheet, so round its edges. Scale is the same in all directions.

## Install

1. Get the latest archive from [Releases](https://github.com/mendylivium/MendyCAD/releases/latest):
   - **Windows:** `mendy-cad-windows-x64-setup.exe` (or the `.zip`, to run it without installing)
   - **Linux:** `mendy-cad-linux-x64.tar.gz`
2. On Windows, run the installer. It needs no administrator, and opens `.mendy`,
   `.mendyasm` and `.mendydrw` files by double-click. Windows may warn about a program
   it does not know. On Linux, extract the archive.

On Linux, starting with version 0.1.5, the included script adds Mendy CAD and
its icon to the applications menu:

```bash
tar -xzf mendy-cad-linux-x64.tar.gz
./mendy-cad/install.sh
```

To undo it, run `./mendy-cad/install.sh --remove`. You can also run
`./mendy-cad/mendy-cad` without installing.

### In the browser (Beta)

[cad.mendyfi.site/app](https://cad.mendyfi.site/app/) runs Mendy CAD in
Chrome, Edge, Firefox or Safari, with nothing to install. It runs on your
computer, and nothing is uploaded. Save keeps parts, assemblies and drawings in
the browser, where Open finds them again; File > Download a Copy saves one as a
file, and Open > From this computer opens one. Files kept in the browser are
lost if its data is cleared. Unsaved work is kept as well, and offered back
when the page is opened again. The first start loads about 18 MB. The desktop program is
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

| Part | Role |
|---|---|
| [`crates/document`](crates/document) | Pure Rust model: sketches, constraint solver, equations, features |
| [`crates/kernel`](crates/kernel) | Rebuilds the features into solids |
| [`crates/app`](crates/app) | User interface and 3D view |
| [`vendor/cadrum`](vendor/cadrum) | Rust bindings to OpenCASCADE, with small additions in Rust and C++ |

Built on [Bevy](https://bevyengine.org), [egui](https://github.com/emilk/egui),
[cadrum](https://github.com/lzpel/cadrum) and
[OpenCASCADE](https://dev.opencascade.org).

## Website

The source of the website is in [`website`](website), with how to publish it on
Cloudflare Pages.

## Help with the development

If you like using Mendy CAD, you can help its development by
[donating on Ko-fi](https://ko-fi.com/mendyliv). Donations go into new features
and fixes for everyone who uses it. Bug reports and code are just as welcome.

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
