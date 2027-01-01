# Showcases

Models built only through the AI (MCP) tools: drone, wind turbine, Orange Pi
case, engine, jeepney, rotary engine, manual transmission, mini 4WD, watering can, planetary gear,
e-bike geared hub motor, double-wishbone suspension, detailed drone parts for
the Design Library. They are not part
of the app. `src/mcp/mod.rs` pulls them in with `#[path]` as `#[cfg(test)]`
modules marked `#[ignore]`, so they never reach the binary and only run by hand:

    MENDY_GEARBOX=~/Documents/Gearbox cargo test -p mendy-cad --lib manual_transmission -- --ignored --nocapture

Each script names its output folder variable at the top. `showcase.rs` holds
the shared `Ai` helper the others use.
