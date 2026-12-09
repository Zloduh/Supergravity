---
title: Learning Path Templates
---

# Learning Path Templates — Curated Skill Progressions

## Path Design Principles

1. **Assessment First** — Quick self-check to place learner
2. **Milestone-Based** — Clear checkpoints with validation
3. **Project-Driven** — Each milestone produces something real
4. **Adaptive** — Fast track / deep dive options
5. **Social** — Community, pair programming, code review

---

## Template: Learning Path Structure

```markdown
# Learning Path: [Name]

## Target Audience
- **Current level**: [e.g., "knows Python, new to Rust"]
- **Goal**: [e.g., "build production async services in Rust"]
- **Time commitment**: [e.g., "4 weeks, 5 hrs/week"]

## Quick Self-Assessment
Can you:
- [ ] Task A? (if no → start at Milestone 1)
- [ ] Task B? (if no → start at Milestone 2)
- [ ] Task C? (if no → start at Milestone 3)

*Start at the first milestone where you can't check the box.*

---

## Milestone 1: [Name] (Week 1)

### Objective
[One sentence outcome]

### Prerequisites
- Concept: [link]
- Tool: [install command]

### Learning Resources
| Type | Resource | Time |
|------|----------|------|
| Concept | [Skill: concept-name] | 20 min |
| Tutorial | [Skill: tutorial-name] | 30 min |
| Reference | [Doc link] | 10 min |

### Practice Exercises
1. **Guided**: [Tutorial link] — builds X
2. **Independent**: [Exercise description] — builds Y
3. **Stretch**: [Exercise description] — builds Z

### Milestone Project
**Build**: [Concrete deliverable]
**Requirements**:
- [ ] Feature A
- [ ] Feature B
- [ ] Tests pass
- [ ] Runs without errors

### Validation
How to know you're ready for next milestone:
- [ ] Can explain [concept] to a peer
- [ ] Project builds and tests pass
- [ ] Completed stretch exercise

### Fast Track (if experienced)
- Skip tutorial, do only milestone project
- Time: ~2 hours instead of ~5

---

## Milestone 2: [Name] (Week 2)
[Repeat structure]

---

## Milestone 3: [Name] (Week 3)
[Repeat structure]

---

## Capstone Project (Week 4)

### Project: [Name]
**Description**: [2-3 sentences]
**Scope**: [What's in/out of scope]

### Requirements
**Must Have**:
- [ ] Core feature 1
- [ ] Core feature 2
- [ ] Error handling
- [ ] Tests (unit + integration)
- [ ] Documentation (README + API docs)

**Nice to Have**:
- [ ] Observability (metrics, logs, traces)
- [ ] CI/CD pipeline
- [ ] Performance benchmarks
- [ ] Deployment config

### Evaluation Rubric
| Criterion | Excellent | Good | Needs Work |
|-----------|-----------|------|------------|
| Correctness | All tests pass, handles edge cases | Tests pass, minor gaps | Failing tests, missing cases |
| Code Quality | Idiomatic, well-structured, documented | Clean, minor style issues | Inconsistent, hard to follow |
| Architecture | Clear separation, extensible | Reasonable modules | Monolithic, coupled |
| Learning | Demonstrates all milestone concepts | Covers most concepts | Misses key concepts |

### Submission
- Push to GitHub repo
- Open PR with self-review
- Pair review session (optional)

---

## Ongoing Practice

### Weekly (30 min)
- [ ] Read one relevant blog post / paper
- [ ] Solve one coding challenge
- [ ] Review one PR in the ecosystem

### Monthly (2 hrs)
- [ ] Build a small side project
- [ ] Write a blog post / tutorial
- [ ] Contribute to open source

### Quarterly (1 day)
- [ ] Deep dive into advanced topic
- [ ] Attend conference / watch talks
- [ ] Mentor someone earlier in path

---

## Community & Support

- **Discord/Slack**: [Link] — #learning-path-[name]
- **Office Hours**: [Schedule] — bring questions
- **Study Groups**: [Formation process]
- **Mentor Matching**: [Process]
```

---

## Pre-Built Learning Paths

### 1. Rust for Backend Developers
**Audience**: Knows Python/Go/Java, wants production Rust
**Duration**: 4 weeks, 5 hrs/week

| Milestone | Focus | Project |
|-----------|-------|---------|
| 1 | Ownership, borrowing, traits, generics | CLI todo app |
| 2 | Async, tokio, futures, streams | Echo server |
| 3 | Axum, tower, middleware, extraction | REST API with auth |
| 4 | SQLx, migrations, transactions, testing | Full CRUD service |
| Capstone | Observability, deployment, perf | Production-ready service |

**Concept Skills**: `rust-ownership`, `rust-async`, `rust-traits`, `rust-error-handling`
**Tutorial Skills**: `rust-cli-tutorial`, `rust-async-tutorial`, `rust-axum-tutorial`, `rust-sqlx-tutorial`

---

### 2. React Performance Mastery
**Audience**: Knows React, wants expert-level perf skills
**Duration**: 3 weeks, 4 hrs/week

| Milestone | Focus | Project |
|-----------|-------|---------|
| 1 | Rendering model, reconciliation, keys | DevTools profiling |
| 2 | Memoization (memo, useMemo, useCallback) | Optimize dashboard |
| 3 | Virtualization, code splitting, lazy | Large list app |
| 4 | State architecture, selectors, atoms | Real-time collab editor |
| Capstone | End-to-end perf audit | Production app audit |

**Concept Skills**: `react-rendering`, `react-memoization`, `react-virtualization`, `react-state-architecture`
**Tutorial Skills**: `react-profiling-tutorial`, `react-memo-tutorial`, `react-virtual-tutorial`, `react-zustand-tutorial`

---

### 3. Distributed Systems Fundamentals
**Audience**: Backend dev, wants systems depth
**Duration**: 6 weeks, 4 hrs/week

| Milestone | Focus | Project |
|-----------|-------|---------|
| 1 | Network basics, latency, bandwidth | TCP echo + latency viz |
| 2 | Consensus (Raft), replication | Mini etcd |
| 3 | Partitioning, sharding, consistent hashing | Sharded KV store |
| 4 | Observability (metrics, traces, logs) | Instrumented service |
| 5 | Failure modes, chaos engineering | Chaos experiments |
| 6 | Design patterns (CQRS, event sourcing) | Event-driven system |
| Capstone | Design review + implementation | Production-grade system |

**Concept Skills**: `distributed-consensus`, `distributed-partitioning`, `distributed-observability`, `distributed-patterns`
**Tutorial Skills**: `raft-tutorial`, `sharding-tutorial`, `opentelemetry-tutorial`, `chaos-tutorial`

---

### 4. Database Internals
**Audience**: Uses databases, wants to understand internals
**Duration**: 4 weeks, 5 hrs/week

| Milestone | Focus | Project |
|-----------|-------|---------|
| 1 | Storage engines (B-tree, LSM), WAL | Mini LSM tree |
| 2 | Query execution, planners, optimizers | Simple SQL executor |
| 3 | Concurrency (MVCC, locking, isolation) | Transaction manager |
| 4 | Replication, consensus, distributed SQL | Multi-node cluster |
| Capstone | Build a toy database | SQLite-compatible subset |

**Concept Skills**: `db-storage-engines`, `db-query-execution`, `db-concurrency`, `db-replication`
**Tutorial Skills**: `lsm-tree-tutorial`, `query-planner-tutorial`, `mvcc-tutorial`, `raft-replication-tutorial`

---

### 5. Security Engineering
**Audience**: Developer, wants security mindset
**Duration**: 4 weeks, 4 hrs/week

| Milestone | Focus | Project |
|-----------|-------|---------|
| 1 | Threat modeling, STRIDE, attack trees | Threat model for app |
| 2 | Crypto basics (hashing, AEAD, KDF, signatures) | Secure token system |
| 3 | AuthN/AuthZ (OAuth2, OIDC, JWT, PASETO) | Auth service |
| 4 | Hardening (input validation, CSP, headers, secrets) | Hardened deployment |
| Capstone | Security audit + remediation | Audit report + fixes |

**Concept Skills**: `security-threat-modeling`, `security-crypto`, `security-auth`, `security-hardening`
**Tutorial Skills**: `threat-modeling-tutorial`, `crypto-tutorial`, `oauth-tutorial`, `hardening-tutorial`

---

### 6. Compiler Basics
**Audience**: Curious dev, wants to understand compilers
**Duration**: 4 weeks, 5 hrs/week

| Milestone | Focus | Project |
|-----------|-------|---------|
| 1 | Lexing, tokens, regex | Lexer for mini-lang |
| 2 | Parsing (recursive descent, Pratt) | Parser + AST |
| 3 | Type checking, inference | Type checker |
| 4 | Codegen (bytecode, LLVM, WASM) | Interpreter + compiler |
| Capstone | Language design + implementation | Working language |

**Concept Skills**: `compiler-lexing`, `compiler-parsing`, `compiler-type-checking`, `compiler-codegen`
**Tutorial Skills**: `lexer-tutorial`, `parser-tutorial`, `typechecker-tutorial`, `codegen-tutorial`

---

## Creating Custom Paths

### For a Specific Codebase
```markdown
# Learning Path: [Codebase Name] Contributor

## Milestone 1: Orientation (Day 1)
- Tour: [Run codebase tour skill]
- Setup: Dev environment, run tests
- First PR: Good first issue (label: good-first-issue)

## Milestone 2: Core Domain (Week 1)
- Concept: [Domain concept skill]
- Tutorial: [Feature implementation tutorial]
- PR: Implement small feature

## Milestone 3: Advanced Areas (Week 2)
- Concept: [Advanced concept]
- Debug: [Debugging lab]
- PR: Fix non-trivial bug

## Milestone 4: Ownership (Week 3+)
- Design: Propose and implement feature
- Review: Review others' PRs
- Mentor: Help new contributors
```

### For a Team
```markdown
# Learning Path: Team Onboarding

## Week 1: Foundations
- Codebase tour (pair with buddy)
- Tooling setup (IDE, debug, test)
- First deploy to staging

## Week 2: Domain
- Domain concept workshops (2 hrs each)
- Pair on real ticket
- Code review shadowing

## Week 3: Independence
- Solo ticket (with mentor review)
- Incident response drill
- Architecture decision log review

## Week 4: Contribution
- Propose improvement
- Write ADR
- Mentor next new hire
```

---

## Path Registry

Store paths as JSON for programmatic access:

```json
{
  "id": "rust-backend",
  "name": "Rust for Backend Developers",
  "description": "From basics to production async services",
  "audience": "Knows Python/Go/Java, new to Rust",
  "duration_weeks": 4,
  "hours_per_week": 5,
  "milestones": [
    {
      "id": "ownership",
      "name": "Ownership & Type System",
      "week": 1,
      "concept_skills": ["rust-ownership", "rust-traits"],
      "tutorial_skills": ["rust-cli-tutorial"],
      "project": "cli-todo-app",
      "validation": ["explain-ownership", "tests-pass"]
    }
  ],
  "capstone": {
    "name": "Production Service",
    "requirements": ["auth", "db", "observability", "deploy"],
    "rubric": "rust-backend-capstone-rubric"
  },
  "community": {
    "channel": "#rust-backend-path",
    "office_hours": "Tue 4pm UTC",
    "mentor_pool": ["@alice", "@bob"]
  }
}
```