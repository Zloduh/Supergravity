---
name: browser-debugging
description: >-
  Diagnose browser accessibility, cookie and authentication, page performance,
  and JavaScript memory issues with Chrome DevTools MCP. Use for browser QA,
  LCP investigations, session/cookie behavior, and memory growth.
---

# Browser Debugging

Use the shared browser workflow below, then load only the reference for the
reported symptom:

- Accessibility and semantics: [references/accessibility.md](references/accessibility.md)
- Cookies, authentication, and session state: [references/cookies.md](references/cookies.md)
- Largest Contentful Paint: [references/lcp.md](references/lcp.md)
- Browser or Node.js memory growth: [references/memory-leaks.md](references/memory-leaks.md)

The references contain focused checklists and scripts:

- [Accessibility snippets](references/a11y-snippets.md)
- [LCP breakdown](references/lcp-breakdown.md), [optimization strategies](references/optimization-strategies.md), [element sizing](references/elements-and-size.md), and [LCP snippets](references/lcp-snippets.md)
- [Common memory leaks](references/common-leaks.md)

## Shared workflow

1. Connect to the user's target page and identify its `pageId`; do not assume a
   page or session.
2. Record a baseline using the relevant DevTools evidence before changing the
   page or code.
3. Inspect the smallest relevant evidence: accessibility snapshot, network
   request/response, performance trace, or heap comparison.
4. Separate observations from hypotheses. Do not equate a proxy measurement
   with the user-visible result.
5. After a fix, repeat the same measurement and compare results.
6. Close isolated browser contexts and loaded heap snapshots when finished.

Do not use this skill for MCP server connection failures; use the standalone
`troubleshooting` skill for those.
