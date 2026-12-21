# Implementation tasks

## 1. Managed home and migration

- [ ] Centralize managed home resolution in `.agenthome/<native-agent>/` and
  update locking, launch environments, defaults, hooks, command rules,
  Marketplace and plugin state to use it.
- [ ] Add legacy-home detection, ownership checks and a recoverable migration
  under both relevant locks. Preserve permissions, secrets, native data and
  ownership records. Verify or repair native paths after moving.
- [ ] Handle occupied destinations, tracked content, unexpected links,
  interrupted moves and unavailable native tools without merging or losing
  data. Block start while migration remains unresolved.
- [ ] Reconcile AgentEnv-owned Git exclusions for the configuration checkout.
  Preserve user exclusions and native `.agents/skills` and Marketplace
  metadata. Keep legacy homes narrowly excluded if retained. Report older
  broad exclusions without ownership evidence for review.
- [ ] Include the new location in path validation, workspace relocation
  safeguards, archives, cleanup and diagnostics. Review all hard-coded
  `.agents/` references individually.

## 2. Plugin and Marketplace reconciliation

- [ ] Replace the ordered-prefix check with per-agent reconciliation by full
  selector. Read existing plugin markers and inspect native installed state
  in the isolated home, including Claude scope.
- [ ] Implement native installation, removal, missing-install repair and
  constraint changes. Preserve plugin data on uninstall where supported,
  avoid dependency pruning and verify native results.
- [ ] Preserve unowned installations. Report ownership or version conflicts
  before destructive operations. Record incompatible installed versions so
  later operations can recover or remove them.
- [ ] Persist per-operation progress and recoverable intent. Handle partial
  native failures, interrupted state writes, retries and stale records.
- [ ] Order removals before Marketplace retirement or replacement and
  installations after registration. Reconcile only owned Marketplace
  registrations needed for this flow, and protect unrelated plugins from
  native Marketplace removal side effects.
- [ ] Reconcile owned plugins for disabled agents. Report pending cleanup
  when the required native CLI is unavailable.
- [ ] Integrate change reporting with Apply, dry-run and Doctor. Ensure
  read-only checks never install, uninstall, migrate or write state.

## 3. Contracts and examples

- [ ] Apply the OpenSpec deltas and update AgentEnv README and migration
  guidance, including archive and Git exclusion behavior.
- [ ] Update `framework/docs/PROJECT-CONFIGURATION.md`,
  `framework/docs/SPECIFICATION.md` and affected framework descriptions with
  the new home paths and plugin lifecycle.
- [ ] Review `dummy-project-config`, `dummy-marketplace` and
  `dummy-project-repo`. Update affected descriptions, fixtures and examples
  without moving native repository configuration or standalone skills.

## 4. Verification

- [ ] Test Codex and Claude independently and together across single and dual
  repositories, including starts from project paths.
- [ ] Test add, remove, reorder, disable agent, missing native plugin,
  changed constraints, incompatible versions, unmanaged plugins and repeated
  Apply with fake native CLIs in temporary homes.
- [ ] Test simultaneous plugin and Marketplace removal, source changes,
  native removal side effects, missing CLI, malformed native output,
  interrupted operations and failed state writes.
- [ ] Test legacy migration, native path references, preserved settings and
  credentials, conflicting homes, locks, symlinks, tracked files, Git
  exclusions and recovery on supported platforms.
- [ ] Verify dry-run and Doctor leave files and native state unchanged.
  Verify start refuses unresolved migrations and stale managed registrations.
- [ ] Run OpenSpec validation where available, then
  `cargo fmt --all -- --check`,
  `cargo clippy --all-targets --locked -- -D warnings` and
  `cargo test --locked` from the AgentEnv repository.
