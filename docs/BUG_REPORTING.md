# Bug reporting standard

Write bug reports so another person can reproduce the issue without guessing.
Use the repository's [bug report template](../.github/ISSUE_TEMPLATE/bug_report.md).

## Required information

- **Summary and impact:** who is affected and what work is blocked or at risk.
- **Environment:** app version/build, operating system and architecture, relevant
  provider/model or external service versions, and non-secret configuration.
- **Reproduction:** numbered, minimal steps and the frequency observed.
- **Expected vs actual:** describe the behavior and include exact, relevant
  output or error text.
- **Evidence:** logs, screenshots, file sizes/timestamps, or API responses that
  distinguish observation from inference.
- **Data integrity:** state whether data was lost, retained, encrypted, or
  recoverable; include a workaround if one exists.
- **Acceptance criteria:** observable conditions that demonstrate the fix.

## Quality and privacy

- Label statements as **Observed**, **Confirmed**, or **Suspected** when their
  certainty differs. Do not present a plausible cause as proven.
- Include only evidence needed to reproduce the issue. Redact API keys, tokens,
  credentials, private URLs/IPs, personal data, and unrelated conversation
  contents.
- For configuration issues, include the smallest relevant sanitized excerpt,
  not an entire user config file.
- For crashes or inconsistent UI state, state whether restarting changes the
  result and whether the source data remains intact.
- Keep follow-up findings and workarounds in the same report so the final fix
  can be checked against the original reproduction.
