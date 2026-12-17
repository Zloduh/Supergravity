# Dynamic Skill and MCP Tool Activation for LLM Agents

**A Vendor-Neutral Architecture, Ruleset, and Implementation Guide for Progressive Context Disclosure, On-Demand Capability Discovery, and Bounded Context Eviction**

---

## Abstract

Modern LLM agent runtimes expose two rapidly growing capability catalogs: **procedural skills** (markdown playbooks, domain checklists, and workflow specifications) and **external tool servers** (such as Model Context Protocol, or MCP, integrations spanning issue trackers, browsers, databases, cloud APIs, and internal services). The naive integration pattern — eagerly injecting every installed skill description into the system prompt and attaching every connected MCP tool's full JSON schema to every inference call — breaks down quickly as catalogs scale. Prompt overhead grows linearly with catalog size, tool-selection accuracy degrades under distractor interference, loaded skill bodies accumulate across multi-turn conversations, and prompt-cache efficiency collapses when tool sets churn unpredictably.

This paper synthesizes empirical findings from 2024–2026 agent-systems research (*RAG-MCP*, *ScaleMCP*, *MCP-Zero*, *Progressive Disclosure of Agent Skills*, *The Complexity Trap*, and *SWE-agent*) into a single, language-agnostic engineering specification. The design unifies skills and MCP tools under one three-stage lifecycle — **Tiered Discovery → Request-Matched & Agent-Initiated Activation → Bounded Non-Destructive Eviction** — powered by a deterministic, zero-dependency local retrieval layer (identifier-aware field-weighted BM25). It requires no external vector database, adds zero latency on small setups via pass-through thresholds, preserves prompt KV-cache prefix stability via deterministic ordering, and keeps per-turn context overhead flat even across hundreds of skills and MCP tools.

---

## 1. The Context Bloat Problem

Every LLM inference call inside an agent loop pays for three distinct sources of capability context:

1. **Skill discovery metadata** in the system prompt (name, path/handle, and description for every installed skill).
2. **Activated skill bodies** inside the message history (multi-kilobyte instruction files read into tool results that remain in context for every subsequent turn).
3. **External tool JSON schemas** in the `tools` parameter (tool name, description, nested JSON Schema `properties`, enums, and parameter descriptions for every connected MCP server).

A single MCP tool schema typically consumes **150–450 tokens**. Connecting four or five everyday enterprise servers (for example, Jira/Confluence, GitHub, Postgres, Slack, and Browser automation) routinely registers **80–250 tools**, injecting **20,000–70,000 tokens** on Turn 1 before the user asks a single question. Similarly, installing 50 domain skills adds ~3,000–6,000 tokens of metadata up front, and reading just four detailed `SKILL.md` files over a long session leaves **12,000–25,000 stale instruction tokens** sitting in the conversation transcript long after the agent moved on to a different subtask.

The cost is not only financial or latency-related:

- **Selection accuracy collapses under distractors.** Empirical benchmarks (*RAG-MCP*, 2025) show that presenting large unfiltered MCP tool lists causes frontier models to pick the wrong tool or hallucinate parameters; filtering the candidate set to the top relevant tools raised selection accuracy more than 3× (from **13.62%** to **43.13%**) while cutting prompt tokens by over **50%**.
- **Stale loaded instructions pollute later reasoning.** When an agent finishes a Kubernetes debugging task and pivots to a SQL migration, keeping 4,000 tokens of Kubernetes workflow rules verbatim in the active prompt competes with the new task's instructions and accelerates context compaction.
- **Uncontrolled dynamic changes break prompt KV-cache prefixes.** Naively reordering attached tool schemas on every turn invalidates provider prompt caching, eliminating much of the savings from sending fewer tokens.

An effective runtime must therefore solve **three coupled problems at once**: (a) keep initial prompt size small without hiding capabilities, (b) let the agent recover cleanly whenever an initial match misses a needed capability, and (c) evict stale capabilities automatically without corrupting persisted transcripts or thrashing the prompt prefix.

---

## 2. Research Foundations (2024–2026)

The architecture specified in this document directly reflects seven consistent empirical findings across recent agent literature:

| Paper / Source | Core Finding | Architectural Rule Adopted |
| --- | --- | --- |
| **RAG-MCP** (Gan & Sun, May 2025) | Retrieving only task-relevant MCP tool schemas cuts prompt tokens >50% and raises selection accuracy 3× compared to full-catalog injection. | Request-matched top-K MCP schema attachment when catalogs exceed a small threshold. |
| **ScaleMCP** (Lumer et al., May 2025) | Indexing tools by weighted fields — name, server, parameter names, and description (*Tool Document Weighted Average*, TDWA) — and dynamically attaching tools across multi-turn sessions scales to 5,000+ servers. | Field-weighted indexing across tool name, server ID, schema parameter keys, and description; mid-loop tool-list refresh. |
| **MCP-Zero** (Fei, Zheng, Feng, Jun 2025) | Letting the agent actively request missing capabilities on demand across 308 servers / 2,797 tools (~240k raw tokens) achieves ~98% token reduction without forcing a heavy external router on every turn. | Always-available `search_skills` and `search_mcp_tools` discovery tools for agent-initiated capability recovery. |
| **Progressive Disclosure of Agent Skills** (Workday AI Research, Sep 2026, arXiv:2609.35692) & **ACL 2026** (*Is Progressive Disclosure All You Need for Long-Context Agents?*) | Flat one-level progressive disclosure (metadata catalog → full body on demand) is decisive at scale, whereas deeply nested multi-hop routing hierarchies hurt accuracy; LLM-based routers add unacceptable per-turn latency. | Flat 1-level skill discovery + sub-millisecond deterministic local retrieval (no LLM router on the hot path). |
| **Agent Skills for Large Language Models** (Xu & Yan, 2026) | Formalizes a three-stage skill lifecycle: **Discovery → Activation → Execution/Eviction**, noting that most production runtimes forget Stage 3 (eviction). | Explicit eviction rules for both activated MCP schemas (LRU cap) and loaded skill bodies (sliding window). |
| **The Complexity Trap** (Lindenbauer et al., NeurIPS DL4C 2025) & **SWE-agent** (Yang et al., NeurIPS 2024) | Raw tool observations account for ~84% of agent context; simple sliding-window observation masking (keeping the most recent `M` frames verbatim and stubbing older ones) halves cost and matches or outperforms LLM-based summarization. | Non-destructive in-flight observation masking for older loaded skill bodies (`K = 2` verbatim window) while preserving full persisted transcripts on disk. |
| **Thoughtworks Technology Radar** (Apr 2026) | Elevates *Progressive Context Disclosure* to **Adopt** for production agentic engineering systems. | Standardize progressive disclosure across both procedural skills and external tools rather than treating them as separate ad-hoc mechanisms. |

---

## 3. Unified Three-Stage Architecture

Rather than inventing separate ad-hoc hacks for skills and external tools, treat both as **loadable capability units** governed by the same three-stage lifecycle:

```mermaid
flowchart LR
    U["User Prompt / Steering Update"] --> R["Local Field-Weighted BM25 Retriever (<1ms)"]
    R -->|"N <= Threshold"| P["Small-Catalog Pass-Through (All Capabilities)"]
    R -->|"N > Threshold"| S1["Stage 1: Tiered Discovery"]

    S1 --> SK1["Skills: Top-K Metadata + 1-Line Pointer"]
    S1 --> MCP1["MCP: Top-K Matched + Hot LRU Schemas (Sorted)"]

    SK1 -->|"Need Body"| SK2["Stage 2a: read_file(SKILL.md)"]
    SK1 -->|"Missed Capability"| SKS["Stage 2b: search_skills(Query)"]
    SKS --> SK2

    MCP1 -->|"Need More Tools"| MCPS["Stage 2c: search_mcp_tools(Query, Server)"]
    MCPS -->|"Refresh Active Set Mid-Loop"| MCP1

    SK2 --> EV1["Stage 3a: Sliding-Window Eviction (Keep Last 2 SKILL.md Verbatim)"]
    MCP1 --> EV2["Stage 3b: Per-Conversation LRU Cap (Max 15 Active Schemas)"]
```

### Side-by-Side Comparison

| Lifecycle Stage | Procedural Skills (`SKILL.md`) | External MCP Tools (`mcp__<server>__<tool>`) |
| --- | --- | --- |
| **Small-catalog pass-through** | If `total_skills <= 8`, list every skill directly in `<skills>`. | If `total_mcp_tools <= 12`, attach every tool schema directly. |
| **Stage 1: Passive request matching** | If `total_skills > 8`, inject top `6` BM25-matched skill entries + 1-line discovery pointer (`"N more skills installed — call search_skills"`). | If `total_mcp_tools > 12`, attach top `10` BM25-matched schemas merged with active LRU slots (hard cap `15`), deterministically sorted. |
| **Stage 2: Agent-initiated activation** | Model calls `search_skills(Query, Limit)` → receives paths & scores → calls `read_file` on the chosen `SKILL.md`. | Model calls `search_mcp_tools(Query, Server?, Limit)` → runtime inserts matches at front of conversation LRU and refreshes `tools` before the very next LLM call. |
| **Stage 3: Bounded eviction** | In-flight prompt builder keeps only the **2 most recently read** `SKILL.md` outputs verbatim; older skill reads (`> 400` chars) become a 1-line stub. Disk transcript is untouched. | Conversation-scoped LRU list capped at **15** MCP tool keys; invoking or discovering a tool promotes it to front, evicting least-recently-used schemas automatically. |

---

## 4. Exact Rules and Reference Algorithms

The rules below are self-contained and can be implemented in any language (Rust, TypeScript, Python, Go) in ~300–500 lines of code with zero external ML dependencies.

### Rule 1: Small-Catalog Pass-Through Thresholds

Do not penalize users who only have a few skills or one small MCP server.

- `SKILL_FULL_LIST_THRESHOLD = 8`
- `MCP_FULL_LIST_THRESHOLD = 12`

When a catalog is at or below its threshold (or when no user query exists yet, such as system-prompt inspection before Turn 1), inject the entire catalog without filtering and omit discovery pointers. Once a catalog crosses the threshold, dynamic matching engages automatically with zero configuration required from the user.

### Rule 2: Identifier-Aware Tokenization

Standard whitespace tokenization fails badly on software-engineering queries because tool and skill identifiers use `camelCase`, `snake_case`, `kebab-case`, double underscores (`mcp__atlassian__jira_search`), and slashes.

**Tokenization algorithm:**

```text
function tokenize(text):
    tokens = []
    buf = ""
    prev_is_lower_or_digit = false

    for ch in text:
        if is_ascii_alphanumeric(ch):
            // Split camelCase boundaries: getIssue -> "get", "issue"
            if prev_is_lower_or_digit and is_ascii_uppercase(ch) and buf is not empty:
                flush(buf, tokens)
            prev_is_lower_or_digit = is_ascii_lowercase(ch) or is_ascii_digit(ch)
            buf.append(ch)
        else:
            flush(buf, tokens)
            prev_is_lower_or_digit = false

    flush(buf, tokens)
    return tokens

function flush(buf, tokens):
    if len(buf) >= 2:
        term = lowercase(buf)
        if term not in STOP_WORDS:
            tokens.append(term)
    buf.clear()
```

Keep the stop-word list minimal (~45 high-frequency English function words: `a, an, and, are, as, at, be, by, can, do, for, from, has, have, how, if, in, into, is, it, its, me, my, no, not, of, on, or, our, so, that, the, their, them, then, there, these, this, to, up, us, use, using, was, we, what, when, where, which, who, will, with, you, your`). Never strip short technical tokens like `db`, `ui`, `pr`, `k8`, `ip`, or `s3` — enforcing `len >= 2` retains all of them.

### Rule 3: Local Field-Weighted Okapi BM25 (TDWA Approximation)

Why start with local BM25 instead of dense vector embeddings?

1. **Latency & reliability:** Ranking 500–2,000 short capability documents in memory takes **< 1 ms**, works completely offline, and cannot fail due to missing API keys or embedding-service downtime.
2. **Exact technical recall:** Software queries rely heavily on exact identifiers (`jira_transition_issue`, `k9s`, `pr_number`, `OSC 133`, `terraform`). Lexical BM25 excels at exact identifier matching where generic dense embeddings frequently blur sibling tools together.
3. **Zero sync drift:** Because indexing happens directly over the live in-memory skill/MCP registry on demand, newly added skills or reconnected MCP servers are searchable immediately with no background re-indexing pipeline.

*(Dense or hybrid semantic+BM25 retrieval can be layered on later only if a deployment crosses thousands of loosely worded natural-language tools; for 10–1,000 capabilities, field-weighted BM25 + prefix stemming covers the vast majority of recall while remaining deterministic.)*

**Document representation:**

Each retrievable item is projected into three weighted fields (mirroring ScaleMCP's *Tool Document Weighted Average*):

| Item Type | `title` (weight `3.0`) | `tags` (weight `2.0`) | `body` (weight `1.0`) |
| --- | --- | --- | --- |
| **Skill** | Skill `name` | Canonical skill ID / directory path | Skill `description` |
| **MCP Tool** | Tool `name` | `server_id`, qualified `mcp__<server>__<tool>`, and sorted top-level `input_schema.properties` parameter names | Tool `description` |

Indexing top-level JSON Schema parameter names inside `tags` (`2.0×`) is a high-leverage detail: when a user mentions `jql`, `pr_number`, `issue_key`, or `namespace`, the matching tool surfaces even if that parameter name never appeared in its prose description.

**Scoring formula:**

Given query tokens $Q$ (deduplicated) and corpus size $N$:

1. For each document $d$, compute weighted term frequencies:
   $$tf_w(t, d) = 3.0 \cdot c_{\text{title}}(t, d) + 2.0 \cdot c_{\text{tags}}(t, d) + 1.0 \cdot c_{\text{body}}(t, d)$$
   and weighted document length $|d|_w = \sum_t tf_w(t, d)$, with corpus average $\text{avgdl}$.
2. Compute document frequency $df(t)$ across all documents (treating a term as present if $tf_w(t, d) > 0$) and smooth IDF:
   $$\text{IDF}(t) = \ln\left(1 + \frac{N - df(t) + 0.5}{df(t) + 0.5}\right)$$
3. Standard Okapi BM25 term contribution ($k_1 = 1.2$, $b = 0.75$):
   $$\text{BM25}(t, d) = \text{IDF}(t) \cdot \frac{tf_w(t, d) \cdot (k_1 + 1)}{tf_w(t, d) + k_1 \cdot \left(1 - b + b \cdot \frac{|d|_w}{\text{avgdl}}\right)}$$
4. **4-character prefix stem fallback (`0.55×`):** If an exact query token $q$ is absent from $d$, look for the strongest term $u \in d$ where $\min(|q|, |u|) \ge 4$ and ($u$ starts with $q$ or $q$ starts with $u$) — e.g., `deploy` ↔ `deployment`, `ticket` ↔ `tickets`, `profil` ↔ `profiling` — and add $0.55 \cdot \text{BM25}(u, d)$ using a fallback IDF of $\ln(1 + N)$.
5. **Exact normalized identifier & single-server tag boost:** Normalize alphanumeric-only lowercase strings (`normalize(s)`). If `normalize(title)` appears as a substring of `normalize(query)`, add `+5.0`. If `normalize(tags)` matches as a substring, add `+2.5`; otherwise, if any distinct `>= 4`-character tag token (such as a server name like `chrome` or `devtools` in a single-server catalog where corpus-wide IDF approaches `0`) appears in `query`, add `+2.0`.
6. **Passive vs. explicit precision gating:** Explicit agent searches (`search_skills`, `search_mcp_tools`) keep high recall (`score > 0.0`). Passive Turn-1 auto-attachment strips high-frequency conversational and CRUD words (`get`, `list`, `show`, `read`, `check`, `measure`, `size`, `message`, `prompt`, `section`, etc.) from the user query before ranking and requires a minimum confidence floor (`PASSIVE_MIN_SCORE = 1.2`). This prevents unrelated prompts (e.g., *"list the sections of your prompt"*) from falsely pulling in browser or issue-tracker tools that happen to contain `list`, `get`, or `message`.
7. Return up to `top_k` documents passing the threshold, sorted descending by score with deterministic tie-breaking by document index.

### Rule 4: Tiered Skill Discovery & Context Hints

When `total_skills > SKILL_FULL_LIST_THRESHOLD` (`8`) and a user query is present:

1. **Derive the active query** from the most recent genuine `user` message (skipping internal system nudges or synthetic retry prompts).
2. **Append lightweight runtime context hints** when applicable — for example, if the conversation currently owns an active interactive terminal session, append `"terminal tui"` to the query text so terminal-operation skills remain discoverable even if the user simply writes `"move up and inspect line 12"`.
3. **Rank with `top_k = 6` (`SKILL_PROMPT_TOP_K`)**:
   - **If `matches > 0`:** Render only the matched skills (`name`, path, one-line description) plus a single footer line:
     `(+H more optional skills installed — call search_skills if you need a domain not listed above.)`
   - **If `matches == 0`:** Render a compact 2-line block:
     `<total> optional specialized skills are installed, but none matched this request. Call search_skills if you need a specialized workflow.`
4. **Never inline full skill bodies during discovery.** Both the system prompt block and `search_skills(Query, Limit)` return only metadata (`name`, `description`, `location`, `score`). The agent explicitly calls `read_file(location)` only when it decides to activate a skill.

### Rule 5: Hybrid MCP Activation, Hot-Slot Reservation, and KV-Cache Stability

Passive query matching alone breaks during multi-step workflows (e.g., the user asks to "check a Jira issue and update the Confluence spec", and the agent discovers Confluence tools mid-turn via `search_mcp_tools`). Conversely, pure LRU retention alone breaks when a user pivots to a brand-new topic after filling the active buffer.

Combine both via **reserved hot slots + deterministic sorting**:

- `MCP_FULL_LIST_THRESHOLD = 12`
- `MCP_PROMPT_TOP_K = 10`
- `GUARANTEED_HOT_LRU_SLOTS = 8`
- `MAX_ACTIVE_MCP_TOOLS = 15`

**Selection algorithm per turn (when `total_mcp_tools > 12`):**

```text
function select_mcp_tools(all_tools, query, active_lru):
    selected = OrderedSet()

    // 1. Guarantee up to 8 most-recent LRU tools so tools just activated by
    //    search_mcp_tools (or used on the prior step) are never crowded out
    //    before the model gets to call them.
    for key in active_lru[0..8]:
        if key in all_tools:
            selected.add(key)

    // 2. Add top-10 query-matched tools up to MAX_ACTIVE_MCP_TOOLS (15),
    //    filtering generic conversational/CRUD terms and enforcing PASSIVE_MIN_SCORE (1.2)
    //    so unrelated prompts do not pull in false-positive schemas, while genuine
    //    domain prompts always surface fresh tools even if LRU is full.
    passive_q = filter_passive_query(query)
    if passive_q is non-empty:
        for (tool, score) in rank_mcp_tools(all_tools, passive_q, server=None, limit=10):
            if score < 1.2:
                continue
            if len(selected) >= 15:
                break
            selected.add(tool.key)

    // 3. Fill any remaining slots (up to 15) from older LRU entries.
    for key in active_lru[8..]:
        if len(selected) >= 15:
            break
        if key in all_tools:
            selected.add(key)

    // 4. Sort deterministically by (server_id, tool_name) for KV-cache stability!
    return sort_by(selected, key = (t.server_id, t.name))
```

**Why Step 4 (deterministic sorting) matters:**
Prompt-caching providers cache the prefix `[system_prompt, tools, older_messages]`. If the active tool set is ordered by recency or floating-point retrieval score, every single tool invocation permutes the `tools` array and busts the prompt cache. Sorting the selected subset deterministically by `(server_id, tool_name)` ensures that as long as the **set** of active tools does not change across iterations, the serialized `tools` payload is **byte-for-byte identical**, preserving KV-cache hits across the entire multi-step execution loop.

**Mid-loop refresh triggers:**
Rebuild `(tool_defs, system_prompt)` immediately — before the next LLM iteration — whenever any of these events occur:

1. The agent calls `search_mcp_tools` (so newly activated tools are callable on the very next turn).
2. A live mid-turn user steering message arrives (so pivoting to a new topic immediately refreshes both matched skills and matched MCP tools).
3. Context compaction completes or a new interactive session/terminal is opened.
4. A new user turn begins.

Also expose a compact server summary in the system prompt whenever dynamic MCP loading is active:
- List enabled servers with their connection status (`connected`, `disconnected`, `error`) and tool counts.
- State `Dynamic MCP tool loading is active: <attached> of <total> connected MCP tools are currently attached (capped at 15). Call search_mcp_tools with keywords or a server ID to discover and activate additional tools on demand.`

This eliminates the classic "the model thinks the server has no tools" failure mode when 0 tools from a server matched Turn 1.

### Rule 6: Dual-Track Automatic Eviction

Without eviction, dynamic activation only delays bloat — over a 30-turn conversation, activated tools and loaded skills accumulate until the context is just as bloated as eager injection.

#### Track A — MCP Tool Schema Eviction (Per-Conversation LRU)

Maintain an in-memory map `active_mcp_tools: Map<conversation_id, Vec<tool_key>>` (most-recently-used at index 0):

- **On `search_mcp_tools`:** Promote all returned tool keys (up to `Limit`, default `8`, max `10`) to the front of the list, deduplicate, and truncate to `MAX_ACTIVE_MCP_TOOLS = 15`.
- **On any `mcp__*` tool call:** Promote that single tool key to index 0 so actively used tools remain hot and never get evicted mid-workflow.
- **On conversation deletion:** Remove the entry to prevent unbounded memory growth.

#### Track B — Loaded Skill Body Eviction (In-Flight Observation Masking)

When the agent reads a `SKILL.md` file via `read_file`, the full markdown body (often 2,000–8,000 characters) lands in a `tool` message inside the conversation history.

At **prompt-assembly time** (never mutating the persisted transcript on disk):

1. Build a map `tool_call_id → Path` from prior `assistant` messages' `read_file` tool calls.
2. Identify `tool` messages belonging to `read_file` whose target filename is `SKILL.md` (case-insensitive). *(Fall back to YAML frontmatter detection containing both `name:` and `description:` ONLY when no path metadata exists, so reading ordinary project markdown files with frontmatter — like blog posts or docs — is never falsely evicted.)*
3. Walk the conversation in reverse and keep the **`SKILL_OBSERVATION_WINDOW = 2`** most recently loaded `SKILL.md` tool outputs verbatim.
4. Replace any older `SKILL.md` tool output longer than `SKILL_OBSERVATION_MASK_MIN_CHARS = 400` with a single-line stub:
   ```text
   [older skill body evicted from active context: skill=<name>, <N> chars omitted — re-read SKILL.md if still needed]
   ```

Because the persisted conversation history is untouched, UI audit logs remain 100% faithful, and if the agent later needs an evicted skill again, it can simply call `read_file` on the path again (making it the newest read in the `K = 2` window).

### Rule 7: Contextual Gating of Heavy Built-In Tool Packs

Empirical prompt audits reveal that once external MCP schemas and skill catalogs are dynamically bounded, **built-in specialized tool clusters** (such as 10–15 interactive terminal/TUI control tools or multi-agent orchestration/scheduling tools, plus their dedicated system-prompt guidance paragraphs) often become the single largest contributor to base prompt size (50–65% of remaining tokens).

Apply the same progressive disclosure principle to built-in tool clusters:

1. **Keep a thin always-available core** (file read/edit/search, shell execution, web fetch/search, user question, discovery tools, and a single lightweight entry tool such as `open_terminal`).
2. **Defer heavy domain packs + their verbose preamble paragraphs** until at least one activation condition holds:
   - **Live runtime state:** e.g., an interactive terminal session is currently open for the conversation, or active child subagents exist.
   - **Conversation history:** the agent has already invoked a tool from that pack during the conversation.
   - **User intent signal:** the current user prompt contains domain trigger tokens for that pack (e.g., `terminal`, `tui`, `k9s`, `vim`, `screen` for terminal tools; `subagent`, `swarm`, `schedule`, `cron` for orchestration tools).
3. **Refresh mid-loop on entry-tool calls:** Invoking `open_terminal` immediately triggers a `(tools, system_prompt)` rebuild before the next LLM iteration so the full terminal/TUI tool pack and its operational guide are available on the very next step.

### Rule 8: Capability & Permission Gate Preservation

Dynamic discovery must **never** bypass execution-time access controls:

- Always-available discovery tools (`search_skills`, `search_mcp_tools`) should be read-only and safe in main conversations.
- For restricted subagents where `enable_mcp == false`, enforce a runtime dispatch guard rejecting both `mcp__*` and `search_mcp_tools` — do not rely solely on omitting them from the `tools` array, because models can still emit tool calls by memorized name.
- Likewise, if `search_skills` returns a path outside an allowed workspace boundary (when strict file-boundary policies are enabled), file-read boundary checks must still decide whether the skill root is permitted.

---

## 5. Worked Token-Budget Analysis

Assumptions based on typical production measurements:
- Average skill metadata entry: ~55 tokens; average loaded `SKILL.md` body: ~1,200 tokens (5 loaded across a 20-turn session).
- Average MCP tool JSON schema: ~260 tokens.
- Overhead of `search_skills` + `search_mcp_tools` definitions: ~260 tokens total.

| Scenario | Eager Static Injection (Turn 20) | Dynamic Activation + Eviction (Turn 20) | Token Reduction |
| --- | --- | --- | --- |
| **Small setup** (6 skills, 8 MCP tools, 2 skills read) | ~4,810 tokens | ~5,070 tokens *(pass-through active; +260 for discovery tools)* | ~0% *(zero friction)* |
| **Medium setup** (25 skills, 60 MCP tools, 5 skills read) | 1,375 (meta) + 6,000 (bodies) + 15,600 (MCP) = **22,975 tokens** | 380 (top-6 + ptr) + 2,490 (2 live + 3 stubs) + 3,900 (≤15 MCP) + 260 = **7,030 tokens** | **−69.4%** |
| **Enterprise setup** (100 skills, 500 MCP tools, 5 skills read) | 5,500 (meta) + 6,000 (bodies) + 130,000 (MCP) = **141,500 tokens** *(exceeds many 128k context windows)* | 380 (top-6 + ptr) + 2,490 (2 live + 3 stubs) + 3,900 (≤15 MCP) + 260 = **7,030 tokens** | **−95.0%** |

Notice the key scaling property: **with dynamic activation and bounded eviction, steady-state capability overhead converges to a flat constant (~7,000 tokens worst case) regardless of whether 60 or 5,000 tools are connected.**

### 5.1 Empirical Case Study: Iterative Live Measurement

To validate the rules above in practice, a reference desktop agent runtime configured with **23 installed skills**, **37 browser-automation MCP tools** (on a single connected MCP server), and **34 built-in native tools** (including a 15-tool interactive terminal/TUI cluster and a 6-tool orchestration cluster) was measured across three progressive iterations on a neutral non-browser, non-terminal Turn-1 prompt:

| Dimension | Baseline (Static Eager) | Iteration 1 (Dynamic Skills + MCP) | Iteration 2 (Passive Precision + Built-In Packs) |
| --- | --- | --- | --- |
| **MCP schemas attached (neutral turn)** | 37 / 37 *(~35,000+ chars est.)* | 6 / 37 *(~5,600 chars — false positives on generic words `list`/`get`/`size`/`message`)* | **0 / 37 (0 chars)** |
| **Built-in tool schemas attached** | 34 tools *(~19,500 chars)* | 34 tools *(~19,500 chars)* | **13 core tools** *(~7,000 chars est.; 15 terminal/TUI + 6 orchestration tools deferred)* |
| **System prompt body text (excl. JSON schemas)** | ~15,500+ chars *(~3,900+ tok est.)* | ~6,200 chars *(~1,550 tok)* | **5,304 chars (`wc` exact, ~1,325 tok)** |
| **Estimated total Turn-1 base context** | **~70,000+ chars (~17,500+ tok)** | **~31,000 chars (~7,800–8,500 tok)** | **~12,300 chars (~3,000–3,100 tok)** |
| **Reduction vs. static baseline** | — | **~55%** | **~82%** *(~60% smaller than Iteration 1)* |

**Key empirical lessons from the live trace:**

1. **Iteration 1 exposed passive false positives immediately.** Without a passive generic-word filter and confidence floor, a prompt asking *"measure your base prompt and list its sections"* matched 6 browser-automation MCP tools (`list_console_messages`, `list_network_requests`, `get_css_styles`) solely on `list`, `get`, `message`, and `size`, costing ~5,600 chars (~18% of base context).
2. **Once MCP was bounded, built-in tool clusters became 62% of remaining context.** The 15 interactive terminal/TUI schemas (~8–9k chars) plus their dedicated preamble paragraph (~1.5k chars) consumed ~32% of the prompt even when no terminal existed. Gating heavy built-in packs behind runtime state + entry-tool triggers recovered another ~12k chars immediately.
3. **Live activation stayed seamless after tightening.** Following Iteration 2, neutral prompts attached **0 of 37** browser MCP tools, while a subsequent browser-debugging request automatically attached and invoked the browser MCP tools on demand without manual user intervention.

---

## 6. Failure Modes, Edge Cases, and Mitigations

| Failure Mode | How It Happens | Mitigation Built Into This Design |
| --- | --- | --- |
| **Passive false-positive attachment** | Generic user words like `"list"`, `"get"`, `"size"`, or `"message"` match unrelated MCP tools (`list_console_messages`, `get_css_styles`) on non-domain turns. | Strip generic conversational/CRUD terms from passive Turn-1 queries and enforce `PASSIVE_MIN_SCORE = 1.2`, while keeping full recall (`score > 0.0`) on explicit `search_mcp_tools` calls. |
| **Single-server IDF collapse** | When all connected MCP tools belong to one server (e.g., 37 tools under one browser server), `df(server_name) == N`, driving BM25 IDF near zero. | Add an explicit `+2.0` tag-token boost when any `>= 4`-char token from `tags` (including `server_id`) matches the query directly. |
| **Vocabulary mismatch** | User says "check our sprint board" while tool is named `jira_list_issues` with description mentioning "agile issues". | (1) Prefix stemming catches morphological variants; (2) system prompt lists connected server names (`atlassian`, `github`) + `search_mcp_tools` hint so the model immediately searches by server name or synonym. |
| **Hidden-tool hallucination** | Model assumes an unattached tool does not exist, or guesses a tool name without its schema. | Explicit server availability block (`"10 of 84 connected MCP tools attached — call search_mcp_tools"`) teaches the model to search before concluding a capability is absent. |
| **Mid-turn task pivot** | User sends a steering message mid-run switching from terminal debugging to database inspection. | Steering ingestion immediately re-runs skill and MCP matching against the new user message and refreshes `system_prompt` + `tools` before the next inference call. |
| **Active tool thrashing / premature eviction** | Agent activates 8 tools via `search_mcp_tools`, but the original turn prompt matches 10 different tools, crowding out the newly activated ones. | `GUARANTEED_HOT_LRU_SLOTS = 8` reserves front-of-LRU slots before query-matched slots are added, and every `mcp__*` invocation refreshes its LRU position. |
| **KV-cache busting** | Active tool list order changes on every call due to LRU reordering or score jitter. | Final attached MCP tool slice is sorted deterministically by `(server_id, name)`. |
| **False-positive skill eviction** | Evicting any `read_file` result starting with YAML `---` accidentally stubs out a user's Hugo/Jekyll markdown file. | Path-first detection: when `read_file` has a recorded `Path`, only files named `SKILL.md` are eligible for skill eviction. |
| **Over-eviction of active workflow** | Setting `SKILL_OBSERVATION_WINDOW = 1` evicts a primary workflow skill the moment the agent checks a brief helper skill. | Default `K = 2` keeps a primary domain skill plus one auxiliary/reference skill simultaneously active. |

---

## 7. Implementation & Verification Checklist

Any team implementing this specification should verify the following properties with automated tests before shipping:

1. **Tokenizer correctness:** Splits `camelCase`, `snake_case`, `kebab-case`, double-underscore namespaces, and file paths; drops English stop words; retains 2-character technical terms (`pr`, `db`, `ui`).
2. **Weighted BM25 ranking:** Title (`3.0×`) and parameter/tag (`2.0×`) matches outrank incidental body mentions (`1.0×`); 4-char prefix stems match morphological variants; exact identifier matches rank first.
3. **Small-catalog pass-through:** `<= 8` skills and `<= 12` MCP tools pass through 100% unfiltered with no extra discovery friction.
4. **Large-catalog filtering & zero-match fallback:** `> 8` skills with a matching query emit only top-K skills + discovery pointer; `> 8` skills with an unrelated query emit a compact pointer without dumping the catalog.
5. **Hybrid MCP selection + deterministic ordering:** Large MCP catalogs attach top query matches plus up to 8 guaranteed hot LRU slots, never exceed `MAX_ACTIVE_MCP_TOOLS` (`15`), and output tools sorted strictly by `(server_id, name)`.
6. **LRU eviction:** Activating or invoking more than `15` distinct MCP tools evicts the oldest entries while keeping newly activated and recently invoked tools at the front.
7. **Mid-loop refresh:** Calling `search_mcp_tools` or receiving a mid-turn user steering message updates the attached `tools` schema slice before the very next LLM call.
8. **Non-destructive skill eviction:** Reading 3+ `SKILL.md` files keeps only the latest 2 verbatim in the outbound LLM payload, stubs older ones (`> 400` chars) with skill name and omitted char count, leaves persisted conversation history unmodified, and never evicts non-`SKILL.md` files even when they contain YAML frontmatter.
9. **Passive precision & single-server recall:** Neutral prompts containing generic words (`list`, `get`, `size`, `message`, `prompt`) attach `0` schemas from a large single-server MCP catalog, while domain prompts naming the server or capability (`chrome`, `css`, `console`) attach the relevant tools immediately despite low corpus IDF.
10. **Built-in pack gating:** Neutral turns omit deferred terminal/TUI and orchestration schemas + verbose terminal preambles while keeping entry tools (`open_terminal`), and automatically activate the full pack when a session opens, an entry tool is called, or domain triggers appear.
11. **Permission enforcement:** Subagents with MCP disabled are blocked at dispatch time from calling both `mcp__*` and `search_mcp_tools`.

---

## 8. References

1. **Gan, T., & Sun, Q. (2025).** *RAG-MCP: Mitigating Prompt Bloat in LLM Tool Selection via Retrieval-Augmented Generation.* arXiv:2505.03275.
2. **Lumer, E., Basavaraju, P. H., Mason, M., Burke, J., & Subbiah, V. K. (2025).** *ScaleMCP: Dynamic and Auto-Synchronizing Model Context Protocol Tools for LLM Agents.* arXiv:2505.06416.
3. **Fei, X., Zheng, X., & Feng, H. (2025).** *MCP-Zero: Active Tool Discovery for Autonomous LLM Agents.* arXiv:2506.01056.
4. **Workday AI Research (2026).** *Report: Progressive Disclosure of Agent Skills.* arXiv:2609.35692.
5. **ACL 2026.** *Is Progressive Disclosure All You Need for Long-Context Agents?* (Empirical comparison of flat vs. hierarchical progressive context routing).
6. **Xu, Z., & Yan, M. (2026).** *Agent Skills for Large Language Models: Architecture, Acquisition, Security, and the Path Forward.*
7. **Lindenbauer, T., Bogomolov, E., et al. (2025).** *The Complexity Trap: Simple Observation Masking Is as Efficient as LLM Summarization for Agent Context Management.* NeurIPS 2025 Workshop on Deep Learning for Code (DL4C).
8. **Yang, J., Jimenez, C. E., Wettig, A., Lieret, K., Yao, S., Narasimhan, K., & Press, O. (2024).** *SWE-agent: Agent-Computer Interfaces Enable Automated Software Engineering.* NeurIPS 2024.
9. **Thoughtworks (2026).** *Technology Radar Vol. 34 — Progressive Context Disclosure (Adopt).*
