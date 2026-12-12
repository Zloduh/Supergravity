# Built-in skill lifecycle

## Source of truth and install location

The shipped catalog lives in `resources/builtin-skills/`. At startup,
Supergravity reconciles it into `~/.supergravity/builtin/skills/` before
discovering skills. The app-owned directory list is recorded in
`~/.supergravity/builtin/skills-manifest.json`.

The repository is authoritative for skills shipped in that catalog:

- Every shipped skill directory is refreshed from the bundled copy at startup.
- Renamed or removed shipped directories recorded in the manifest are pruned.
- Existing installs without a manifest use the known pre-manifest shipped list
  for the one-time migration.
- Unknown directories inside the built-in root are preserved.

**Do not edit shipped skills in the installed built-in directory.** Changes
there are replaced on the next launch. Put machine-local skills in
`~/.supergravity/skills/`, team/project skills in `.agents/skills/`, or package
plugin skills in the plugin's own `skills/` directory. Those independent roots
are not reconciled or pruned by built-in updates.

`SUPERGRAVITY_OFFLINE_NO_DISCOVER` disables built-in seeding and reconciliation.

## Progressive disclosure and consolidation

Only each skill's frontmatter `name` and `description`, plus its path, are
inserted into the prompt. The body and `references/` files are read only when a
task needs them. Keep descriptions short and routing-focused; put procedures,
examples, and specialized role instructions in linked references.

Keep frontmatter names unique across bundled skills. When consolidating skills,
preserve their operational details in references and explicitly state any
loading rules that separate skills previously enforced.

The current bundle contains 19 skill directories. `find-skills` is discovered
from `~/.agents/skills/` and is not part of the bundled catalog.

## Adding, renaming, or removing a shipped skill

1. Add or edit the source under `resources/builtin-skills/`.
2. Use a valid YAML frontmatter block with a unique `name` and a concise,
   non-empty `description`.
3. Keep supporting material in the skill's `references/` or `docs/` directory
   and link it with a relative path.
4. For a rename or removal, update the legacy managed-directory list in
   `src/skills/mod.rs` when it is needed to migrate installations that predate
   `skills-manifest.json`.
5. Add or update tests proving shipped files refresh, stale managed names are
   pruned, unknown built-in-root directories survive, and user/plugin roots
   remain untouched.
6. Run the frontmatter uniqueness, description-budget, and skill-seeding tests
   before releasing.
