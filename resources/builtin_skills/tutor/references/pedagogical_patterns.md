---
title: Pedagogical Patterns Reference
---

# Pedagogical Patterns — Reusable Teaching Techniques

## Pattern Catalog

### 1. Worked Example → Faded Example → Practice
**Structure**: Show complete solution → Show partial (learner fills gaps) → Learner does full
**Use for**: Syntax, algorithms, API usage
**Example**:
```
Worked:  fn add(a: i32, b: i32) -> i32 { a + b }
Faded:   fn sub(a: i32, b: i32) -> i32 { a _ b }  // fill in
Practice: fn mul(a: i32, b: i32) -> i32 { ??? }   // you write
```

### 2. Predict-Observe-Explain (POE)
**Structure**: Predict outcome → Run code → Explain discrepancy
**Use for**: Mental model correction, surprising behavior
**Example**:
```rust
// Predict: What prints?
let mut v = vec![1,2,3];
for x in &v { v.push(4); }  // compile error? runtime panic? infinite?
// Observe: Run it
// Explain: Why? (borrowing rules)
```

### 3. Parson's Problems (Code Reordering)
**Structure**: Give scrambled lines, learner orders them
**Use for**: Syntax, control flow, algorithm steps
**Example**:
```rust
// Put in order:
let result = handle(req).await?;
let req = parse_request(bytes)?;
let bytes = read_stream(stream).await?;
let response = format_response(result);
Ok(response)
```

### 4. Minimal Pair Contrast
**Structure**: Show two nearly identical examples with different outcomes
**Use for**: Highlighting subtle distinctions
**Example**:
```rust
// A: moves ownership
fn take(s: String) { println!("{}", s); }
let x = String::from("hi");
take(x); // x moved

// B: borrows
fn borrow(s: &String) { println!("{}", s); }
let y = String::from("hi");
borrow(&y); // y still usable
```

### 5. Cognitive Apprenticeship (Model-Coach-Fade)
**Phases**:
1. **Model** — Expert demonstrates thinking aloud
2. **Coach** — Learner tries, expert guides
3. **Scaffold** — Learner does with supports
4. **Fade** — Supports removed, learner independent
5. **Reflect** — Compare approaches, generalize

### 6. Productive Failure
**Structure**: Learner attempts unsolvable problem → Expert reveals solution → Deep discussion
**Use for**: Complex concepts where intuition fails
**Research**: Kapur (2008) — failure-first beats instruction-first for transfer

### 7. Contrasting Cases
**Structure**: Present 3-4 varied examples before abstracting
**Use for**: Category formation, pattern recognition
**Example**: Show 4 different iterator implementations before defining `Iterator` trait

### 8. Self-Explanation Prompts
**Insert during worked examples**:
- "Why did we use `?` here instead of `unwrap()`?"
- "What would happen if this returned `None`?"
- "How does this relate to the `From` trait?"

### 9. Spaced Repetition Schedule
**Review intervals**: 10 min → 1 hr → 1 day → 1 week → 1 month
**Implementation**: Tutorial checkpoints double as spaced reviews

### 10. Interleaved Practice
**Mix problem types** instead of blocked practice
**Example**: Instead of 10 `map` exercises, mix `map`, `filter`, `fold`, `collect`

---

## Pattern Selection Guide

| Learning Goal | Best Patterns |
|---------------|---------------|
| Syntax fluency | Worked→Faded, Parson's |
| Mental model building | POE, Contrasting Cases, Analogy |
| Problem-solving | Productive Failure, Cognitive Apprenticeship |
| Transfer to new contexts | Self-Explanation, Interleaved Practice |
| Long-term retention | Spaced Repetition, Retrieval Practice |
| Debugging skill | POE, Minimal Pair Contrast |

---

## Anti-Patterns to Avoid

| Anti-Pattern | Why It Fails | Better Alternative |
|--------------|--------------|-------------------|
| Lecture-first | Passive, low retention | Concrete example first |
| Single example | Brittle understanding | Contrasting cases (3-4) |
| No practice | Illusion of competence | Faded examples + independent |
| Immediate feedback | Dependency, no retrieval | Delayed feedback, hints first |
| Blocked practice | Context-dependent memory | Interleaved practice |
| One modality | Misses learning preferences | Text + diagram + code + analogy |

---

## Applying Patterns in This Skill

### In Codebase Tours
- **Model**: Narrate navigation thinking aloud
- **Contrasting Cases**: Show 2-3 similar modules
- **Self-Explanation**: "Why is this module separate?"

### In Concept Explanations
- **Worked→Faded**: Minimal example → partial → exercise
- **Analogy**: Always include mental model diagram
- **POE**: Predict output before running

### In Tutorials
- **Cognitive Apprenticeship**: Step-by-step with fading hints
- **Spaced Repetition**: Checkpoints revisit earlier concepts
- **Interleaved**: Challenges mix multiple concepts

### In Learning Paths
- **Productive Failure**: Capstone starts with design challenge
- **Retrieval Practice**: Weekly review questions
- **Reflection**: Milestone retrospectives

---

## Measuring Pattern Effectiveness

### For Each Tutorial/Concept
- **Completion rate**: % finishing all steps
- **Checkpoint accuracy**: % correct on first try
- **Time per step**: Outliers indicate confusion
- **Retention quiz**: 1 week later, 3 questions

### A/B Test Patterns
```
Group A: Worked example → Practice
Group B: Problem-first (Productive Failure) → Worked example
Measure: Transfer task performance
```

---

## References

- Chi, M. T. H. (2009). Active-Constructive-Interactive framework.
- Kapur, M. (2008). Productive failure. *Cognition and Instruction*.
- Rohrer, D. (2012). Interleaving helps students distinguish among similar concepts.
- Sweller, J. (1988). Cognitive load theory.
- VanLehn, K. (2006). The behavior of tutoring systems.