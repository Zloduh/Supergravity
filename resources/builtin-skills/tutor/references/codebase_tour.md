---
title: Codebase Tour Guide
---

# Codebase Tour — Facilitator Guide

## Preparation (Before Session)

### 1. Reconnaissance (15-30 min)
```bash
# Get the lay of the land
find . -name "*.rs" -o -name "*.ts" -o -name "*.py" | head -50
ls -la
cat README.md 2>/dev/null || echo "No README"
cat Cargo.toml 2>/dev/null || cat package.json 2>/dev/null || cat pyproject.toml 2>/dev/null
```

### 2. Identify Entry Points
- CLI: `main.rs`, `cli.rs`, `bin/`
- Server: `main.rs` → `run_server()`, `Router::new()`
- Library: `lib.rs` public exports
- Tests: `tests/` or `#[cfg(test)]` modules

### 3. Map Core Modules
```bash
# Find largest/most connected files
wc -l $(find . -name "*.rs" -o -name "*.ts") | sort -n | tail -20
# Find trait definitions (abstractions)
grep -r "trait " --include="*.rs" | head -20
# Find key types
grep -r "struct " --include="*.rs" | grep -v test | head -30
```

### 4. Trace a Request
Pick one user-facing operation and trace it:
```
User action → HTTP handler → Service → Repository → DB
                ↓
           Middleware → Auth → Validation
```

---

## During the Tour

### Opening (2 min)
> "This is [Project]. It solves [problem] for [users]. Tech stack: [languages, frameworks, infra]. Let me show you how it works."

### Architecture Diagram (3 min)
Draw live or show pre-made mermaid:
```mermaid
graph TB
    Client[Client] --> API[API Layer]
    API --> Auth[Auth Middleware]
    API --> Routes[Route Handlers]
    Routes --> Services[Domain Services]
    Services --> Repos[Repositories]
    Repos --> DB[(Database)]
    Services --> Cache[Cache]
    Services --> Queue[Message Queue]
```

### Module Walkthrough (15-20 min)
For each core module:
1. **Purpose** — one sentence
2. **Public API** — key functions/types exported
3. **Internal structure** — private modules
4. **Dependencies** — what it uses, what uses it
5. **Tests** — where to see it in action

### Live Code Trace (10 min)
Pick a feature, open files, add temporary comments:
```rust
// TOUR: This is where the request enters
pub async fn handle_request(req: Request) -> Response {
    // TOUR: Auth check happens here
    let user = auth_middleware(req).await?;
    // TOUR: Business logic delegated to service
    let result = service.do_thing(user, req.payload).await?;
    // TOUR: Response formatted here
    Ok(Response::json(result))
}
```

### "Where to Start" Cheat Sheet (3 min)
| Task | Start Here | Key Files |
|------|------------|-----------|
| Add new API endpoint | `routes/` | `handlers/`, `schemas/` |
| Add database field | `models/` | `migrations/`, `repos/` |
| Add background job | `jobs/` | `queue/`, `workers/` |
| Fix bug in X | `services/x.rs` | `tests/x_test.rs` |

---

## Tour Variants

### New Hire Onboarding (45-60 min)
- Full architecture + tooling + conventions + first PR walkthrough
- Pair on a "good first issue"

### Feature Deep Dive (20-30 min)
- One feature end-to-end
- Design decisions, tradeoffs, future work

### Bug Hunt (15-20 min)
- Trace from symptom to root cause
- Show debugging techniques

### Refactoring Preview (15 min)
- Show current structure
- Propose new structure
- Discuss migration path

---

## Tips for Effective Tours

1. **Narrate your navigation** — "I'm opening X because..."
2. **Use search liberally** — "Let me find where this trait is implemented"
3. **Show tests** — "Here's how we know this works"
4. **Admit uncertainty** — "I haven't looked at this module recently, let's explore together"
5. **Create artifacts** — Leave behind a TOUR.md or annotated files
6. **Check in** — "Does this match your mental model?" "Want to go deeper here?"

---

## Post-Tour Deliverables

Create a `TOUR.md` in the repo root:
```markdown
# Codebase Tour — [Date]

## Overview
[Project description]

## Architecture
[Mermaid diagram]

## Key Modules
[Table with purpose, entry points, tests]

## Request Flow: [Main Operation]
[Step-by-step trace]

## Conventions
- Error handling: ...
- Async: ...
- Testing: ...

## Where to Start
[Task → File mapping]

## Open Questions / Areas to Explore
- [ ] ...
```

This becomes living documentation for future tours.