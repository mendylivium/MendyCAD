# Mendy CAD plugins

A plugin is a program of its own. Mendy CAD runs it with the model and shows
what it answers. Plugins run in the desktop program only, not in the browser.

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
- `format`: how the model is given to the plugin: `3mf`, `stl`, `step`, `obj`,
  or empty for no file. Sizes are in millimetres.
- `icon`, for the plugin or for a command: a PNG in the plugin's folder (about
  128 × 128, transparent), or the name of one of Mendy's icons: `text`,
  `font`, `circle`, `hole`, `keyring`, `border`, `offset`, `color`, `gear`,
  `size`, `helix`, `thread`, `extrude`, `height`, `sketch`, `part`, `plate`,
  `rect`, `teeth`, `pattern`, `angle`, `rotate`, `print` and `filament`. It is
  shown in the menu and at the top of the dialog.

## What the plugin is sent

One line of JSON on its standard input:

```json
{ "command": "report", "input": "/tmp/mendy-plugins/…/Part1.stl", "format": "stl",
  "units": "mm", "document": "Part1", "work_dir": "/tmp/mendy-plugins/…",
  "plugin_dir": "…/plugins/model-report", "mendy_version": "0.8.9", "inputs": { … } }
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

Only add plugins you trust: a plugin can do anything a program can.

See `model-report/` for a whole example.
