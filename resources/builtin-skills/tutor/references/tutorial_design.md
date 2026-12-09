---
title: Tutorial Design Guide
---

# Tutorial Design — Creating Effective Interactive Tutorials

## Tutorial Anatomy

```
# Tutorial: [Clear, Outcome-Focused Title]

## Prerequisites Checklist
- [ ] Concept: [link to concept explanation]
- [ ] Tool: [installation command]
- [ ] Environment: [setup steps]
- [ ] Time: ~XX minutes

## Learning Objectives
By the end of this tutorial, you will be able to:
- [ ] **Do**: [observable action]
- [ ] **Explain**: [concept in your own words]
- [ ] **Debug**: [common failure mode]

## Why This Matters
[2-3 sentences connecting to real problems the learner faces]

---

## Step 1: [Verb Phrase] (X min)

### Goal
[One sentence: what we're building in this step]

### Concept
[One sentence: the key idea this step teaches]

### Instructions
```bash
# Exact commands to run
```

### Expected Output
```
[What success looks like]
```

### ✅ Checkpoint
**Question**: [Specific question testing understanding]
> 💡 **Hint**: [Progressive hint if stuck]
> 🔑 **Answer**: [Collapsible answer]

### 🤔 Reflect
[Optional: "Why did we do X instead of Y?"]

---

## Step 2: [Verb Phrase] (X min)
[Repeat structure]

---

## Challenges (Optional Extension)

### 🟢 Level 1: [Name] (5 min)
[Small variation on tutorial]

### 🟡 Level 2: [Name] (15 min)
[New application of concepts]

### 🔴 Level 3: [Name] (30 min)
[Open-ended project]

---

## Summary

### Key Takeaways
1. [Concept 1]
2. [Concept 2]
3. [Concept 3]

### Mental Model Recap
```mermaid
[Diagram summarizing the mental model]
```

### Common Mistakes to Avoid
| Mistake | Why It's Wrong | Correct Approach |
|---------|----------------|------------------|
| ... | ... | ... |

### What's Next
- **Deeper**: [Advanced tutorial]
- **Related**: [Adjacent topic tutorial]
- **Apply**: [Project idea using these skills]

---

## Cheat Sheet
[One-page reference: commands, patterns, key types]
```

---

## Design Principles

### 1. One Learning Objective Per Step
Each step teaches exactly one new thing. If you need two, make two steps.

### 2. Runnable at Every Checkpoint
The user should be able to run code and see output after every step. No "trust me, it works later."

### 3. Time Estimates Are Promises
If you say 5 min, it takes 5 min for a novice. Test with someone unfamiliar.

### 4. Hints, Not Answers
Progressive disclosure:
- Hint 1: Nudge toward right direction
- Hint 2: Specific clue
- Hint 3: Nearly the answer
- Answer: Full solution (collapsible)

### 5. Validate, Don't Just Instruct
Every step needs a way for the learner to know they succeeded:
- Output matches expected
- Test passes
- UI shows expected state
- File exists with correct content

### 6. Cognitive Load Management
- Max 3 new concepts per tutorial
- Max 7 steps per tutorial
- Chunk related steps with clear headers
- Provide "breather" steps (run, observe, reflect)

---

## Tutorial Types

### Type A: Hello World (5-10 min)
- Single file, single concept
- Goal: "It works!" moment
- Example: "Your first Rust async function"

### Type B: Feature Walkthrough (15-30 min)
- Build a complete small feature
- 3-5 steps, each adding a piece
- Goal: See how pieces fit together
- Example: "Build a REST endpoint with validation"

### Type C: Debugging Lab (15-20 min)
- Start with broken code
- Guided investigation
- Goal: Learn diagnostic process
- Example: "Fix the memory leak in this service"

### Type D: Comparison Lab (20-30 min)
- Implement same thing 2-3 ways
- Compare tradeoffs
- Goal: Develop judgment
- Example: "Sync vs async vs channels for this workload"

### Type E: Capstone Project (60+ min)
- Multi-feature project
- Minimal guidance, maximum synthesis
- Goal: Demonstrate mastery
- Example: "Build a mini Redis clone"

---

## Writing Checklist

### Before Writing
- [ ] Define the single learning outcome
- [ ] Identify prerequisites (link to concept skills)
- [ ] Choose tutorial type
- [ ] Sketch step outline

### During Writing
- [ ] Each step has: Goal, Concept, Instructions, Output, Checkpoint
- [ ] All code blocks are copy-paste runnable
- [ ] Time estimates are realistic
- [ ] Hints provided for each checkpoint
- [ ] Diagrams for mental models
- [ ] No forward references ("we'll cover this later")

### After Writing
- [ ] Run through completely as a novice
- [ ] Verify all commands work
- [ ] Check timing
- [ ] Get feedback from target audience
- [ ] Add to tutorial index

---

## Common Pitfalls

| Pitfall | Symptom | Fix |
|---------|---------|-----|
| Too much context | Learner loses thread | Move context to prerequisites/concept skill |
| Steps too big | Cognitive overload | Split into micro-steps |
| No validation | "I think it worked?" | Add explicit checkpoint |
| Assumes knowledge | "What's a trait?" | Link prerequisite concept |
| No mental model | "Why does this work?" | Add diagram/analogy section |
| Single path | "What if I want X?" | Add challenges/extensions |
| No summary | Forgotten next day | Always include takeaways + cheat sheet |

---

## Tutorial Templates by Domain

### Rust: Async Basics
```
Step 1: Spawn a task (tokio::spawn)
Step 2: Await a future (.await)
Step 3: Join multiple (tokio::join!)
Step 4: Timeout (tokio::time::timeout)
Step 5: Channel communication (mpsc::channel)
```

### React: State Management
```
Step 1: useState basics
Step 2: useReducer for complex state
Step 3: Context for global state
Step 4: Custom hook extraction
Step 5: Performance with useMemo/useCallback
```

### SQL: Query Optimization
```
Step 1: EXPLAIN ANALYZE basics
Step 2: Index strategies
Step 3: Join order optimization
Step 4: Partitioning
Step 5: Caching layer
```

### Git: Advanced Workflows
```
Step 1: Interactive rebase
Step 2: Bisect for regression hunting
Step 3: Worktrees for parallel work
Step 4: Reflog recovery
Step 5: Custom merge drivers
```