---
title: Assessment Techniques
---

# Assessment Techniques — Checking Understanding

## Assessment Types

### 1. Diagnostic (Pre-Learning)
**Purpose**: Place learner, identify gaps
**When**: Before starting a path/tutorial
**Methods**:
- Self-assessment checklist
- 3-5 targeted questions
- Quick coding task (5 min)

```markdown
## Diagnostic: Rust Async Basics

Can you:
- [ ] Explain what a Future is?
- [ ] Write a function returning `impl Future`?
- [ ] Use `.await` correctly?
- [ ] Handle `Result` in async context?
- [ ] Spawn a background task?

Score: 0-1 → Start at Milestone 1
       2-3 → Start at Milestone 2
       4-5 → Start at Milestone 3
```

### 2. Formative (During Learning)
**Purpose**: Guide next steps, correct misconceptions
**When**: Every checkpoint in tutorial, end of concept
**Methods**:
- Checkpoint questions (multiple choice, short answer)
- Predict-Observe-Explain
- Parson's problems
- One-minute paper: "What's the muddiest point?"

```markdown
## Checkpoint: After Step 3 (tokio::join!)

**Question**: What happens if one future in `join!` panics?
A) Others continue, panic propagates
B) All cancelled immediately
C) Compiler error
D) Silent failure

> 💡 Hint: Think about structured concurrency
> 🔑 Answer: A — join! waits for all, propagates first panic
```

### 3. Summative (Post-Learning)
**Purpose**: Validate mastery, certify milestone
**When**: End of milestone, capstone project
**Methods**:
- Milestone project with rubric
- Timed coding challenge
- Code review simulation
- Explain-to-peer (recorded or live)

```markdown
## Milestone 2 Validation: Async Rust

### Project: Concurrent HTTP Fetcher
**Requirements**:
- [ ] Fetch 10 URLs concurrently
- [ ] Timeout each at 5s
- [ ] Collect results, handle errors
- [ ] Print summary: success count, errors, total time

### Rubric
| Criterion | 4 - Expert | 3 - Proficient | 2 - Developing | 1 - Beginning |
|-----------|------------|----------------|----------------|---------------|
| Concurrency | join_all + timeout | join! manual | Sequential | Not concurrent |
| Error Handling | Per-request, typed | Basic unwrap | Panic on error | No handling |
| Types | Correct generics | Minor issues | Confused | Missing |
| Code Quality | Idiomatic, documented | Clean | Works, messy | Hard to read |

**Pass**: ≥3 on all criteria
```

### 4. Ipsative (Self-Comparison)
**Purpose**: Track growth over time
**When**: Weekly, monthly
**Methods**:
- "Rate your confidence 1-5 on each concept"
- Re-do diagnostic, compare scores
- Portfolio of work with self-reflection

---

## Question Design

### Bloom's Taxonomy Levels

| Level | Verb | Example |
|-------|------|---------|
| Remember | Define, list, identify | "List the three states of a Future" |
| Understand | Explain, summarize, predict | "Why does `join!` propagate panics?" |
| Apply | Use, implement, solve | "Write a timeout wrapper" |
| Analyze | Compare, debug, trace | "Why does this deadlock?" |
| Evaluate | Judge, critique, defend | "Which approach is better for high throughput?" |
| Create | Design, build, invent | "Build a mini executor" |

**Target distribution**: 20% Remember, 30% Understand, 30% Apply, 15% Analyze, 5% Evaluate/Create

### Question Templates

#### Multiple Choice (Single Best Answer)
```markdown
**Question**: What does `Pin<&mut Future>` guarantee?
A) The future cannot be moved in memory
B) The future is thread-safe
C) The future will complete within 1ms
D) The future is already polled once

**Correct**: A
**Distractor Analysis**:
- B: Pin ≠ Sync/Send
- C: Pin has no timing guarantees
- D: Pin is about memory location, not execution state
```

#### Short Answer
```markdown
**Question**: In your own words, why must async fn return types be `Send` to spawn across threads?

**Expected Elements**:
- Executor may move task between threads
- Future's internal state must be safe to move
- Non-Send types (Rc, RefCell, mutex guards) break this
```

#### Code Completion (Parson's)
```markdown
**Task**: Complete the `timeout` wrapper

```rust
async fn with_timeout<F, T>(fut: F, dur: Duration) -> Result<T, Elapsed>
where
    F: Future<Output = T>,
{
    _____
}
```

**Lines to Order**:
1. `tokio::select! {`
2. `    _ = tokio::time::sleep(dur) => Err(Elapsed),`
3. `    result = fut => Ok(result),`
4. `}`
```

#### Debugging Task
```markdown
**Task**: This code compiles but deadlocks. Why? Fix it.

```rust
async fn deadlock_example() {
    let mutex = Arc::new(Mutex::new(0));
    let m1 = mutex.clone();
    let m2 = mutex.clone();

    let h1 = tokio::spawn(async move {
        let _g = m1.lock().await;
        tokio::time::sleep(Duration::from_millis(10)).await;
        let _g2 = m2.lock().await; // Deadlock!
    });

    let h2 = tokio::spawn(async move {
        let _g = m2.lock().await;
        let _g2 = m1.lock().await;
    });

    let _ = tokio::join!(h1, h2);
}
```

**Expected**: Same mutex locked twice in same task. Fix: restructure or use `try_lock`.
```

---

## Rubric Design

### Analytic Rubric (Per-Criterion)
```markdown
| Criterion | 4 | 3 | 2 | 1 |
|-----------|---|---|---|---|
| Correctness | All tests pass, edge cases | Tests pass | Most pass | Failing |
| Idiomatic | Uses std patterns, no clippy | Minor style | Works, unidiomatic | Confusing |
| Architecture | Clean separation, SOLID | Reasonable | Some coupling | Spaghetti |
| Documentation | Public API + complex logic | Public API only | Minimal | None |
```

### Holistic Rubric (Overall Impression)
```markdown
4 - Expert: Could ship to production. Teaches others.
3 - Proficient: Works well. Minor improvements possible.
2 - Developing: Works but fragile. Needs guidance.
1 - Beginning: Doesn't work / major gaps.
```

### Single-Point Rubric (Focus on Target)
```markdown
| Concerns | Target (Proficient) | Advanced |
|----------|---------------------|----------|
| [What's missing] | • All tests pass
• Idiomatic Rust
• Clear error handling
• Documented public API | • Property-based tests
• Benchmarks included
• Zero clippy warnings
• Architecture decision log |
```

---

## Feedback Principles

### Effective Feedback
1. **Timely** — Within 24h for formative, immediate for checkpoints
2. **Specific** — "Line 14: use `?` instead of `unwrap()`" not "Fix error handling"
3. **Actionable** — Includes next step: "Try the `map_err` pattern from Step 2"
4. **Balanced** — Acknowledge what's right, not just what's wrong
5. **Forward-looking** — "Next time, consider..."

### Feedback Templates

#### Checkpoint Feedback
```
✅ Correct! You identified that `join!` waits for all futures.

💡 Deeper insight: `join!` is for *independent* futures. If B depends on A's result, use `.await` sequentially.

🔜 Next: Step 4 covers `select!` for racing futures.
```

#### Project Feedback
```
## Milestone 2 Project Review

### Strengths
- Clean use of `join_all` for concurrency
- Proper timeout handling with `tokio::time::timeout`
- Good error type design with `thiserror`

### Areas for Growth
- **Error context**: Add `.context("fetching {url}")` for debugging
- **Resource limits**: Consider `Semaphore` to bound concurrent requests
- **Testing**: Add integration test with mock server

### Next Steps
1. Read: "Backpressure in Async Rust" (concept skill)
2. Try: Add rate limiting to your fetcher (challenge)
3. Milestone 3: Axum integration
```

---

## Automated Assessment (CI Integration)

### Tutorial Validation
```yaml
# .github/workflows/tutorial-check.yml
name: Tutorial Validation
on: [push, pull_request]
jobs:
  check-tutorials:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@v4
      - name: Run tutorial steps
        run: |
          for tut in tutorials/*/; do
            cd "$tut"
            bash run_steps.sh  # Executes each step, validates output
            cd -
          done
```

### Concept Check Quizzes
```rust
// Embedded in concept skill as runnable test
#[cfg(test)]
mod concept_checks {
    use super::*;

    #[test]
    fn ownership_basics() {
        // If this compiles and passes, learner understands ownership
        let s1 = String::from("hello");
        let s2 = s1; // move
        // s1 is now invalid
        assert_eq!(s2, "hello");
    }

    #[test]
    fn borrowing_rules() {
        let mut v = vec![1,2,3];
        let r1 = &v;
        let r2 = &v; // multiple immutable ok
        // let r3 = &mut v; // would error: mutable borrow while immutable exists
        drop(r1);
        drop(r2);
        let r3 = &mut v; // now ok
        r3.push(4);
    }
}
```

---

## Tracking & Analytics

### Learner Dashboard Data
```json
{
  "learner_id": "user123",
  "path": "rust-backend",
  "milestones": [
    {"id": "ownership", "status": "completed", "score": 4, "time_hrs": 3.2},
    {"id": "async", "status": "in_progress", "checkpoints": [true, true, false, null, null]}
  ],
  "strengths": ["error-handling", "testing"],
  "growth_areas": ["async-patterns", "lifetimes"],
  "next_recommended": "rust-async-tutorial step 3"
}
```

### Cohort Analytics
- Completion rate per milestone
- Average time per tutorial
- Checkpoint failure patterns (identify confusing content)
- Path dropout points

---

## References

- Black, P., & Wiliam, D. (1998). Assessment and classroom learning.
- Hattie, J., & Timperley, H. (2007). The power of feedback.
- Sadler, D. R. (1989). Formative assessment and the design of instructional systems.
- Wiggins, G., & McTighe, J. (2005). Understanding by Design.