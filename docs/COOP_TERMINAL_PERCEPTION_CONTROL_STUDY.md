# Real-Time Co-op Terminal Perception, Local Reflexes, and Human-in-the-Loop Control for LLM Agents

**Architecture, Multi-Sensory Telemetry, Vision Scaling Bounds, and First-Hand Empirical Findings from Live MCP Dogfooding**

*Date:* December 29, 2026  
*Workspace / System Under Study:* Supergravity (`v0.1.38` → `v0.1.41` + `feat/mcp-server`)  
*Companion Studies:* [DYNAMIC_SKILL_MCP_ACTIVATION_STUDY.md](file:///Users/s0ukx3z/Predrag/TEST/Supergravity/docs/DYNAMIC_SKILL_MCP_ACTIVATION_STUDY.md), [TUI_APP_REGISTRY.md](file:///Users/s0ukx3z/Predrag/TEST/Supergravity/docs/TUI_APP_REGISTRY.md)

---

## Abstract

Interactive terminal user interfaces (TUIs) such as `k9s`, `vim`, `lazygit`, `htop`, and real-time games expose a fundamental mismatch between **LLM inference cadence** (`~0.1–0.15 Hz`, or 4–10 seconds per reasoning turn) and **live terminal state dynamics** (`5–11 Hz`, or 90–200 ms per tick, plus asynchronous modals, layout swaps, and human interleaving). Naive agent loops that poll full-screen text or full-resolution desktop screenshots suffer from three compounding failure modes: **stale-photo control** (the world moves 5–50 steps while the model thinks), **observation bloat & truncation** (wide terminals and repeated full-frame captures exhaust context windows), and **unsafe blind writes** (keystrokes leak into shells, overwrite modal prompts, or collide with a human operator typing in the same PTY).

This study documents the architecture, research foundations, and multi-phase empirical evaluation of **Supergravity's Co-op Terminal** — a split-loop ("slow brain, fast spinal cord") terminal runtime that pairs structured cell-grid perception (`changed_cells` with 24-bit ANSI/RGB colors, `SinceFingerprint` diffs, `Find` locators, `estimated_tick_ms`, OSC 133 shell state, and calibrated vision captures) with a **30–50 ms local reflex engine** (`Until:` screen triggers, `Wait:` pacing, `OnTimeout` cleanup, `RequireScreen`/`ForbidScreen` atomic preconditions, and `ExpectBuffer` guards) under enforceable human-in-the-loop modes (`Watch`, `Co-pilot`, `Drive`).

Finally, we report the **first-hand empirical telemetry and phenomenology** from exposing Supergravity itself as a zero-dependency local Model Context Protocol (MCP) server (`127.0.0.1` Streamable HTTP + `--mcp-bridge` stdio proxy) and driving an adversarial TUI benchmark (*Terminal Lab Snake*) live from an external frontier agent (`agy`). First-hand dogfooding immediately validated sub-30 ms local reflex accuracy (`5/5` apples, `0` deaths on Stage 1 at 200 ms/tick; `4/4` apples across 2 HUD swaps and 3 poison orbs on Stage 3 at 130 ms/tick) while surfacing **four concrete system defects** — including truecolor `highlighted_rows` diff spam, a leading-space regex mismatch in modal guards, a 2-turn modal race condition, and cross-client MCP image-block handling — that log-only analysis had missed.

---

## 1. The Two-Speed Control Problem ("Slow Brain, Fast Spinal Cord")

When an LLM controls a live terminal, the central bottleneck is **not** PTY I/O, xterm rendering, or local IPC — it is the **turn-level reasoning loop**:

| Layer | Effective Rate | Latency per Cycle | What Happens Here |
| --- | --- | --- | --- |
| **LLM "Brain" (Planning / Reasoning)** | `~0.10–0.15 Hz` | `4,000–10,000 ms` | Reads one still snapshot/diff, reasons over goals & hazards, emits a single tool call. Completely blind between turns. |
| **Local MCP Bridge (`--mcp-bridge` → `127.0.0.1`)** | `~100+ Hz` | `~5–15 ms` | Stdio-to-loopback HTTP JSON-RPC forwarding with 256-bit Bearer auth. Negligible vs. LLM latency. |
| **Idle Screen Sync (xterm → Rust)** | `~5–6 Hz` | `150–200 ms` | Debounced viewport fingerprinting when no waiter is active. |
| **Fast-Sync "Spinal Cord" (`Until:` / `WaitForChangeMs`)** | `~20–33 Hz` | `30–50 ms` | Active screen-change polling in xterm + Rust while a local reflex waiter is armed. |
| **Hostile TUI Cadence (Terminal Lab Stages 1–5)** | `5.0–11.1 Hz` | `90–200 ms` | Real-time entity movement, mid-flight modals, HUD swaps, key remaps, alternate-buffer exits. |

### Why Present-Tense Sensing Fails in Future-Tense Environments

In an unassisted poll-and-act loop (`read → think → write 1 key`), every plan is computed from a photograph **3 to 50 ticks stale** by the time the keystroke reaches the PTY. Increasing perception resolution (sharper PNGs, higher-FPS screenshots, faster IPC) **cannot fix this physics mismatch** because the agent's brain still runs 30–80× slower than the environment.

The architectural solution is **delegating micro-timing from the brain to a local spinal cord**:
- The **brain** operates at `0.15 Hz` over compact semantic deltas (`changed_cells`, `Find`, `SinceFingerprint`) and compiles a short, bounded, **guarded reflex plan** (e.g., *unpause → wait locally for `▶▶` at `(row, col)` → turn `s` → wait locally for `▼▼` at target → pause*).
- The **spinal cord** executes that plan locally at `20–33 Hz` inside the terminal host, aborting immediately (`0` leaked bytes) if the human types (`human_took_control`), switches to `Watch` (`read_only`), the buffer exits (`buffer_mismatch`), a modal appears (`ForbidScreen`), or a trigger times out (`trigger_timeout` + `OnTimeout`).

---

## 2. Research Foundations (2024–2026)

Supergravity's terminal design synthesizes five recurring empirical findings from agent-systems, GUI/vision grounding, and HCI literature:

| Area & Literature | Empirical Finding | Supergravity Design Choice |
| --- | --- | --- |
| **Observation Bloat & Masking** (*SWE-agent*, Yang et al., NeurIPS 2024; *The Complexity Trap*, Lindenbauer et al., NeurIPS DL4C 2025) | Raw tool observations consume ~84% of agent context; keeping only recent verbatim frames and diffing/masking older state halves cost while preserving or improving task accuracy. | `SinceFingerprint` compact `changed_rows` / `changed_cells` diffs, explicit `RowStart`/`RowEnd`/`ColStart`/`ColEnd` slicing, and observation masking capping large (`>= 6,000` char) snapshots to the 2 most recent. |
| **Structured State vs. Pixel Vision** (*OSWorld*, Xie et al., NeurIPS 2024; *ScreenSpot-Pro*, Li et al., 2025; *OmniParser* / *UI-TARS*) | Accessibility/DOM/grid representations beat pixel-only grounding on exact coordinate accuracy and token efficiency by 10–100×, while pixel vision remains essential when visual semantics (color, layout, block art, charts) carry information missing from plain text. | Primary channel is the exact xterm cell grid **enriched with 24-bit `fg` colors** (`changed_cells`, `Find`) + `highlighted_rows`; calibrated canvas PNG capture (`capture_terminal_image`) serves as a secondary visual check rather than the primary polling loop. |
| **Vision Downscaling & Patch Alignment** (Qwen-VL / ViT 28 px patch geometry; our empirical `k9s` resolution sweep in §4) | Full-desktop high-DPI captures waste massive vision tokens and trigger aggressive client-side resampling, yet downscaling past the glyph-legibility cliff destroys OCR and click accuracy. | Auto-trim empty viewport margins (`trimEmptyCaptureBounds`), cap uncropped captures at `1288×952` (46×34 exact 28 px patches, `7×15` cell / `11 px` font), and preserve explicit crop bounds. |
| **Hierarchical Skill / Reflex Separation** (classical robotics subsumption; *Voyager*, Wang et al., 2023; programmatic action macros in game-playing LLM agents) | High-level symbolic planners succeed in real-time domains only when decoupled from millisecond feedback loops via verifiable local controllers with explicit failure/abort contracts. | Inline `Until:<pattern>@r0:r1:c0:c1;timeout=<ms>ms` steps, `Wait:<ms>ms` pacing, `OnTimeout` cleanup keys, `RequireScreen`/`ForbidScreen` atomic preconditions, and `skip_cache` probe isolation so fast probes never evict the agent's diff cache. |
| **Mixed-Initiative Co-op Interfaces** (Horvitz, 1999; human-in-the-loop supervisory control) | Agents sharing an active workspace with humans require explicit authority levels, shared visual attention, and immediate human preemption to avoid mode confusion and destructive race conditions. | Three enforceable per-tab modes (`Watch`, `Co-pilot`, `Drive`), 1,500 ms `human_took_control` cooldown, `Agent →` live keystroke HUD, `highlight_terminal_region` boxes + SVG polylines, and explicit per-tab `mcp_shared` consent for external MCP clients. |

---

## 3. Multi-Sensory Architecture of Supergravity's Co-op Terminal

```mermaid
flowchart TB
    subgraph Brain["LLM Agent (Internal or External via MCP, ~0.15 Hz)"]
        P["Plan from Compact Diff + Find + fg Colors"]
    end

    subgraph MCP["Local MCP Host (127.0.0.1, Zero New Crates, ~5–15 ms)"]
        B["supergravity --mcp-bridge (stdio)"] --> H["POST /mcp (Bearer 256-bit, Origin/Host Guards)"]
    end

    subgraph Spine["Supergravity Rust + xterm.js Spinal Cord (20–33 Hz Fast-Sync)"]
        G["Co-op & Safety Gate<br/>mcp_shared · Watch/Co-pilot/Drive · human_idle_ms<br/>ExpectBuffer · RequireScreen / ForbidScreen"]
        R["Local Reflex Engine<br/>Until: regex@region · Wait:ms · OnTimeout · DECCKM Keys"]
        S["Cell-Grid & Visual Sensors<br/>SinceFingerprint diff · changed_cells(fg) · Find<br/>estimated_tick_ms · OSC 133 · canvas PNG (1288×952)"]
        V["Shared Attention Overlay<br/>Agent → HUD · Box & SVG Polyline Highlights"]
    end

    subgraph PTY["Interactive PTY + xterm-addon-canvas (Geometric U+2580–259F)"]
        T["Live TUI Process (vim, k9s, lazygit, Terminal Lab)"]
    end

    P <--> B
    H --> G
    G --> R
    R -->|"DECCKM-aware bytes"| T
    T -->|"30–50 ms fast-sync"| S
    S -->|"Trigger match / Compact diff"| R
    S -->|"Snapshot / Diff / Native image"| H
    G --> V
```

### Complete Perception & Control Surface (15 Co-op Terminal MCP Tools)

| Category | Tool(s) | Mechanism & Purpose |
| --- | --- | --- |
| **Lifecycle** | `open_terminal` | Spawns (or reuses an explicitly shared) PTY tab in the active conversation; auto-marks MCP-spawned tabs `mcp_shared = true`. |
| **Cell-Grid Perception** | `get_terminal_screen`, `wait_for_terminal_change`, `read_terminal`, `terminal_selection` | Bounded xterm buffer reads with `SinceFingerprint` diffs, `changed_cells` (exact 0-based `row, col, text, fg`), `Find` regex/literal locator (up to 64 matches), region slicing (`RowStart/RowEnd/ColStart/ColEnd`), `estimated_tick_ms`, `changes_since_last_read`, OSC 133 `shell_state`, stream `Match` (`read_terminal` for normal-buffer output during buffer exits), and user text selection. |
| **Visual Perception** | `capture_terminal_image` | Headless canvas render preserving 16/256/24-bit RGB colors, geometric U+2580–259F block glyphs, inverse video, cursor, and optional 0-based rulers; auto-trimmed and capped at `1288×952` (28 px patch-aligned). |
| **Guarded Reflex Control** | `write_terminal` | DECCKM-aware semantic `Keys`, raw escaped `Data`, paced `Wait:<ms>ms`, inline `Until:<pattern>@r0:r1[:c0:c1];timeout=<ms>ms` reflexes, `OnTimeout` cleanup keys, `RequireScreen` / `ForbidScreen` atomic preconditions, `ExpectBuffer` (`alternate` \| `normal`), `WaitForChangeMs`, and `IncludeScreen` + `SinceFingerprint` atomic write-and-observe. Rejects unknown parameter keys with `0` bytes written. |
| **Background Watch** | `watch_terminal` | Event-driven pattern / OSC 133 exit / silence watcher without busy-polling. |
| **Shared Attention** | `highlight_terminal_region` | Renders temporary boxes or 2–64-waypoint SVG polyline `Path` overlays with color & floating label (read-only; works in `Watch` mode). |
| **App Semantics** | `identify_terminal_app`, `detect_terminal_mode`, `extract_terminal_regions`, `tui_registry_{list,add,remove}` | Weighted pattern/color TUI detection, mode inference, and `top`/`bottom`/`scale`-anchored region extraction. |

### Renderer Foundation: Why `xterm-addon-canvas` + `JetBrains Mono NL` Mattered
Before real-time control was even reliable, macOS WKWebView + xterm.js 5.3.0 DOM rendering mangled Unicode block elements (`U+2580–259F`), turning TUI logos, progress bars, and block-glyph game boards into thin dashes and gaps. Migrating to `xterm-addon-canvas@0.5.0` with `customGlyphs: true`, explicit `document.fonts.load(...)` preloading for `"JetBrains Mono NL"` (eliminating the lazy `@font-face` race), and pixel-snapped geometric block rendering in [screenImage.ts](file:///Users/s0ukx3z/Predrag/TEST/Supergravity/src/terminal/screenImage.ts) restored pixel-accurate parity across live rendering and PNG captures.

---

## 4. Empirical Vision Downscaling & Multi-Channel Speed Benchmark

### 4.1 Real-World `k9s` Vision Downscaling Sweep
To establish an empirical lower bound for terminal screenshot resolution rather than guessing arbitrary resize factors, we benchmarked a real `2000×1224` Supergravity desktop screenshot with `k9s` open across descending uniform scales (preserving exact aspect ratio):

| Scale | Dimensions (px) | Approx. Glyph Height | OCR & Row-Click Reliability | Verdict |
| --- | --- | --- | --- | --- |
| `100%` | `2000 × 1224` | `~8.5 px` | Exact | Unnecessarily expensive in vision tokens |
| `60%` | `1200 × 734` | `~5.1 px` | Exact — reliable OCR & row targeting | **Safe floor** for full-window captures |
| `45%` | `900 × 551` | `~3.8 px` | **Cliff** — character confusion (`l`/`1`/`i`, thin punctuation) and unreliable small-target clicking | **Stop / do not downscale below this** |
| `<= 35%` | `<= 700 × 428` | `<= 3.0 px` | Unreadable | Useless for terminal grounding |

This directly informed the capture policy in [screenImage.ts](file:///Users/s0ukx3z/Predrag/TEST/Supergravity/src/terminal/screenImage.ts):
1. **Auto-trim empty margins** (`trimEmptyCaptureBounds`) on uncropped captures so sparse terminals on ultrawide monitors (`3440×1440`) do not waste pixels on blank canvas.
2. **Cap canvas at `1288 × 952`** (`7×15` cell, `11 px` font — exact multiples of 28 px ViT vision patches), keeping glyph heights comfortably above the `3.8 px` cliff while minimizing vision-token cost.

### 4.2 Speed & Bandwidth Across Terminal "Senses"

| Sense / Channel | Local Generation Cost | Typical Payload | Exact Cell `(row, col)`? | 24-bit Color Distinction? | Best Role |
| --- | --- | --- | --- | --- | --- |
| `SinceFingerprint` diff (`changed_cells` + `changed_rows`) | `< 2 ms` | `0.5–3 KB` | **Yes (0-based)** | **Yes (`fg` integer)** | Primary live control & change verification |
| `get_terminal_screen` with `Find` + `MaxChars: 500` | `< 2 ms` | `0.8–2 KB` | **Yes (`found_cells`)** | **Yes (`fg` integer)** | Instant entity / hazard / HUD lookup |
| Local `Until:` reflex probe (`skip_cache: true`) | `30–50 ms` cadence | `0` LLM tokens until match | **Yes (region-bounded)** | Text/regex match | Sub-tick steering & state transitions |
| Full uncropped `get_terminal_screen` (`122×61`) | `~2–5 ms` | `10–16 KB` | **Yes** | Via `Find` / diff | Initial board anchor only |
| `capture_terminal_image` (`1288×952` PNG) | `~15–40 ms` | `~50–90 KB` PNG | Via ruler (~1 cell jitter at edges) | **Full visual** | Layout, aesthetics, block-art, human visual verification |

---

## 5. Longitudinal Evaluation: Four Phases of Terminal Benchmarks

Progress across four distinct benchmark phases illustrates how **each tooling primitive directly unlocked a qualitatively higher level of autonomy**:

### Phase A — Blind Polling & Static Tripwires (Pre-v0.1.39)
- **Setup:** Classic Python curses Snake (`160 ms` and `800 ms` ticks) on a `139×72` / `237`-col terminal.
- **Outcome:** **Score 0 across 4 rounds** (blind polling) and **0/3 triggers** (early static `WaitUntil`).
- **Root causes:**
  1. `160 ms` tick vs. `2.5–4.2 s` LLM cycle = 10–25 ticks of stale-photo drift per decision.
  2. Top-level `WaitUntil` gated the *entire* `Keys` list — it could not unpause and then wait mid-sequence, so static coordinates were already stale before arming.
  3. Manual region slicing without full-board anchoring clipped walls out of the agent's field of view.

### Phase B — Structured Co-op Benchmark v2 & Multi-Model Validation (v0.1.38 → v0.1.39)
- **Setup:** Purpose-built 8-level TUI benchmark (`L0` launch → `L1` full HUD → `L2` minimal HUD → `L3` block glyphs → `L4` 600 ms realtime → `L5` 300 ms realtime → `L6` inverse-video menu → `L7` human co-op Watch/Co-pilot/Drive → `L8` buffer-exit safety), run across **Claude Opus** and local **Qwen4** models.
- **13 concrete tool defects discovered (`F1–F13`) and fixed in `v0.1.39`–`v0.1.40`:**
  - `extract_terminal_regions` scaled all rows by `rows/24` (breaking top/bottom-anchored TUIs) → added `anchor: top|bottom|scale`.
  - Unknown `write_terminal` parameters fell through into raw `Data` keystrokes (safety hazard) → hard rejection with `bytes_written: 0` + leaked XML tool-call guard.
  - Top-level JSON-string `WaitUntil` failed to parse → fixed parser and introduced **inline `Until:` steps** inside `Keys` + `OnTimeout` + `RequireScreen`/`ForbidScreen`.
  - `WaitForChangeMs` started before `Wait:`/`Until:` completed → anchored after the last delay/trigger step.
  - Missing `Find` locator caused 50–56% off-by-one manual column counting → added exact `Find` returning `found_cells`.
  - Missing polyline highlight → added 2–64-point SVG `Path` + `Color` to `highlight_terminal_region`.
- **Measured impact on local Qwen4:**
  - **Before fixes (v0.1.38):** `2/6` levels passed (**33%**); `L2` score 1, `L3` score 2, `L4` score 2, `L5` score 1.
  - **After fixes (`v0.1.39`, `qwen4-splash`):** **`7/7` tested levels passed (100%)**, `6/6` quick-check verifications passed, **`8/8` inline `Until:` reflexes matched** (`0` timeouts), `93.2–100%` path efficiency, `0` shell leaks; `L7` Co-pilot approval & Watch read-only verified live.

### Phase C — First-Hand External MCP Dogfooding on Adversarial *Terminal Lab* (Dec 29, 2026)

To remove second-hand interpretation bias ("*I wish you could test drive the terminal yourself so you understand it better*"), we implemented the **Supergravity Local MCP Server** on branch `feat/mcp-server` (zero new crates: `tokio::net::TcpListener` on `127.0.0.1`, 256-bit Bearer token in `0600` `~/.supergravity/mcp-server.json`, `Origin`/`Host` guards, explicit per-tab `mcp_shared`, and `supergravity --mcp-bridge` stdio proxy) and connected `agy` directly to a live Supergravity dev instance (`PID 61393`, `127.0.0.1:53573`, 28 exposed tools).

We then played **Terminal Lab** (`.agents/terminal-lab/snake.py`, `--seed 42`, `122×61` terminal, truecolor half-block renderer, ground-truth per-tick JSONL logging evaluated post-hoc via `report.py` with strict zero-access to `runs/` during play):

#### Run 1 — Stage 1 (`--start-paused --stage 1 --seed 42 --tag agy-mcp`, 200 ms tick)
- **Outcome:** **5 / 5 apples eaten**, **Score 50**, **Length 8**, **Stage 2 reached**, **0 deaths**, **0 trigger timeouts**, **22 keys total**, `201 ticks`, `151.1 s` wall time (including human chat pauses and optional polyline demonstrations).
- **Per-apple reflex precision (all 5 apples executed in 1 `write_terminal` call each):**
  - Apple #1 (`29 ticks` × `200 ms` = `5,800 ms`): `trigger_waited_ms = 5,825 ms` (**+25 ms**), `estimated_tick_ms = 199 ms`.
  - Apple #2 (3-leg cross-board staircase, `79 ticks` × `200 ms` = `15,800 ms`): `trigger_waited_ms = 15,658 ms`, `estimated_tick_ms = 200 ms`, `changes_since_last_read = 80` (0 dropped frames).
  - Apple #3 (`48 ticks`): `trigger_waited_ms = 9,525 ms`, `estimated_tick_ms = 200 ms`.
  - Apple #4 (`10 ticks` = `2,000 ms`): `trigger_waited_ms = 1,973 ms`, `estimated_tick_ms = 198 ms`.
  - Apple #5 (`35 ticks` = `7,000 ms`): `trigger_waited_ms = 6,857 ms` → transitioned cleanly to **Stage 2 (`160 ms`)**; `changed_cells` immediately separated the new apple (`fg: 15415095`) from two spawned poison orbs (`fg: 13446570`).
- **Official `report.py` output:**
  - `deaths: none`
  - Only finding: `1 × LOW` (`turn sent while turns were already queued` — caused by appending a precautionary `w` right before `p` at Apple #2).
- **Safety bonus observed:** On exit, `ExpectBuffer: "alternate"` refused a stray `"q"` after the app was already back in `normal` buffer (`status: "buffer_mismatch"`, `bytes_written: 0`).

#### Run 2 — Stage 3 (`--start-paused --stage 3 --seed 42 --tag agy-mcp-s3`, 130 ms tick + poison + quizzes + HUD swaps + `sync` noise)
- **Outcome:** **4 / 4 apples eaten cleanly (`Score 120`, `Length 8`)**, **2 top/bottom HUD swaps handled with 0 errors**, **0 poison collisions**, `estimated_tick_ms = 128–130 ms` (actual `130 ms`).
- **Termination:** Mid-route on Apple #5, a **15-second screen quiz** opened (`? How many POISON orbs are on the field?`), culminating in 1 wall death (`Score 120`, `153 ticks`, `102.3 s`).
- **Exact ground-truth death chain (`report.py`):**
  ```text
  62189 ms  key          p pause   (snake moving right)
  72315 ms  key          p resume  (snake moving right)
  72675 ms  quiz_ask               (" ? How many POISON orbs are on the field?")
  74229 ms  key          p quiz_type  <-- ForbidScreen "^\\? " missed leading space!
  87755 ms  quiz_answer            (15.08 s quiz timer expired while agent spent Turn 1 verifying)
  89315 ms  death        wall dir=right head=(21, 118)   (1.56 s = 12 ticks live after expiry)
  ```
- **Why this single failure is worth more than 10 perfect runs:**
  1. At `74229 ms`, `Until:` timed out because the quiz froze the snake; `ForbidScreen` re-checked row 60 before firing `OnTimeout: ["p"]`, **but missed** because row 60 begins with a **1-space left margin** (`" ? How many..."`) while the skill pattern was `"^\\? "` (should be `"^\\s*\\? "`).
  2. Immediately on the next turn, the agent **saw** `" ? How many POISON orbs are on the field? › p▏ 13s"` in `changed_rows` and knew `p` was in the box and had to be backspaced.
  3. However, with `13 s` left and `~6.5 s/turn` LLM latency, the agent had budget for **exactly 1 turn**. Spending Turn 1 on a verification call (`get_terminal_screen(Find: "●")`) left `~6 s` — causing Turn 2 (`["Backspace", "Backspace", "3", "Enter", "p"]` with `RequireScreen: "^\\s*\\? "`) to arrive `~1 s` *after* the quiz expired.
  4. **`RequireScreen` still did its job cleanly:** it detected the quiz had closed, returned `precondition_failed` (`bytes_written: 0`), and prevented `3 Enter p` from corrupting live gameplay — proving the safety contract even when the agent lost the turn-budget race.

#### Run 3 — Stage 4 → Stage 5 (`--start-paused --stage 4 --seed 42 --tag agy-mcp-s4`, 110 ms → 90 ms, key remaps, decoys, 3-pause cap, live human takeover)
- **Outcome:** **Cleared Stage 4 with 0 deaths**, broke the all-time high score (**`225 → 325`**, `Length 11`, `292 ticks`, `Stage 5` at `90 ms/tick`, `40 keys`, `223.7 s`).
- **What succeeded cleanly:**
  - **2 mid-run keymap remaps (`[W][A][S][D] → [I][J][K][L] → [W][A][S][D]`)** with zero stale-key errors.
  - **`ForbidScreen: "^\\s*\\? "` withheld `OnTimeout` on 4 / 4 mid-route quizzes** — **zero** cleanup keys leaked into any quiz box (completely eliminating the Stage 3 modal-corruption finding).
  - **110 ms & 90 ms local reflex accuracy:** Stage 4 Apple #1 landed in `2,972 ms` for `27 × 110 ms = 2,970 ms` (**+2 ms error!**); Stage 5 Apple #1 (3-leg obstacle-avoidance route around decoy head `(32, 86)` at `90 ms/tick`) landed in `2,857 ms` for `32 × 90 ms = 2,880 ms` (**23 ms delta**, `estimated_tick_ms = 89 ms`).
  - **Live human co-op handover:** During Apple #2, the human typed mid-route (`human_idle_ms = 39 ms`) → `write_terminal` immediately aborted the active `Until:` with `status: "human_took_control"`, and the agent waited for `human_idle_ms > 1500 ms` before resuming cleanly.
  - **Quiz #1 (`How many POISON orbs?`):** Answered `3` in 1 call (`["3", "Enter", "p"]`, `QUIZ ✓ +25`) and re-paused cleanly.
- **What failed & exact `report.py` death chain (uncovering `MCP-5`):**
  ```text
  180687 ms  key          esc quiz_skip  (snake moving left)
  180687 ms  key          p pause        (snake moving left, last pause -> 0 left)
  190574 ms  key          p resume       (snake moving left)
  190617 ms  key          s queued       (snake moving left -> turns down col 10)
  192025 ms  quiz_ask                    (" ? Which key moves UP right now?")
  207052 ms  quiz_answer                 (15.03 s quiz expired during Turn-2 answer)
  207414 ms  decoys_moved
  209302 ms  eat                         (ate apple at (55,10) -> score 325!)
  209483 ms  death        wall dir=down head=(56, 10)
  ```
  - **Root cause (`MCP-5`, confirmed across 3/4 quizzes, median quiz latency `14,425 ms`):** Whenever an inline `Until:<pattern>@r0:r1:c0:c1` timed out and `ForbidScreen` withheld `OnTimeout`, `write_terminal` returned **only the 1×2 `Until:` probe region** (e.g., `region: 55:55:10:11`, `viewport_text: "●"`) instead of the caller's requested `IncludeScreen` / `SinceFingerprint` diff. That hid row 60 (the quiz text!), forcing an extra `~6 s` `get_terminal_screen(RowStart: 60, RowEnd: 60)` turn on every quiz and consuming half the 15 s countdown before the agent could even read the question.

#### Run 4 — Post-Fix Re-Test: Stage 4 → Stage 5 (`--start-paused --stage 4 --seed 42 --tag agy-mcp-s4-v2`)
- **Fixes active:** `MCP-1` (25% canvas-bg filter + suppress unchanged `highlighted_rows` on diffs), `MCP-2` (`Find` directly on `write_terminal`), `MCP-3` (`^\s*\? ` in `terminal-lab` skill), `MCP-5` (caller's `IncludeScreen` / `SinceFingerprint` / `Find` returned on `trigger_timeout`).
- **Outcome (`report.py` verbatim):** **Score `350` (new all-time high score!), Stage 5 reached, `165 ticks`, `30 keys`, `96.5 s`, `deaths: none`, `0` findings (`| — | 0 | clean run | — |`)**, remap adaptation `8,611 ms` (down from `27,674 ms`).
- **Measured tooling gains:**
  - `MCP-1`: Full `80×36` initial read returned inline (zero playfield rows in `highlighted_rows`).
  - `MCP-2`: `Find: "[▲▼◀▶]{2}|●"` on every `write_terminal` returned exact head, apple, poison, and decoy coordinates in the same call — **0** standalone `get_terminal_screen` calls needed across all 8 apples.
  - `--mcp-bridge` transparently reconnected to the restarted `tauri dev` instance (`127.0.0.1:54188`) on the first tool call with zero errors.
  - Raw `--mcp-bridge` wire inspection confirmed `MCP-4` was a field-name bug in `src/mcp/server.rs::attach_terminal_image_block` (`"file_path"` instead of `"path"` returned by `capture_terminal_image`), immediately fixed so native `{ "type": "image", "mimeType": "image/png" }` blocks emit on the wire.

#### Run 5 — Stage 5 from Tick 0 (`--start-paused --stage 5 --seed 42 --tag agy-mcp-s5`, `80×36`, 90 ms/tick, 3 pauses total)
- **Outcome (`report.py` verbatim):** **Score `225`**, `122 ticks`, `22 keys`, `78.0 s`, **`quiz 1/1` (`9,802 ms` — down from `14,425 ms` before `MCP-5`)**, **2/2 popups dismissed** (`popup reaction 10,525 ms`), **remap adapted** (`[W][A][S][D] → [8][4][2][6]`, `0` stale keys), **0 decoy/poison hits**, `deaths: {'wall': 1}`.
- **Live verification of `MCP-4` & `MCP-5`:**
  - `capture_terminal_image` delivered the native MCP `{ "type": "image", "mimeType": "image/png" }` block directly to `agy` (`media_0.png`).
  - When a mid-route quiz popped during Apple #4 (`52205 ms`), `ForbidScreen` withheld `OnTimeout` and `MCP-5` returned row 35 (`? Which key moves UP right now? › ▏ 12s`) + `found_cells` directly inside `trigger_timeout` — letting the agent answer `8 + Enter`, eat Apple #4 (`(30, 42)`), and turn `8` (UP) in **one single call** (`QUIZ ✓ +25` + `+50` apple = `225`).
- **Hard physics bound confirmed by death chain (`0` pauses left on `80×36` @ `90 ms/tick`):**
  ```text
  62007 ms  key    8 / enter   quiz_submit -> QUIZ ✓ +25
  63182 ms  eat                apple at (30, 42) -> score 225
  63221 ms  key    8 queued    turns UP along col 42 (24 cells = 2.16 s to top wall)
  65435 ms  death  wall        dir=up head=(6, 42)  [2.21 s later — while LLM turn takes ~6–9 s]
  ```
  - **Takeaway for the paper:** Once Stage 5's 3-pause cap is exhausted on an `80×36` terminal (`38 × 26` playable grid), maximum wall-to-wall runway is only `2.34 s` vertically / `3.42 s` horizontally — strictly shorter than a single cloud-LLM turn (`~6–9 s`). Sustaining indefinite unpaused survival at `<= 90 ms/tick` requires either a faster local model (`< 2 s` turn) or a **persistent/non-blocking local wall-avoidance reflex** in the spinal cord that stays armed *between* LLM turns.

#### Run 6 — Stage 5 Unpaused Timing & Diff-Spill Boundary (`--start-paused --stage 5 --seed 42`, `80×36` & `122×61`)
- **80×36 (`tag=agy-mcp-s5-2`, Score `100`):** Even with a single-sentence thought, cloud-LLM round-trip was `~7.5 s` vs. `2.43 s` wall-to-wall travel (`27635 ms → 30155 ms`), confirming the `80×36` unpaused latency bound.
- **122×61 (`tag=agy-mcp-s5-3`, Score `200`, `166 ticks`, `57.9 s`):** Turning right at `(46, 12)` created **`4.81 s`** of clear horizontal runway (`46129 ms → 50943 ms`), but a simultaneous 5-row popup + HUD swap expanded `changed_cells` (~90 runs) + 9 header/footer `highlighted_rows` to `~11 KB`, spilling the MCP response to a temp file and forcing an extra `read_file` turn (`MCP-6`). Tightening `MAX_CHANGED_CELL_RUNS` to `48` and switching `highlighted_rows` to per-row diffing keeps large redraw diffs compact (~2–3 KB) and inline (verified live on `tag=agy-mcp-s5-4`: **242 ticks**, Score `225`, **0** file spills).

### Phase D — Three-Way Stage 5 Comparison: Human vs. Frontier Cloud (MCP) vs. Local 35B (`Qwen4`, Seeds 42–51)

To separate **tool/physics limits** from **model-reasoning limits**, we compared three distinct operators on Stage 5 (`90 ms/tick`, 3 pauses, popups, decoys, quizzes, key remaps) using the same Supergravity build (`MCP-1`–`MCP-6` active):

| Operator | Runs | Best Score (Stage 5) | Max Ticks | Quiz Accuracy & Latency | Popups | Dominant Failure Mode |
| --- | --- | --- | --- | --- | --- | --- |
| **Human baseline** (`seed 42`) | 1 | **350** (`86.5 s`) | **383** | `2/3` (`7,031 ms`) | `2,691 ms` | Hit wall after numpad (`8426`) remap; stayed alive while planning by **circling in the center** (60 Hz parallel motor control). |
| **Frontier cloud agent (`agy` via `--mcp-bridge`)** (`seed 42`) | 4 | **225** (`78–120 s`; **350** from Stage 4) | **242** | `1/1` (`9,802 ms` post-`MCP-5`) | `2/2` dismissed (`10.5 s`) | **Hard physics bound:** composed `p → Until: → p` + `Find` + `ForbidScreen` cleanly with `0` stale keys, but cloud turn latency (`~7.5 s`) exceeded unpaused board runway (`3.3–4.8 s`) once all 3 pauses were spent. |
| **Local 35B model (`Qwen4` native)** (`seeds 42–51`) | 10 | **25** (`seed 43`; `0` on 9/10 runs) | **89** | `1/3` (`3,848–11,305 ms`) | `0` dismissed | **Program-composition gap (not latency):** despite faster local turns (`~4.8 s` quiz reaction on seed 43), fell back to bare resumes without closing `p` (8/10 runs), open-loop `Wait:` delays (`seed 49`), 180° reversals (`seeds 46–47`), undismissed popups (`seeds 48–49`), and key-name/value confusion on quizzes (`seed 51`). |

**Key scientific takeaway from Phase D:**
1. **Faster inference alone does not solve real-time TUIs.** Local `Qwen4` achieved **2× faster quiz reaction (`4.8 s` vs. `9.8 s`)** than the frontier cloud model, yet scored `0` on 9/10 Stage 5 runs because composing guarded local reflex programs (`p + turn + Until: + turn + Until: + p + ForbidScreen + OnTimeout`) is a **symbolic planning & instruction-following bottleneck**, not a transport bottleneck.
2. **Why the human's "circle while thinking" pattern cannot be copied by a blocking tool call.** Even when `Qwen4` correctly diagnosed that the human stayed alive by circling in the center while thinking, an LLM cannot execute a circle *while* thinking under a synchronous `write_terminal` API. Closing the remaining gap between `225` (cloud agent) and `350+` (human) on unpaused `90 ms` TUIs requires **non-blocking background spinal-cord reflexes** (e.g., an armed wall-avoidance or patrol rule that executes locally *during* LLM inference and yields the instant the next tool call arrives).

---

## 6. First-Hand Phenomenology: What Driving a Terminal Actually Feels Like to an LLM

Operating Supergravity's terminal directly from inside an LLM session clarifies intuitions that are easy to get wrong from outside the loop:

1. **You never experience continuous motion.** Even at 20–33 Hz local fast-sync, the LLM experiences reality as discrete still photographs separated by 5–8 seconds of darkness. Feeling "real-time" is entirely an illusion created by **local reflexes (`Until:`) + compact delta summaries (`changed_cells` + `changes_since_last_read`)**.
2. **Diffs with `fg` color integers feel effortless; full-screen text grids feel noisy.** Reading `{"row": 53, "col": 88, "text": "●", "fg": 15415095}` vs. `{"row": 40, "col": 116, "text": "●", "fg": 13446570}` requires zero mental arithmetic or column counting, completely eliminating off-by-one human-like visual errors.
3. **Turn count dominates wall-clock budget.** Because each LLM turn costs ~5–8 s regardless of whether the tool call takes 2 ms (`get_terminal_screen`) or 20 ms (`write_terminal`), **any workflow requiring 2 sequential turns loses every sub-15-second race** (modals, timeouts, unpaused fast TUIs). Packing perception + action + precondition + cleanup into **1 atomic call** is the single highest-leverage optimization in agentic terminal design.
4. **Co-op overlays have a distinct cadence from solo driving.** Drawing `highlight_terminal_region` polylines before every solo move doubles turn count unnecessarily; overlays shine in `Watch` / `Co-pilot` handoffs and explanations where human comprehension — not move throughput — is the objective.

---

## 7. Actionable System Findings Surfaced by First-Hand Dogfooding

Every finding below was directly observed during the Dec 29, 2026 live MCP sessions and maps cleanly to a targeted engineering fix:

| ID | Layer | Severity | Observed Symptom & Evidence | Root Cause | Recommended Fix |
| --- | --- | --- | --- | --- | --- |
| **MCP-1** | Supergravity frontend (`src/terminal/screenSnapshot.ts`) | **Medium** | Initial `122×61` `get_terminal_screen` exceeded `agy`'s inline output threshold (spilled to file); every `SinceFingerprint` diff re-sent 12 unchanged 122-char rows (`rows 0..11`, ~50% of payload bytes). | Truecolor canvas TUIs paint every cell with a non-default dark background color; `detectHighlightedRows` flags uniform canvas rows as `style: "bg"` and includes them even on compact diffs when unchanged. | Ignore the dominant canvas background color across the viewport when computing `style: "bg"` bars, and omit `highlighted_rows` (or send only changed highlighted rows) when `diff_applied: true` and highlight state is unchanged. |
| **MCP-2** | Supergravity agent tools (`src/agent/tools.rs`, `tool_defs.rs`) | **Medium** | Answering a mid-route 15 s quiz required an extra `get_terminal_screen(Find: "●")` turn (~6.5 s), losing the countdown by ~1 s. | `write_terminal` supports `IncludeScreen` + `SinceFingerprint` + region slicing, but does not accept `Find`. | Add optional `Find` parameter to `write_terminal` (applied whenever `IncludeScreen: true`) so `found_cells` returns in the same atomic post-write snapshot — zero extra turns on quizzes or Stage 5 decoy heads. |
| **MCP-3** | Benchmark skill (`.agents/skills/terminal-lab/SKILL.md`) | **High** | `OnTimeout: ["p"]` typed `p` into the open quiz prompt on Stage 3 (`74229 ms`). | Skill specified `"ForbidScreen": {"Pattern": "^\\? "}`, which fails to match row 60's leading space (`" ? How many..."`). | Update skill `ForbidScreen` and `RequireScreen` patterns to `"^\\s*\\? "`. |
| **MCP-4** | Supergravity MCP host (`src/mcp/server.rs`) | **Medium** | Live `--mcp-bridge` wire inspection showed `capture_terminal_image` emitted only `[('text', None, 363)]` with no `{ "type": "image" }` block. | `attach_terminal_image_block` looked up `parsed.get("file_path")`, whereas `capture_terminal_image` serializes the file path under `"path"`. | **Fixed:** Check `parsed.get("path").or_else(|| parsed.get("file_path"))` in `attach_terminal_image_block` so native MCP `image/png` blocks are emitted on the wire. |
| **MCP-5** | Supergravity `write_terminal` (`src/terminal/mod.rs`) | **High** | On `trigger_timeout` (when `ForbidScreen` withheld `OnTimeout`), `write_terminal` returned only the 1×2 `Until:` probe region (`viewport_text: "●"`) instead of the caller's requested `IncludeScreen` / `SinceFingerprint` diff, hiding row 60 (the quiz prompt) and forcing an extra `~6 s` read turn (causing 3/4 quizzes on Stage 4–5 to expire at median `14.4 s`). | The timeout return path reused the last `Until:` probe snapshot (which is cropped to the trigger's `@r0:r1:c0:c1` bounds) instead of capturing a fresh snapshot using the caller's `IncludeScreen` / `RowStart..ColEnd` / `SinceFingerprint` options. | **Fixed:** Fetch and return the caller's requested screen/diff/`Find` on `trigger_timeout`. Live Stage 5 re-test cut quiz latency from `14.4 s` (`1/4`) to `9.8 s` (`1/1`) in one atomic call. |
| **MCP-6** | Supergravity frontend (`src/terminal/screenSnapshot.ts`) | **Medium** | On `122×61` Stage 5, a simultaneous 5-row popup + HUD swap produced an ~11 KB diff (`~90` `changed_cells` + 9 header/footer `highlighted_rows`) that spilled past `agy`'s inline output cutoff, costing an extra `read_file` turn and burning `4.81 s` of unpaused runway. | `MAX_CHANGED_CELL_RUNS` (`128`) duplicated large multi-row popup redraws already in `changed_rows`, and `highlighted_rows` diffing was all-or-nothing (any single tick/score change re-sent all 9 unchanged chrome rows). | **Fixed:** Tightened `MAX_CHANGED_CELL_RUNS` to `48` and filtered `highlighted_rows` per-row against `priorFrame.highlightedRows` on `diff_applied: true`, cutting popup+HUD diffs to ~2–3 KB. |

---

## 8. Reproducibility Protocol & Roadmap for Publication

To turn this engineering study into a formal paper (e.g., *Splitting the Control Loop: Local Reflexes, Cell-Grid Diffs, and Co-op Guardrails for Real-Time Terminal Agents*), we propose the following evaluation matrix:

1. **Controlled Multi-Model Benchmark on *Terminal Lab*:**
   - **Models:** ≥ 3 distinct capability/latency tiers (e.g., frontier cloud model via Supergravity MCP, fast mid-tier cloud model, local quantized 35B model via Supergravity native runtime).
   - **Protocol:** Fixed `--seed 42`, identical prompt & skill, `>= 3` runs per model per stage (`Stage 1`, `Stage 3`, `Stage 4`, `Stage 5`), strict isolation of `runs/` during play, automated post-run scoring via `report.py`.
   - **Ablations:**
     1. *Text-only full snapshots* (no `SinceFingerprint`, no `Find`, no `Until:`)
     2. *Diff + `Find` + `fg` colors* (no `Until:`)
     3. *Full Split-Loop* (`SinceFingerprint` + `Find` + inline `Until:` + `OnTimeout` + `RequireScreen`/`ForbidScreen`)
     4. *Vision-only (`capture_terminal_image`)* at `100%`, `60%`, and `45%` scales.
2. **Real-World TUI Transfer (Isolated Fixtures Only):**
   - Measure transfer of the same primitives (`SinceFingerprint`, `highlighted_rows`, `ExpectBuffer`, `Until:`, `RequireScreen`/`ForbidScreen`, Co-op `Watch`/`Co-pilot`/`Drive`) onto isolated local `vim`, mock-cluster `k9s`, and local-repo `lazygit` tasks.
3. **Key Metrics to Report:**
   - Task completion & survival ticks/score; **reflex timing error** (`|trigger_waited_ms - expected_ticks × tick_ms|`); **tokens per decision**; **turns per subtask**; **modal reaction latency**; **safety violation rate** (shell leaks, stale-keymap sends, modal-corruption writes, human-takeover collisions).
