---
name: mendy-reporting
description: Use when something goes wrong in Mendy CAD (a crash, a command that fails when it should work, a wrong shape or number, a hang, a picture that looks wrong): reproduce it in a new document, cut it down to the fewest steps, and write a bug report the user can send.
---

# Reporting a problem in Mendy CAD

A good report lets the developer see the problem in a minute: the fewest steps that show it, what was expected, and what happened instead. Write it for the user to send; do not send it yourself.

## 1. Make sure it is a problem of Mendy CAD

- Read the error and the skill for that work (`mendy-modeling`, `mendy-assembly`...). Many failures are a pick point off the model, a cut going the wrong way, or a sketch on the Top plane with the sign of y wrong.
- Try the step once more, corrected. If the corrected step works, there is nothing to report: say what was wrong.

## 2. Reproduce it in a new document

- Ask before `new_document`: it needs `discard_changes` when the user has unsaved work. Better, ask the user to save first.
- Build only what the failing step needs, with plain numbers. Use `box`, `cylinder` and simple sketches instead of the user's whole part.
- Run the failing step. If it does not fail, add back what the user's model had (a fillet, a pattern, a second body) until it does.

## 3. Cut it down

Remove one step at a time, and keep the removal when the problem stays. Stop when every step left is needed. Shorten numbers too: the smallest plate, the fewest holes.

## 4. Write the report

Use this form, filled in:

````text
Title: <what fails, in a few words: "Fillet of a cylinder edge after a shell fails">

Mendy CAD version: <from the title bar, like 0.12.7>
System: <Windows 11 / Ubuntu 24.04 / macOS 15 / web>

Steps (paste into the AI chat, or run with batch):
```json
{"commands":[
 ...the fewest steps...
]}
```

Expected: <what should happen, with the number: "a solid of 12 345 mm³">
Actual: <the error text word for word, or the wrong number, or what the picture shows>

Notes: <what you tried: "works with radius 1.9, fails from 2.0"; "works without the shell">
````

- Paste error texts exactly; do not retell them.
- Give numbers, not "too big" or "wrong".
- A picture (`render_view`) helps when the look is wrong; say what is wrong in it.
- Leave out the user's own files, names and paths unless they agree to share them.

## 5. Hand it over

Give the report to the user, and say where it goes: the issues page of the Mendy CAD repository on GitHub. Say also what still works around the problem, so they can go on with their part.
