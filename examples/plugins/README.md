# Mendy CAD plugins

A plugin is a program of its own. Mendy CAD runs it with the model and shows
what it answers. Plugins run in the desktop program only, not in the browser.

A plugin can:

- add **commands** to the menus and to the CommandManager, which ask for
  values and picks in a dialog, and make new parts, write files, or
  **change the open part** as one step to undo;
- be used by the **AI assistant** and by AI programs over MCP: each command
  is a tool;
- open and export **file formats** of its own (File ▸ Open, File ▸ Export);
- show **panels** docked at the side of the window;
- bring **color themes** (Options ▸ General).

`model-report/` is a small example; `workshop-kit/` has one of each.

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
the open part (which commands), makes parts and files, opens or exports file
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
- `ribbon`: the CommandManager tab of its button. Left out, it is in the
  **Plugins** tab (shown when a plugin has buttons), in a group of its plugin;
  `"Features"`, `"Sketch"`, `"Surfaces"`, `"Sheet Metal"`, `"Weldments"`,
  `"Evaluate"` or `"Render Tools"` put it after that tab's own buttons;
  `"none"` gives it no button.
- `edits`: `true` lets it change the open part (see below).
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

## What the plugin is sent

One line of JSON on its standard input:

```json
{ "command": "report", "input": "/tmp/mendy-plugins/…/Part1.stl", "format": "stl",
  "units": "mm", "document": "Part1", "work_dir": "/tmp/mendy-plugins/…",
  "plugin_dir": "…/plugins/model-report", "mendy_version": "0.9.0", "inputs": { … } }
```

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
  `plane`; faces and edges if left out), `min` and `max` how many. What is
  selected when the dialog opens goes into the first such box; a click on
  a box makes the window's picks go to it. Each pick is sent as
  `{"kind": "face", "name": "Face<3>", "point": [x, y, z], ...}`: a point on
  it, which modelling commands pick it by again, and for a face its `normal`
  (flat ones), `center`, `area`, `radius`; for an edge its `from`, `to`,
  `middle`, `length`.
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

A command with `"edits": true` may answer with changes to the part in front,
made with the same modelling commands (and `delete_feature`):

```json
{ "ok": true, "message": "3 edges rounded",
  "edit": { "steps": [ { "tool": "fillet", "args": { "edges": [[20, 0, 10]], "radius": 2 } } ] } }
```

All its steps are one step to undo. If one fails, none is kept and the part
is as it was. Its request carries the part as the AI's `get_state` gives it
(`"model"`: features, bodies, dimensions) and what is selected
(`"selection"`, picks as above). It runs on parts, not assemblies or drawings.

## For the AI

Each command of a plugin you allowed for the AI is a tool of the assistant
and of MCP, named `plugin_<plugin>_<command>` (letters and digits, `_` for
the rest: `plugin_workshop_kit_round`). Its inputs are the arguments, with
their kinds, limits and choices; a selection is given as points on the faces
or edges, or names of features, bodies or planes. The AI's request has
`"ai": true`. It is run as from its menu, without the dialog; the AI is told
the message, the files, and the part made or changed.

## File formats

```json
"formats": [{ "id": "boxes", "name": "Box List", "extensions": ["boxes"],
              "import": true, "export": true, "via": "stl" }]
```

With `import`, File ▸ Open lists the extensions, and such a file is given to
the program: `"command": "boxes", "action": "import", "input": "/…/file.boxes"`.
It answers with a part, or with files of a kind Mendy opens itself (STEP,
STL…), the first of which is opened. A plugin cannot take over a kind Mendy
opens itself. With `export`, File ▸ Export has **Export Box List (BOXES)...**:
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
(and `"model"` and `"selection"` with `"edits": true`), and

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
with `"edits": true` may answer with `"edit"` as a command does.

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

See `model-report/` for a whole example.
