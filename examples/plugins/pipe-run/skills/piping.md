---
description: Pipes, elbows and fittings in an assembly with the Pipe Run plugin; read it before routing pipes between equipment.
---
# Piping

1. `get_state` first: components, their `ports`, and `plugin_features` that are there already.
2. Equipment without ports: open its part and give it some with `set_ports` (name, at, direction out of the part, size like "DN40").
3. Fittings: `library_items` lists them; put one on a port with `{"item": "gate-valve-dn40", "at": {"component": "Pump<1>", "port": "out"}}`. Its own `out` port is where the next one goes.
4. Pipe: `plugin_pipe_run_run` with `points` from port to port. Give corners so that each leg runs along X, Y or Z; an elbow takes 1.5 D of each leg (1 D when Short).
5. To change a run or a fitting, call the same command with `"feature": "Pipe Run1"` and only the inputs that are to be others. Never move or delete its pieces one by one.
6. Moved equipment takes its pipes along by itself. `plugin_pipe_run_check` tells whether pipes run into anything.
