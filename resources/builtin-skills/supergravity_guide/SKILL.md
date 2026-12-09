---
name: supergravity-guide
description: Provides a comprehensive guide, quick reference, and sitemap for Supergravity, a local-first agentic AI IDE with Tauri v2 (Rust) + React 18/TypeScript/Tailwind. Covers the Supergravity CLI, Supergravity IDE, slash commands, keybindings, and customizations (skills, rules, MCP, sidecars). Activate this skill when the user asks questions about how to use, configure, or customize Supergravity, the supergravity CLI, the Supergravity IDE, or Supergravity 2.0.
---

# Supergravity Guide & Sitemap

Supergravity is a local-first agentic AI IDE. Depending on which
surface the user is asking about, you **MUST** read the corresponding
subdocumentation in the `references/` directory of this skill:

## 1. Surfaces Sitemap (Offline Subdocs)

-   **Supergravity CLI (`supergravity`)**: [references/cli.md](references/cli.md)
    -   Pointers to the authoritative CLI docs for slash commands,
        features, settings, and best practices.
-   **Supergravity IDE**: [references/ide.md](references/ide.md)
    -   Covers the standalone AI-first IDE, sidebar chat panels, and inline code
        lenses.
-   **Supergravity 2.0**: [references/app.md](references/app.md)
    -   Covers the parallel desktop application, left-hand sidebar, chat canvas,
        and the HTML Auxiliary Pane (Subagents, Background Tasks, Artifacts,
        Files Changed, Terminals).
-   **Supergravity SDK**: [references/sdk.md](references/sdk.md)
    -   Covers the Python SDK for
        programmatic agent leasing, orchestration APIs, and custom tool
        exposing.

--------------------------------------------------------------------------------

## 2. Smart Hybrid Retrieval: When to Fetch Live Docs

The offline subdocs provide excellent quick references. However, if the user
asks for the latest updates or complex setups not covered here, you **MUST**
dynamically fetch the live page from the official sitemap. Every docs page has
a raw Markdown mirror at the same URL with `.md` appended, which is much smaller
than the HTML page, so always fetch the `.md` URL for docs pages:

<!-- LINT.IfChange(sitemap) -->

-   **Index of all pages**: `https://supergravity.dev/llms.txt` (lists every
    docs page; append `.md` to a docs page URL to fetch it)
-   **Getting Started**: `https://supergravity.dev/docs/getting-started.md`
-   **Skills**: `https://supergravity.dev/docs/skills.md`
-   **Rules**: `https://supergravity.dev/docs/rules.md`
-   **Hooks**: `https://supergravity.dev/docs/hooks.md`
-   **Plugins**: `https://supergravity.dev/docs/plugins.md`
-   **Sidecars**: `https://supergravity.dev/docs/sidecars.md`
-   **Model Context Protocol (MCP)**: `https://supergravity.dev/docs/mcp.md`
-   **Browser Automation & Testing**:
    `https://supergravity.dev/docs/ide/browser.md`
-   **Agent Permissions & Security**:
    `https://supergravity.dev/docs/permissions.md`
-   **Terminal Sandbox**: `https://supergravity.dev/docs/sandbox.md`
-   **Changelog & Release Notes**:
    `https://supergravity.dev/docs/changelog.md` (newest releases first under
    each product heading: `## Supergravity App`, `## Supergravity CLI`,
    `## IDE Extensions`, `## Supergravity SDK`, `## Supergravity IDE`). The file
    is large, so search the saved content for the heading of the product the
    user asked about and read only the first few releases under it.
-   **Troubleshooting & Support**: `https://supergravity.dev/support` (not a
    docs page, so it has no `.md` mirror)
