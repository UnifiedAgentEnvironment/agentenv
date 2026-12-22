# Implementation tasks

## 1. Managed homes

- [x] Centralize managed home resolution in `.agenthome/<native-agent>/` and
  update locking, launch environments, defaults, hooks, command rules,
  Marketplace and plugin state to use it.
- [x] Keep previous homes untouched. Create fresh homes at the new location
  without migration or compatibility handling.
- [x] Reject tracked content and unsafe paths in the new managed home.
- [x] Reconcile AgentEnv-owned Git exclusions for the configuration checkout.
  Preserve user exclusions and native `.agents/skills` and Marketplace metadata.
- [x] Include the new location in path validation, workspace relocation
  safeguards, archives, cleanup and diagnostics. Review all hard-coded
  `.agents/` references individually.

## 2. Plugin and Marketplace reconciliation

- [x] Replace the ordered-prefix check with per-agent reconciliation by full
  selector. Read existing plugin markers and inspect native installed state
  in the isolated home, including Claude scope.
- [x] Implement native installation, removal, missing-install repair and
  constraint changes. Preserve plugin data on uninstall where supported,
  avoid dependency pruning and verify native results.
- [x] Preserve unowned installations. Report ownership or version conflicts
  before destructive operations. Record incompatible installed versions so
  later operations can recover or remove them.
- [x] Persist per-operation progress and recoverable intent. Handle partial
  native failures, interrupted state writes, retries and stale records.
- [x] Order removals before Marketplace retirement or replacement and
  installations after registration. Reconcile only owned Marketplace
  registrations needed for this flow, and protect unrelated plugins from
  native Marketplace removal side effects.
- [x] Reconcile owned plugins for disabled agents. Report pending cleanup
  when the required native CLI is unavailable.
- [x] Integrate change reporting with Apply, dry-run and Doctor. Ensure
  read-only checks never install, uninstall or write state.

## 3. Contracts and examples

- [x] Apply the OpenSpec deltas and update AgentEnv README and release notes,
  including the breaking home location change and Git exclusion behavior.
- [x] Update `framework/docs/PROJECT-CONFIGURATION.md`,
  `framework/docs/SPECIFICATION.md` and affected framework descriptions with
  the new home paths and plugin lifecycle.
- [x] Review `dummy-project-config`, `dummy-marketplace` and
  `dummy-project-repo`. Update affected descriptions, fixtures and examples
  without moving native repository configuration or standalone skills.

## 4. Verification

- [x] Test Codex and Claude independently and together across single and dual
  repositories, including starts from project paths.
- [x] Test add, remove, reorder, disable agent, missing native plugin,
  changed constraints, incompatible versions, unmanaged plugins and repeated
  Apply with fake native CLIs in temporary homes.
- [x] Test simultaneous plugin and Marketplace removal, source changes,
  native removal side effects, missing CLI, malformed native output,
  interrupted operations and failed state writes.
- [x] Verify managed home and plugin behavior at runtime on Linux and Windows.
  macOS runtime tests cover locks, symlinks, tracked files, Git exclusions
  and preservation of old homes. Windows GNU targets pass
  `cargo check --all-targets`.
- [x] Verify dry-run and Doctor leave files and native state unchanged.
  Verify start refuses stale managed registrations.
- [x] Check OpenSpec requirement and scenario structure, then
  `cargo fmt --all -- --check`,
  `cargo clippy --all-targets --locked -- -D warnings` and
  `cargo test --locked` from the AgentEnv repository.


The OpenSpec CLI was unavailable locally. The changed requirements were
checked against the live specifications. An isolated macOS smoke test used
both native CLIs for installation, repeated Apply, removal and Doctor.

The [development run](https://github.com/UnifiedAgentEnvironment/agentenv/actions/runs/50921458991)
passed Linux and Windows validation. The plugin reconciliation integration
tests use Unix shell fixtures and are skipped on Windows. Windows runtime
verification was reviewed and accepted for archival on 2026-12-22.
