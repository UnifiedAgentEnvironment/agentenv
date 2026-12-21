# AgentEnv development

## Project context

AgentEnv is a Rust CLI and terminal UI for managing agent workspaces. Work from
this repository's root for Cargo commands. The sibling repositories contain
the framework contract and executable examples.

- Current behavior is specified in [OpenSpec](openspec/README.md) and
  [capability specifications](openspec/specs/). Review active changes under
  [openspec/changes](openspec/changes/) when relevant.
- Compare changes with the [framework](../framework/README.md) and its
  [project configuration](../framework/docs/PROJECT-CONFIGURATION.md),
  [Marketplace](../framework/docs/MARKETPLACES.md) and
  [specification](../framework/docs/SPECIFICATION.md) documentation.
- Check the examples in [dummy-project-config](../dummy-project-config/),
  [dummy-marketplace](../dummy-marketplace/) and
  [dummy-project-repo](../dummy-project-repo/) for affected configuration,
  profiles and generated behavior. Update affected examples and documentation
  when the change requires it.
- If implementation and documented contracts disagree, investigate the
  intended behavior and reconcile the specifications, framework and examples.
  For documentation discrepancies, use the implemented behavior as the
  baseline unless the requested change explicitly changes the contract.
  Keep the resulting behavior covered by tests.

## TUI design and shared components

Read the [TUI concepts](design/tui-concepts/) and the
[shared component design](openspec/changes/archive/2026-12-20-standardize-tui-components/design.md).
Use the existing project configuration UI as the reference for navigation,
focus, spacing, shortcuts, colors, scrolling and inline editing. Keep the
navigation tree stable while editing fields. Check both project and Marketplace
screens when changing a shared interaction.

Reuse components in [src/console](src/console/) before adding another
implementation.

- `tree.rs` and `tui.rs` provide navigation, layout, shell, progress and
  scrollbar rendering.
- `tables.rs` and `table_layout.rs` provide tables and content-based column
  widths, with the last column filling available space.
- `field_panel.rs`, `text_input.rs` and `text_editor.rs` provide field
  rendering, single-line input, wrapped commands and multiline editing.
- `selection.rs` provides selection, checkbox and shortcut behavior.
  `command_rule_editor.rs` provides shared command-rule editing.
- `agent_settings.rs` provides shared agent settings UI. Check existing
  callers in `config_screen.rs` and `marketplace_screen.rs` when changing it.

Keep keyboard shortcuts and legends consistent across screens. Test focus,
empty lists, long text and scrolling when changing layout or input.
Prefer extending a shared component over duplicating behavior.

## Rust practices

Follow SOLID principles where they improve clarity. Keep modules focused and
prefer composition and concrete types until an abstraction has a real use.
Follow Rust ownership and borrowing conventions, use `Result` for recoverable
errors and avoid `unwrap` or `expect` on expected failure paths. Prefer
idiomatic iterators, precise types and explicit error context. Consult the local
[rust-skills](.agents/skills/rust-skills/SKILL.md) and
[tui-design](.agents/skills/tui-design/SKILL.md) skills as relevant.

Add focused unit tests near the implementation and integration tests in
`tests/` for CLI and configuration contracts. Consider Windows, macOS and Linux
path handling. Use temporary directories and avoid modifying real user settings
in tests.

## Building and disk usage

Build the development binary with `cargo build --locked`. Run the CLI with
`cargo run --locked -- --help` or use `target/debug/agentenv` on Unix
(`target/debug/agentenv.exe` on Windows). Build a release binary with
`cargo build --release --locked` under `target/release/`.

Debug artifacts can grow substantially. Check disk usage regularly, for example
with `du -sh target/debug` on Unix. After builds and tests have finished,
periodically clean the development artifacts with `cargo clean --profile dev`.
Preview the removal with `cargo clean --profile dev --dry-run` when needed.
This removes cached development builds, so the next build may take longer.
If `CARGO_TARGET_DIR` is set, check the configured target directory first,
especially when it is shared with other projects. Avoid cleaning during active
builds or tests.

## Verification and commits

Before every commit, run the following from the repository root and correct
failures.

```sh
cargo fmt --all -- --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked
```

These are the checks used by [CI validation](.github/actions/validate/action.yml). Where agent
delegation is available and permitted, prefer a smaller model such as GPT-6
Luna for running the checks. The responsible agent must inspect the results and
fix failures. Run the checks directly if delegation or that model is unavailable.
Report any checks that could not run and why.

Use the local [git-commit skill](.agents/skills/git-commit/SKILL.md) for commits.
Review the diff and recent commit messages, stage only related changes, and use
Conventional Commits with a concise imperative summary. Check the resulting
commit and working tree. Preserve unrelated edits and never bypass hooks or
push unless explicitly requested.
