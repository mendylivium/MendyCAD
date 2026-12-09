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

**Tools ▸ Options ▸ Plugins** shows the folder, opens it, lists the plugins
found and says why a folder could not be read. Press **Reload** after adding
one.

## plugin.json

```json
{
  "name": "Model Report",
  "version": "1.0",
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

## What the plugin is sent

One line of JSON on its standard input:

```json
{ "command": "report", "input": "/tmp/mendy-plugins/…/Part1.stl", "format": "stl",
  "units": "mm", "document": "Part1", "work_dir": "/tmp/mendy-plugins/…",
  "plugin_dir": "…/plugins/model-report", "mendy_version": "0.8.5" }
```

## What the plugin answers

Lines of JSON on its standard output:

- `{"progress": 0.4, "message": "Reading"}` while it works (both are optional);
- `{"ok": true, "message": "Done", "files": ["report.txt"]}` at the end, or
- `{"error": "What went wrong"}`.

Files may be given relative to `work_dir`. Mendy shows them with Open and
Open Folder. Other lines, and standard error, are kept as the plugin's output
and shown when it fails. Cancel stops the program.

Only add plugins you trust: a plugin can do anything a program can.

See `model-report/` for a whole example.
