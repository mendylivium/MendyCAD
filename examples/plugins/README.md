# Mendy CAD plugins

A plugin is a program of its own. Mendy CAD runs it with the model and shows
what it answers. Plugins run in the desktop program only, not in the browser.

A plugin can:

- add **commands** to the menus and to the CommandManager, which ask for
  values and picks in a dialog, and make new parts, write files, or
  **change the open part or assembly** as one step to undo;
- place, make, mate and remove **components**, and be run again when the user
  moves what they are connected to;
- **make features** that are edited in the tree and follow the model;
- **bring a library** of parts to drag onto ports, and a ribbon tab of its own;
- **keep data of its own** in the part or assembly;
- be used by the **AI assistant** and by AI programs over MCP: each command
  is a tool;
- open and export **file formats** of its own (File ▸ Open, File ▸ Export);
- show **panels** docked at the side of the window;
- bring **color themes** (Options ▸ General).

`model-report/` is a small example; `workshop-kit/` has a command, a file format,
a panel and themes; `pipe-run/` works in assemblies.

## Where plugins go

Each plugin is a folder of its own, with a `plugin.json`, in:

| System  | Folder |
|---------|--------|
| Windows | `%APPDATA%\Mendy CAD\plugins\` |
| macOS   | `~/Library/Application Support/Mendy CAD/plugins/` |
| Linux   | `~/.local/share/mendy-cad/plugins/` |

Plugins that come with Mendy CAD (the Gear Generator) are in `plugins/` next to
the program (on Linux, after `install.sh`, in `~/.local/lib/mendy-cad/plugins/`).
More folders can be named in the `MENDY_PLUGINS` environment variable. A
plugin of yours with the same name comes first.

**Tools ▸ Options ▸ Plugins** has two tabs:

- **Installed** shows the folder and can open it. It lists the plugins found,
  removes the ones you installed, and says why a folder could not be read.
  Press **Reload** after adding a plugin by hand.
- **Available** lists the plugins in the catalog of the
  [mendycad-plugins](https://github.com/mendylivium/mendycad-plugins)
  repository, with a search box. **Install** downloads the ZIP for your system,
  checks its SHA-256 checksum, and unpacks it into your plugin folder.
  **Update** appears when the catalog has a newer version.

**Install from File…** installs a plugin from its ZIP. The ZIP holds the
`plugin.json`, either at its top or in one folder. Set `MENDY_PLUGIN_INDEX` to
the URL or path of another `index.json` to use a catalog of your own.

## What a plugin is allowed

Before a plugin is installed, Mendy shows what it asks for, read from its
`plugin.json`: that it runs a program, reads the model (and as what), changes
the open part or assembly (which commands), runs by itself or asks about the
model, makes parts and files, opens or exports file
formats, adds themes and panels, and works for the AI. You can untick
**Let the AI assistant use its commands**. A plugin put in the folder by hand
is asked about the first time it is used, and an update that asks for more
is asked about again; a new version alone is not. The plugins that come with
Mendy are not asked about.

A plugin may also say what it does besides, shown with the rest:

```json
"permissions": { "network": true, "files": ["~/Documents/Laser"], "about": "Uploads the parts to your cutting service." }
```

Mendy cannot hold a program to any of this: it runs as you do, with your
files. Only allow plugins you trust. What you allowed is kept in
`plugin-grants.json` beside the plugin folder; **Installed** shows it under
**What it asks for**.

## plugin.json

```json
{
  "name": "Model Report",
  "version": "1.0",
  "author": "You",
  "icon": "icons/report.png",
  "about": "What the plugin does.",
  "run": ["python3", "report.py"],
  "commands": [
    { "id": "report", "title": "Model Report", "menu": "Tools",
      "format": "stl", "about": "Shown when the mouse is over the menu item." }
  ]
}
```

- `run`: the program and its arguments. It runs in the plugin's folder, and a
  program found in that folder is used before one on the PATH.
- `menu`: `"Post Process"` puts the command in Post Process, next to
  3D Printing (in the Tools menu and in the right-click menu of a body).
  Anything else puts it in **Tools ▸ Plugins**.
- `feature`: a name like `"Route"`: what it makes is a feature (see
  [Features](#features)).
- `ribbon`: the CommandManager tab of its button. Left out, it is in the
  **Plugins** tab, in a group of its plugin (one whose buttons are elsewhere has one
  button there, which goes to its tab);
  `"Features"`, `"Sketch"`, `"Surfaces"`, `"Sheet Metal"`, `"Weldments"`,
  `"Assembly"`, `"Evaluate"` or `"Render Tools"` put it after that tab's own
  buttons; `"none"` gives it no button. Any other name is a tab of the plugin's
  own, shown where its commands can be used.
- `edits`: `"part"` (or `true`), `"assembly"` or `["part", "assembly"]`: what it
  may change (see below).
- `draws`: `true` lets it answer with sheets for the drawing of the model (see
  [Making drawings](#making-drawings)).
- `follows`: `true` runs it again when the user changes an assembly it keeps
  data in (see [Following what the user moves](#following-what-the-user-moves)).
- `asks`: `true` lets it ask about the model while it runs (see
  [Asking about the model](#asking-about-the-model)).
- `ai`: `false` keeps the AI from using it (it may by default).
- `format`: how the model is given to the plugin: `3mf`, `stl`, `step`, `obj`,
  or empty for no file. Sizes are in millimetres.
- `icon`, for the plugin or for a command: a PNG in the plugin's folder (about
  128 × 128, transparent), or the name of one of Mendy's icons: `text`,
  `font`, `circle`, `hole`, `keyring`, `border`, `offset`, `color`, `gear`,
  `size`, `helix`, `thread`, `extrude`, `height`, `sketch`, `part`, `plate`,
  `rect`, `teeth`, `pattern`, `angle`, `rotate`, `print`, `filament`,
  `fillet`, `chamfer`, `table`, `report`, `mass`, `info`, `open`, `save` and
  `theme`. It is shown in the menu, on its button and at the top of the
  dialog.

`"mendy": "0.21"` beside the `name` is the oldest Mendy CAD the plugin works
with: an older one says so instead of running it.

## What the plugin is sent

One line of JSON on its standard input:

```json
{ "command": "report", "input": "/tmp/mendy-plugins/…/Part1.stl", "format": "stl",
  "units": "mm", "document": "Part1", "work_dir": "/tmp/mendy-plugins/…",
  "plugin_dir": "…/plugins/model-report", "mendy_version": "0.9.0",
  "keep_dir": "…/plugin-files/model-report", "language": "fr-FR", "inputs": { … } }
```

`language` is the one chosen under Tools > Language (`en-US`, `pt-BR`,
`es-ES`, `de-DE`, `fr-FR`, `zh-CN`, `ja-JP`, `ru-RU`, `it-IT`, `ko-KR`). Name
what you make in it if you can, but keep what your plugin goes by apart from
its name (in the tag or the data of a component): the language may be another
one the next time.

`keep_dir` is where the plugin may keep files of the user, as a price list: its own
folder, `plugin_dir`, is replaced by each update, this one never. Make it if it is
not there yet.

## What the plugin answers

Lines of JSON on its standard output:

- `{"progress": 0.4, "message": "Reading"}` while it works (both are optional);
- `{"ok": true, "message": "Done", "files": ["report.txt"]}` at the end, or
- `{"error": "What went wrong"}`.

Files may be given relative to `work_dir`. Mendy shows them with Open and
Open Folder. Other lines, and standard error, are kept as the plugin's output
and shown when it fails. Cancel stops the program.

## Asking for values

A command with `inputs` asks for them in a dialog before the program runs,
and remembers them while Mendy is open:

```json
"inputs": [
  { "id": "type", "label": "Type", "kind": "choice", "options": ["Spur", "Helical"], "default": "Spur" },
  { "id": "teeth", "label": "Teeth", "kind": "integer", "default": 20, "min": 6, "max": 400 },
  { "id": "helix_angle", "label": "Helix angle", "default": 20, "unit": "°",
    "about": "Shown when the mouse is over it.", "show": { "type": ["Helical"] } }
]
```

`kind` is one of:

- `number` (the default) or `integer`: `min`, `max`, `step` and `unit` can be given.
- `choice`, from `options`. With `"style": "tiles"` the options are shown as
  cards to click, each with its picture from `option_icons`
  (`{"Spur": "icons/spur.png"}`; a PNG or one of Mendy's icon names).
- `bool`.
- `text`. With `"multiline": true` it is a box of several lines.
- `file`: a path with a **Browse…** button. `filters` gives the extensions,
  for example `["ttf", "otf"]`.
- `color`: `"#rrggbb"`, picked with a color button.
- `selection`: things picked in the window, as in a PropertyManager box:
  `filters` names their kinds (`face`, `edge`, `body`, `feature`, `sketch`,
  `plane`, `component`; faces and edges if left out), `min` and `max` how many. What is
  selected when the dialog opens goes into the first such box; a click on
  a box makes the window's picks go to it. Each pick is sent as
  `{"kind": "face", "name": "Face<3>", "point": [x, y, z], ...}`: a point on
  it, which modelling commands pick it by again, and for a face its `normal`
  (flat ones), `center`, `area`, `radius`; for an edge its `from`, `to`,
  `middle`, `length`. In an assembly each has its `component` and the `id` of
  that, and a click on any face of a component picks it for `component`.
- `points`: places in space, clicked in the window or typed: the middle of a
  round edge (the port of a pump), a corner, a point on an edge or a face, or a
  place in the open. With `"path": true` they are joined by lines, and a point
  in the open is square to the last one. `min` and `max` say how many. Each is
  sent as `{"kind": "center", "point": [x, y, z], "direction": [0, 0, 1],
  "radius": 30, "component": "Pump<1>", "on": {"id": 3, "point": [...],
  "direction": [...]}}`. `kind` is `center`, `vertex`, `edge`, `face` or `free`;
  `direction` is the way out of the flat face there; `on` is the same place in
  the component's own axes, which stays true when it is moved.
- `group`: a heading over the inputs after it, up to the next group. It has an
  `icon` and `about`, folds, and starts folded with `"closed": true`. It sends
  no value.

Any input can have an `icon`, shown before its label. `show` asks for an input
(or a group) only while the named inputs have one of the values given: strings
for a choice, `true` or `false` for a bool. The request then has
`"inputs": {"type": "Helical", "teeth": 20, "helix_angle": 20}`.
The Gear Generator's `plugin.json` (`plugins/gear-generator/`) uses most of these.

## Making a part

Instead of files, a plugin may answer with a part, made of Mendy's modelling
commands (the same as the AI uses: see `list_commands` over MCP):

```json
{ "ok": true, "message": "Spur gear, pitch diameter 40 mm",
  "part": { "name": "Spur Gear m2 z20", "steps": [
    { "tool": "create_sketch", "args": { "plane": "front", "name": "Profile",
      "entities": [{ "type": "circle", "center": [0, 0], "diameter": 40 }] } },
    { "tool": "extrude", "args": { "sketch": "Profile", "depth": 20, "name": "Gear" } }
  ] } }
```

Mendy opens a new part (the one in front stays open in its tab) and makes it
one step at a time, so it keeps its feature tree and can be edited. Only
modelling commands may be used: create_sketch, add_relations, extrude, box,
cylinder, revolve, fillet, chamfer, shell, hole, linear_pattern,
circular_pattern, mirror, reference_plane, add_feature, edit_feature,
set_equations, set_dimension, rename_feature, suppress_feature, show_feature
and set_appearance. A step that fails stops it, and says which.

`plugins/gear-generator/` in the source is such a plugin, written in Rust.

## Changing the open part

A command with `"edits": "part"` may answer with changes to the part in front,
made with the same modelling commands (and `delete_feature`, `repair_sketch` and
`set_configurations`):

```json
{ "ok": true, "message": "3 edges rounded",
  "edit": { "steps": [ { "tool": "fillet", "args": { "edges": [[20, 0, 10]], "radius": 2 } } ] } }
```

All its steps are one step to undo. If one fails, none is kept and the part
is as it was. Its request carries the part as the AI's `get_state` gives it
(`"model"`: features, bodies, dimensions), what is selected (`"selection"`,
picks as above) and what the plugin kept in it (`"data"`).

## Changing the open assembly

With `"edits": "assembly"` the steps change the assembly in front, again as one
step to undo. `"model"` then has the `components`, each with its `id` (which it
keeps), `name`, `position`, the directions its own axes point in (`x_axis`,
`y_axis`, `z_axis`), `fixed`, `hidden`, `suppressed`, `file`, `boxes` (the lowest and
highest corner of each of its bodies, in the assembly), its `tag` if this plugin made it, and in `data` what this plugin keeps in its part.

| Step | What it does |
|------|--------------|
| `make_component` | A part made of modelling `steps`, which lives in the assembly: `name`, `steps`, `position`, `z_axis` and `x_axis` (or `rotation_deg`), `tag`, `fixed` (it is, unless `false`), `hidden`, `data`, `color` (`[r, g, b]`, 0 to 1: of this component alone, so that the same part in two colors is one article), `group` (the name of the group it belongs to, as a network of pipes; `""` takes it out), `properties` (`{"PartNo": "4711", "Description": "…"}`, custom properties of the part, for the bill of materials) and `run` (see below) |
| `insert_component` | A part or subassembly from a file: `path` (relative to the plugin's folder, or absolute), `position`, `z_axis` and `x_axis` (or `rotation_deg`), `tag`, `fixed`, `hidden`. From 0.21.9 also `color`, `group` and `properties`, as `make_component` has them: they belong to these components, the file is not changed. Many copies of a file are quick: it is read once, and the assembly is built at the end |
| `clear_components` | Removes the plugin's own components whose tag starts with `prefix`, but not those in `keep` |
| `move_component`, `delete_component` | As the AI's commands |
| `add_mate`, `delete_mate` | As the AI's commands |
| `insert_hardware`, `smart_fasteners` | As the AI's commands |

```json
{ "tool": "make_component", "args": { "tag": "run1/pipe1", "name": "Pipe 48.3 x 3.2 L500",
    "position": [0, 0, 150], "z_axis": [0, 0, 1], "steps": [
      { "tool": "cylinder", "args": { "diameter": 48.3, "height": 500 } },
      { "tool": "cylinder", "args": { "diameter": 41.9, "height": 500, "cut": true } } ] } }
```

A **tag** is a name the plugin gives a component, to find it again. A step with a
tag that is there already changes that component instead of adding one: it is
moved, and its part is made again only if the steps are others. Its mates stay.
So a plugin may answer with all of its components each time. Where a component
is named, `"#run1/pipe1"` means the one with that tag. Components made with the
same name and steps share one part, and are counted together in a bill of
materials.

A pipe, a cable or a duct has a `run`: `[[0, 0, 0], [0, 0, 500]]`, from where to where it
goes in its own axes, the way of the flow. With `"properties": {"Size": "d110 PN10",
"Length": "500"}` a drawing can write the size, the length, the slope and an arrow
beside it.

## Making drawings

A command with `"draws": true` may answer with sheets for the drawing of the
document in front, made with the tools the AI draws with:

```json
{ "ok": true, "message": "Plans made",
  "drawing": { "name": "Plans", "steps": [
    { "tool": "drawing_sheet", "args": { "name": "General", "paper": "A3", "scale": [1, 250], "title_block": { "title": "General plan" } } },
    { "tool": "drawing_view",  "args": { "kind": "top", "at": [208, 175], "right": [0, 0, -1], "up": [-1, 0, 0] } },
    { "tool": "drawing_sheet", "args": { "new": true, "name": "Zone 1", "scale": [1, 100] } },
    { "tool": "drawing_view",  "args": { "kind": "top", "at": [208, 175], "only": "Zone 1" } },
    { "tool": "drawing_table", "args": { "at": [20, 280], "rows": [["Mark", "Qty"], ["B1", 4]] } }
  ] } }
```

- The tools are `drawing_sheet`, `drawing_view`, `drawing_note`,
  `drawing_table` (rows of your own, its upper left corner at `at`),
  `drawing_line` (`points`, `style`, `closed`) and `drawing_group_sheets`.
  Places are in mm of paper from the lower left corner of the sheet.
- The first step is on an empty sheet already; `"new": true` begins each one
  after it. `"scale"` is `[paper, model]`, for the sheet or for one view.
- The sheets are the plugin's own, beside those the user has. Run again, the
  command makes a sheet of the same name anew in its place. What the user put
  on it (dimensions, notes, views, fields of the title block you leave alone)
  stays, and a sheet the command makes no more goes.
- All of it is one step to undo. If a step fails, nothing is changed.
- With `"edit"` or `"part"` in the same answer, that is done first, and the
  sheets show the model as it is then.

## Features

With `"feature": "Route"` (and `"edits"`) what a command makes is a feature: `Route1` in
the tree, with **Edit Feature**, **Suppress**, **Rename** and **Delete**, as Mendy's own.
Its inputs are asked for in the panel at the left; in an assembly the model shows what they
make while they are set.

The plugin answers the whole feature from its `inputs` alone, each time:

- the request has `"feature": {"id": 3, "name": "Route1", "new": false}`, and in `"data"` what
  the last answer kept with it (`"edit": {"steps": [...], "data": ...}`);
- points in the open that go along with what it makes, as a valve on a pipe that was moved, are
  given back in `"inputs"` of the `"edit"`: `{"valves": [[x, y, z]]}`, a place for each point of
  that input. They are there when the feature is edited next;
- give each component a `tag`. One made with the same tag and the same steps stays, one with
  other steps is made again and keeps its mates, and one that is not in the answer is removed.
  Mates the feature made are made again each time;
- it may move, delete or change only what it made itself;
- when a component its points or picks are on is moved, Mendy asks again by itself, with
  `"event": "changed"` and the inputs where they are now. An error is shown at the feature in
  the tree, and what was there stays.

In a part, a feature is a group of features in the tree, made with **OK**. Edited, the part
is rolled back to it, and what was built on it finds it again. **Dissolve into Features**
leaves them as if the user had made them. `set_equations`, `set_configurations` and
`delete_feature` cannot be used in a feature.

Every request of a plugin that edits has its `"features"` in the document: `id`, `name`,
`command`, `inputs`, `data`, `suppressed` and `error`. A panel can list them.

## Ports

A port is where something else connects to a part: a name, a place, a direction out of the
part, and a size and kind that plugins agree on. `make_component` takes them:

```json
"ports": [{"name": "out", "at": [0, 0, 40], "direction": [0, 0, 1], "size": "DN40", "kind": "pipe", "depth": 0}]
```

In a feature of a part, the step `add_port` adds one; it goes with the feature. The AI gives
the user's own parts ports with `set_ports`. While points are picked, ports are shown with an
arrow and are picked first: such a point has `"kind": "port"`, a `direction`, and `"port"`
with its name, size, kind and depth. It stays on the port when the part changes. Each
component in the request has its `ports`, where they are in the assembly.

## A library of parts

```json
"library": {
  "title": "Fittings", "ribbon": "Piping", "icon": "list",
  "items": [
    { "id": "gate-dn40", "group": "Valves", "label": "Gate valve DN40", "command": "fitting", "inputs": { "type": "Gate valve", "size": "DN40" } },
    { "id": "pump", "group": "Equipment", "label": "Pump", "part": "parts/pump.mcpart", "icon": "pump.png" }
  ]
}
```

Its button opens a pane at the right to drag the parts from. An item with a `command` opens
that command with these inputs, and with the place it was dropped at the first of its
`points`. An item with a `part` file is placed: its first port against the port it is dropped
on, or its origin on the point.

## Keeping data

`"data"` in an `"edit"` is kept in the part or assembly, in its file, and is sent
with the plugin's next request about it. `null` removes it. It is JSON of the
plugin's own, up to 4 MB, and is undone with the edit. Data kept in a part comes
along into assemblies, as the `data` of the component: a plugin can mark the
ports of a pump once, in its part.

## Following what the user moves

A command with `"follows": true` (and `"edits": "assembly"`) is run again by
Mendy when the user moves, adds, changes or removes a component that is not
the plugin's own, in an assembly the plugin keeps data in. The request has
`"event": "changed"` and no `inputs`. What it answers belongs to the user's
change: one Undo takes back both. If nothing needs changing, answer without an
`"edit"`.

## Asking about the model

The input of a plugin is closed after the request. With `"asks": true` it stays
open, and the program may ask before it answers, as often as it likes:

```json
{ "ask": "check_interference", "args": {}, "id": 1 }
```

It then reads one line: `{"answer": 1, "result": ...}` or `{"answer": 1, "error":
"..."}`. It may ask `get_state`, `list_faces`, `list_edges`, `get_feature`,
`list_dimensions`, `list_equations`, `list_configurations`, `measure`,
`mass_properties` and `check_interference`; the arguments and results are those
of the AI's commands. Such a program must read its request as one line, not to
the end of its input. Panels may ask too.

## For the AI

Each command of a plugin you allowed for the AI is a tool of the assistant
and of MCP, named `plugin_<plugin>_<command>` (letters and digits, `_` for
the rest: `plugin_workshop_kit_round`). Its inputs are the arguments, with
their kinds, limits and choices; a selection is given as points on the faces
or edges, or names of features, bodies, planes or components, and `points` as
[x, y, z]. The AI's request has
`"ai": true`. It is run as from its menu, without the dialog; the AI is told
the message, the files, and the part made or changed.

For a feature, `feature` names the one to change, and only the inputs that are to be others
are given. The AI sees them as `plugin_features` in `get_state`, suppresses, renames and
deletes them with `plugin_feature`, and puts library parts in place with `library_items`.

`"skills": ["skills/piping.md"]` brings instructions for the AI: a Markdown file with a
`description:` line that says when to read it. It is offered as the skill `plugin-piping`.

## File formats

```json
"formats": [{ "id": "boxes", "name": "Box List", "extensions": ["boxes"],
              "import": true, "export": true, "via": "stl" }]
```

With `import`, File ▸ Open lists the extensions, and such a file is given to
the program: `"command": "boxes", "action": "import", "input": "/…/file.boxes"`.
It answers with a part, or with files of a kind Mendy opens itself (STEP,
STL…), the first of which is opened. A plugin cannot take over a kind Mendy
opens itself. With `export`, File ▸ Export has **Box List (BOXES)...**:
Mendy asks where to save it, writes the model as `via` (`step`, the default,
`stl`, `3mf` or `obj`) and sends `"action": "export", "input": the model,
"output": where to write`.

## Panels

```json
"panels": [{ "id": "info", "title": "Model Info", "format": "stl", "refresh": true }]
```

A panel is opened from **Tools ▸ Plugins** or its button in the Plugins tab,
and docks at the right. Mendy draws it from what the program answers. The
program is asked when the panel opens, when a button in it is clicked, a row
of a table is clicked, a `"live"` field is changed, and, with `refresh`,
when the model changes. The request has the model as `format` gives it
(and `"model"`, `"selection"` and `"data"` with `"edits"`), and

```json
"panel": { "id": "info", "event": { "type": "button", "id": "report" }, "values": { "density": 7.85 } }
```

(`type` is `open`, `button`, `row` with `row`, `change`, or `refresh`). It
answers

```json
{ "ok": true, "message": "…", "panel": { "title": "Model Info", "items": [
    { "kind": "heading", "text": "Size" },
    { "kind": "table", "id": "size", "columns": ["", "mm"], "rows": [["X", 40], ["Y", 30]] },
    { "kind": "label", "text": "Volume 12.00 cm³", "weak": false },
    { "kind": "separator" },
    { "id": "density", "label": "Density", "kind": "number", "default": 7.85, "unit": "g/cm³", "live": true },
    { "kind": "button", "id": "report", "label": "Write Report" },
    { "kind": "progress", "value": 0.4, "text": "40 %" },
    { "kind": "link", "text": "Help", "url": "https://…" } ] } }
```

Items that are not `heading`, `label`, `separator`, `button`, `table`,
`progress` or `link` are fields, of the kinds a command's inputs are; their
values are kept while the panel is open, and `"value"` sets one. A panel
with `"edits"` may answer with `"edit"` as a command does.

## Color themes

```json
"themes": ["themes/ocean.json"]
```

Each is a JSON file in the plugin's folder (at most 8, 64 KB each):

```json
{ "format": "mendy-theme/1", "name": "Ocean", "base": "dark",
  "colors": { "panel": "#16222e", "text": "#e3edf5", "accent": "#2bb0a6" },
  "viewport": { "top": "#0f1720", "bottom": "#24384a", "edges": "#02050a" } }
```

They are listed in Options ▸ General after Light and Dark. `panel` is what
the white of the panels becomes and `text` what black becomes, the grays
between in step; colors keep their hue, Mendy's blue becomes `accent`, and
on a dark `base` they stay light enough to read. `viewport` is the
background of the 3D view and its edges (one color for a plain
background). A theme is colors only: no program runs for it. If its plugin
is removed, Mendy is Light again.

Only add plugins you trust: a plugin can do anything a program can.

See `model-report/` for a whole example, and `pipe-run/` for one in assemblies.
