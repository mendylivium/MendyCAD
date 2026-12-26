# Mendy CAD skills for AI agents

These skills teach an AI agent to work in Mendy CAD through its MCP tools: to plan a design as numbers, build it in a few checked steps, and prove it right before saying it is done. Each folder is one skill in the Agent Skills format: a `SKILL.md` whose `name` and `description` tell the agent when to load it, and sometimes a `reference.md` with the details.

The skills are built into Mendy CAD. Its MCP server's `skill` tool returns them, so the agent in Mendy CAD's own chat, or any MCP client, can read them without these files.

| Skill | The agent loads it when it |
|---|---|
| [`mendy-modeling`](mendy-modeling/SKILL.md) | builds a new part: plate, bracket, enclosure, shaft, knob |
| [`mendy-editing`](mendy-editing/SKILL.md) | changes or fixes a part that exists, or makes versions of it |
| [`mendy-checking`](mendy-checking/SKILL.md) | builds or changes anything: the checks with their numbers, and how to measure them |
| [`mendy-assembly`](mendy-assembly/SKILL.md) | puts parts together with mates and hardware, and makes them move |
| [`mendy-drawings`](mendy-drawings/SKILL.md) | makes a 2D drawing with views, sections, dimensions and a title block |
| [`mendy-sheetmetal`](mendy-sheetmetal/SKILL.md) | builds a part bent from one sheet, and its flat pattern |
| [`mendy-printing`](mendy-printing/SKILL.md) | designs for 3D printing and exports for a slicer |
| [`mendy-simulation`](mendy-simulation/SKILL.md) | studies whether a part holds, how it bends, rings, buckles or warms |
| [`mendy-reporting`](mendy-reporting/SKILL.md) | meets a problem: reproduces it, cuts it down, writes the bug report |

## Install for Claude Code and other agents

In Mendy CAD: **Tools > AI Access (MCP)**, then **Install skills for Claude Code**. It copies these folders into `~/.claude/skills/`.

From a terminal:

```sh
mendy-cad --skills                 # into ~/.claude/skills
mendy-cad --skills /path/to/skills # into another agent's skills folder
```

Run it again after updating Mendy CAD, so the skills match the tools.

## Maintaining

The worked examples in these skills run as tests (`cargo test -p mendy-cad skills`): each is built, and its numbers are checked. Another test makes sure every command a skill names exists. Change a skill and its test together.
