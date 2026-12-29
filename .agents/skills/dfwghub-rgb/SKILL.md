---
name: dfwghub-rgb
description: >-
  Controls the Logitech G502 X PLUS mouse RGB lighting through DFWGHub's local
  HTTP API or CLI to signal agent status, build/test outcomes, progress, or
  custom alerts, and to discover or create reusable custom RGB presets. Use
  this skill when waiting for user input or approval, finishing a long task,
  running builds/tests, reporting progress, or creating custom mouse lighting
  presets.
---

# DFWGHub RGB Signals

DFWGHub exposes a loopback-only HTTP/1.1 API on `http://127.0.0.1:27150` (and
the `DFWGHub signal` CLI) to display temporary priority RGB signals on the mouse
and automatically restore the user's normal lighting afterward.

## 1. Discover Available Presets & Capabilities First

Before inventing a custom signal or reusing user-defined presets, query the
live discovery manifest (short timeout, fail silently if DFWGHub is closed):

- PowerShell:
  `Invoke-RestMethod -Uri http://127.0.0.1:27150/api/v1/rgb/capabilities -TimeoutSec 2`
- `curl`:
  `curl -fsS --max-time 2 http://127.0.0.1:27150/api/v1/rgb/capabilities`
- CLI:
  `DFWGHub signal capabilities`

The response includes:
- `auth_required`: if `true`, send `X-DFWGHub-Token: <token>` or
  `Authorization: Bearer <token>`.
- `presets`: all **built-in and user-created custom presets**, each with its
  `name`, `label`, `description` (when to use it), `color`, `effect`,
  `duration_ms`, `priority`, and `builtin` flag.
- `effects`: all supported animation effects (`solid`, `blink`, `flash`,
  `pulse`, `wave`, `progress`).
- `endpoints`: all HTTP routes.

## 2. When to Call Which Built-In Signal

| Event | Preset | Visual behavior |
|---|---|---|
| Blocked, asking a question, waiting for approval/input | `attention` | Red blink (persistent until cleared) |
| Long task, generation, or multi-step work in progress | `working` | Cyan wave (persistent until updated/cleared) |
| Build, lint, or test suite passed | `build_ok` | Green solid (10 s) |
| Build, lint, or test suite failed | `build_fail` | Red flash (20 s) |
| Non-blocking warning to review | `warning` | Amber pulse (15 s) |
| Long task completed successfully | `done` | Green pulse (12 s) |
| Quick info / ping | `notify` | Violet flash (4 s) |
| User replied, resuming work, or acknowledging an alert | `clear` | Restores normal lighting |

Prefer matching a user-defined custom preset from `capabilities.presets` when
its `description` fits the event better.

## 3. Invocation Examples

PowerShell (always use `-TimeoutSec 2`, disable `Expect100Continue` for PowerShell 5.1 compatibility, and ignore failures):
```powershell
[Net.ServicePointManager]::Expect100Continue = $false
try { Invoke-RestMethod -Method Post -Uri http://127.0.0.1:27150/api/v1/rgb/preset/attention -TimeoutSec 2 -ContentType 'application/json' -Body '{"source":"ai-agent","label":"Action requise"}' | Out-Null } catch {}
try { Invoke-RestMethod -Method Delete -Uri http://127.0.0.1:27150/api/v1/rgb/signal -TimeoutSec 2 | Out-Null } catch {}
```

`curl`:
```sh
curl -fsS --max-time 2 -X POST http://127.0.0.1:27150/api/v1/rgb/preset/done \
  -H "Content-Type: application/json" \
  -d '{"source":"ai-agent","label":"Tâche terminée"}' >/dev/null 2>&1 || true
```

CLI:
```powershell
DFWGHub signal attention --label "Validation requise"
DFWGHub signal build_ok
DFWGHub signal clear
```

## 4. Custom Signals (Not Limited to Presets)

Send any color (`#RRGGBB`, `[r,g,b]`, or EN/FR names like `red`/`rouge`,
`cyan`, `purple`/`violet`, `orange`, `green`/`vert`, `off`/`noir`) and any
effect (`solid`, `blink`, `flash`, `pulse`, `wave`, `progress`):

```powershell
# Ad-hoc progress bar (65%)
Invoke-RestMethod -Method Post -Uri http://127.0.0.1:27150/api/v1/rgb/signal -TimeoutSec 2 `
  -ContentType 'application/json' `
  -Body '{"id":"task-progress","color":"cyan","secondary_color":"#0C1826","effect":"progress","progress":0.65,"duration_ms":30000}'

# Direct 8-LED frame
Invoke-RestMethod -Method Post -Uri http://127.0.0.1:27150/api/v1/rgb/leds -TimeoutSec 2 `
  -ContentType 'application/json' `
  -Body '{"id":"leds-demo","leds":[[255,0,0],[255,128,0],[255,255,0],[0,255,0],[0,255,255],[0,128,255],[128,0,255],[255,0,128]],"duration_ms":6000}'
```

## 5. Create / Delete Persistent Custom Presets

Create reusable named presets (saved to DFWGHub's `config.json` and instantly
visible in `GET /api/v1/rgb/capabilities` and the UI):

```powershell
# Create or update
Invoke-RestMethod -Method Post -Uri http://127.0.0.1:27150/api/v1/rgb/presets -TimeoutSec 2 `
  -ContentType 'application/json' `
  -Body '{"name":"deploy","label":"Déploiement","description":"Déploiement en cours","color":"#FF6600","effect":"pulse","speed_ms":600,"duration_ms":15000,"priority":80}'

# Trigger it later
Invoke-RestMethod -Method Post -Uri http://127.0.0.1:27150/api/v1/rgb/preset/deploy -TimeoutSec 2

# Delete it
Invoke-RestMethod -Method Delete -Uri http://127.0.0.1:27150/api/v1/rgb/presets/deploy -TimeoutSec 2
```

Reserved names (cannot be used for custom presets): `status`, `clear`, `off`,
`reset`, `custom`, `presets`, `capabilities`, `list`.

## 6. Zero-Token Automatic Hooks (Example: Claude Code)

```json
{
  "hooks": {
    "Notification": [{ "command": "DFWGHub signal attention --label \"Claude attend\"" }],
    "Stop": [{ "command": "DFWGHub signal done --label \"Claude terminé\"" }]
  }
}
```

## Rules
- **Fail silently**: DFWGHub may be stopped or on a different port. Never abort
  or delay the user's task if the request fails or times out.
- **No spam**: Send signals on meaningful state transitions (start, warning,
  blocked, done, build result), not on every individual file edit.
- **Clear persistent alerts**: Call `clear` (or `DELETE /api/v1/rgb/signal/<id>`)
  when a blocking `attention` or `working` state ends.
