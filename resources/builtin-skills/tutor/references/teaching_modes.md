---
title: Teaching Modes Reference
---

# Teaching Modes — Detailed Guide

## Mode: Tour (Codebase Walkthrough)

### Structure
```
1. Orientation (2-3 min)
   - What is this project? (one sentence)
   - Tech stack overview
   - How to run/test/build

2. Architecture Overview (5-10 min)
   - High-level diagram (mermaid)
   - Core modules and responsibilities
   - Data flow for a typical request

3. Deep Dives (10-20 min each)
   - Pick 2-3 critical paths
   - Trace through code with annotations
   - Show tests as documentation

4. "Where to Start" Guide
   - Common tasks → entry points
   - Extension points
   - Gotchas and conventions
```

### Tour Script Template
```markdown
# [Project Name] Codebase Tour

## Quick Start
```bash
# Clone, install, run
```

## Architecture
```mermaid
graph TD
    A[Entry Point] --> B[Core Module]
    B --> C[Subsystem 1]
    B --> D[Subsystem 2]
```

## Key Modules
| Module | Purpose | Entry Points |
|--------|---------|--------------|
| `src/core` | ... | `main()` |
| `src/api` | ... | `handlers/` |

## Request Flow: [Typical Operation]
1. `entry.rs:42` — Receive request
2. `router.rs:15` — Route to handler
3. `handler.rs:88` — Business logic
4. `service.rs:200` — Data access
5. `response.rs:12` — Format response

## Extension Points
- Add a new handler: ...
- Add middleware: ...
- Custom storage backend: ...

## Conventions & Gotchas
- Error handling: `Result<T, AppError>` everywhere
- Async: tokio, no blocking in handlers
- Testing: `#[tokio::test]` with `test_utils::setup()`
```

---

## Mode: Concept (Concept Explanation)

### Framework: CONCRETE → ABSTRACT → PRACTICE

```
1. Hook (30 sec)
   - Real problem this solves
   - "You know how X is painful? This makes it Y."

2. Concrete Example (3-5 min)
   - Minimal working code
   - Run it, show output
   - Annotate key lines

3. Mental Model (2-3 min)
   - Diagram/analogy
   - "Think of it like..."
   - Core invariants

4. Abstract Definition (1-2 min)
   - Formal definition
   - Type signatures
   - Laws/properties

5. Variations & Patterns (3-5 min)
   - Common variants
   - When to use each
   - Anti-patterns

6. Practice (5-10 min)
   - Exercise 1: Modify the example
   - Exercise 2: Apply to new case
   - Exercise 3: Debug broken version

7. Checkpoint Questions
   - "What would happen if...?"
   - "When would you NOT use this?"
   - "How does this relate to [known concept]?"
```

### Concept Template
```markdown
# [Concept Name]

## The Problem
[Concrete scenario where this is needed]

## Minimal Example
```rust
// runnable, annotated
```

## Mental Model
```mermaid
graph LR
    A[Input] --> B[Transform] --> C[Output]
```
*Analogy: Like a [familiar thing] where...*

## Core Idea
[One-paragraph essence]

## Key Properties
- Property 1: ...
- Property 2: ...

## Common Patterns
| Pattern | When to Use | Example |
|---------|-------------|---------|
| ... | ... | ... |

## Anti-Patterns
❌ Don't do X — because Y
✅ Instead do Z

## Exercises
1. **Modify**: Change X to Y in the example
2. **Apply**: Use this for [different scenario]
3. **Debug**: Fix the broken version below

## Checkpoint
- Q: What happens when...?
- Q: Why not just use...?
```

---

## Mode: Tutorial (Interactive Tutorial)

### Structure
```
# Tutorial: [Title]

## Prerequisites
- [ ] Concept A understood
- [ ] Tool B installed
- [ ] Repo cloned

## Learning Objectives
By the end, you will be able to:
- [ ] Do X
- [ ] Explain Y
- [ ] Debug Z

## Steps

### Step 1: [Name] (5 min)
**Goal**: ...
**Concept**: ...

```bash
# Command to run
```

**Checkpoint**: What does the output tell you?
> 💡 Hint: Look for...

---

### Step 2: [Name] (10 min)
...

## Challenges
🟢 Easy: ...
🟡 Medium: ...
🔴 Hard: ...

## Summary
- Key takeaway 1
- Key takeaway 2
- Where to go next
```

### Tutorial Best Practices
- **One concept per step** — don't compound
- **Runnable at each step** — user sees progress
- **Hints, not answers** — progressive disclosure
- **Validation** — how user knows they succeeded
- **Time estimates** — set expectations

---

## Mode: Explain (Code Explanation)

### Annotation Levels
```
Level 1: What (surface)
  // This function validates user input

Level 2: How (mechanism)
  // Iterates through rules, short-circuits on first failure

Level 3: Why (design rationale)
  // Fail-fast for UX: show first error, not all 50

Level 4: Context (system view)
  // Called from register_handler → validation_middleware
  // Part of the "defense in depth" strategy with DB constraints
```

### Explanation Template
```markdown
# Explanation: [file/function]

## Overview
[2-3 sentences: what, why, where it fits]

## Annotated Code
```rust
// [Level 1-4 annotations inline]
```

## Key Decisions
| Decision | Rationale | Alternative Considered |
|----------|-----------|------------------------|
| ... | ... | ... |

## Data Flow
```mermaid
sequenceDiagram
    A->>B: ...
    B->>C: ...
```

## Related Patterns in Codebase
- Similar pattern in `other_file.rs:123`
- Generalized as `trait X` in `core/traits.rs`

## Questions to Deepen Understanding
- What if we removed line X?
- How would this scale to 10x load?
- What breaks if Y changes?
```

---

## Mode: Path (Learning Path)

### Structure
```markdown
# Learning Path: [Goal]

## Target Audience
- Knows: [prerequisites]
- Wants to: [outcome]

## Skill Assessment
Quick self-check — can you:
- [ ] Task A?
- [ ] Task B?

## Milestones

### Milestone 1: Foundation (Week 1)
**Objective**: ...
**Resources**:
- Concept: [link]
- Tutorial: [link]
- Practice: [exercise]

**Project**: Build [small thing]
**Validation**: [how to know you're ready]

---

### Milestone 2: [Name] (Week 2)
...

## Capstone Project
Build [substantial project] demonstrating all skills.

## Ongoing Practice
- Weekly: ...
- Monthly: ...
- Community: ...
```

### Pre-built Paths to Include
1. **Rust for Backend Devs** — from basics to async, traits, tokio, axum
2. **React Performance** — rendering, memo, virtualization, profiling
3. **Distributed Systems Fundamentals** — consensus, replication, observability
4. **Database Internals** — B-trees, WAL, isolation levels, query planning
5. **Compiler Basics** — lexing, parsing, type checking, codegen
6. **Security Engineering** — threat modeling, crypto, authz, hardening