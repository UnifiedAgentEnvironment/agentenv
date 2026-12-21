# Implementation tasks

## 1. Resolve project selections

- [x] 1.1 Share effective hook resolution with the Codex change. Include forced and selected optional hooks, agent filters and scope.
- [x] 1.2 Show effective selections in project configuration without adding a separate Claude approval step.
- [x] 1.3 Test legacy selections, forced profiles, changed definitions, filtering and scope isolation.

## 2. Generate Claude settings

- [x] 2.1 Render enabled Claude hooks with native event groups and the existing scoped wrapper.
- [x] 2.2 Merge into the target's .claude/settings.json and the managed Claude home's settings.json after native defaults.
- [x] 2.3 Track only owned entries, preserve unrelated settings, and detect conflicting edits and malformed JSON.
- [x] 2.4 Integrate removal, safe writes, dry-run and doctor. Test repeated apply and start without duplicate hooks.

## 3. Managed Claude start

- [x] 3.1 Verify the managed home contains the enabled hooks before launching with the existing isolated settings sources.
- [x] 3.2 Report detectable disabling settings and unsupported mappings. Preserve native workspace trust and managed policy.
- [x] 3.3 Test launch arguments with a fake Claude executable and native validation where available. Cover disabled agents and conflicting settings.
- [x] 3.4 Document native trust, headless behavior and the common cross-harness contract. Run formatting, Clippy, tests and Windows-target checks.
- [x] 3.5 Compare Claude and Codex output for the same selections, checking equivalent event, matcher, command, scope and ordering wherever both support them.
