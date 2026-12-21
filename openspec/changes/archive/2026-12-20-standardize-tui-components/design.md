# Analysis and design options

## Scope

The review covers the configuration TUI for project and Marketplace editing, plus the workspace selector and directory browser used by setup. The candidate inventory refers to the source before implementation at commit `d1f79c6`. The original line references describe that baseline.

## Implementation on feature/modularize-tui

| Component | Source and adoption |
| --- | --- |
| Navigation | [Typed tree rows](../../../../src/console/tree.rs) describe expansion, branches and separators. Project paths, project agents and Marketplace profiles share the tree renderer. |
| Tables and scrolling | [Table rendering](../../../../src/console/tables.rs) shares headers, styles, viewport offsets and the neutral scrollbar. Project rules and skills use the same scrolling grid as Marketplace rules and hooks. Profile, plugin, settings and browser lists use the shared scrollbar when content exceeds the viewport. |
| Path selection | [Directory navigation](../../../../src/console/directory_browser.rs) drives Project, Marketplace and setup browsers. Each caller provides its own root and selection behavior. Project and setup continue to allow directory symlinks according to the browser root, while the Marketplace browser lists ordinary directories. |
| Inline fields | [Field panels](../../../../src/console/field_panel.rs) and [single-line input](../../../../src/console/text_input.rs) share cursor movement, paste and horizontal cursor visibility. Project Information and Repository now edit scalar values in place. Project forms, Marketplace fields, command rules, hooks and directory names use the common buffer. |
| Choices and dialogs | [Selection controls](../../../../src/console/selection.rs) share movement, confirmation, cancellation, checkbox rendering and shortcut labels. Boolean switches retain their draft and confirmation behavior. Profile activation remains an enum and removing Marketplace agent files requires confirmation. |
| Document editing | The [multiline editor](../../../../src/console/text_editor.rs) uses the common text viewport and both agent screens share the upper controls and preview layout. Esc returns existing document edits to the draft. An inactive Marketplace agent still requires explicit confirmation before its files are added to the draft. |
| Read-only views | Workspace details and configuration details share the field renderer. Validation diagnostics, configuration previews, catalog output and agent file previews use the common text viewport. Progress panels share the heading renderer. |

The active screens use the shared components with their own field definitions, focus transitions and persistence. The unused previous project workflow and its public compatibility helpers remain outside the migration. Skill descriptions retain their compact three-line summary.

## Existing shared components

- [`tui.rs`](../../../../src/console/tui.rs#L1267) already provides the configuration shell, tabs, fixed-width navigation columns, panel headings, lists, tables, directory rendering and scrollbars. Both editors use these widgets.
- [`table_layout.rs`](../../../../src/console/table_layout.rs#L8) measures terminal display widths and assigns `Fill(1)` to the last column. It also supplies aligned label rows. Keep this sizing logic as the common basis.
- [`text_editor.rs`](../../../../src/console/text_editor.rs#L11) provides the multiline editor and file preview, including Shift+arrow scrolling and scrollbar rendering. Both agent editors use it.
- [`command_rule_editor.rs`](../../../../src/console/command_rule_editor.rs#L42) already shares the rule editing state and validation. Its Marketplace presentation differs from the project presentation.
- [`tui.rs`](../../../../src/console/tui.rs#L505) supplies the exit dialog used by both configuration modes.

## Candidate 1: Tree rows and navigation focus

**Locations**

- [`config_screen.rs`](../../../../src/console/config_screen.rs#L1395) builds expanded path rows and tracks the selected field.
- [`marketplace_screen.rs`](../../../../src/console/marketplace_screen.rs#L32) builds profile and agent trees and implements enter, back and movement.
- [`agent_settings.rs`](../../../../src/console/agent_settings.rs#L317) inserts agent rows into the project section list.
- [`tui.rs`](../../../../src/console/tui.rs#L1507) recognizes tree branches by parsing prefixes from display strings and places the selection marker.

The callers construct branches separately. The renderer interprets those strings to place the marker, so indentation, expansion markers and selection depend on the exact prefix. Project paths, Marketplace profiles and agents also maintain separate focus and row mappings.

A shared tree-row description and renderer could own branch spacing, expansion indicators and the marker column. A small navigation helper could map visible rows to items and retain or reset selection on expansion. Each screen would still decide which nodes exist and what opening or closing them does. Discuss whether to share only rendering and row mapping or also navigation transitions.

## Candidate 2: Tables and selectable row mapping

**Locations**

- [`tui.rs`](../../../../src/console/tui.rs#L1603) implements the standard table and scrollbar. The [activation table](../../../../src/console/tui.rs#L1672), [grid tables](../../../../src/console/tui.rs#L1752), [profile table](../../../../src/console/tui.rs#L1889) and [settings table](../../../../src/console/tui.rs#L2168) repeat panel and table rendering.
- [`config_screen.rs`](../../../../src/console/config_screen.rs#L1941) uses different table variants for paths, profiles, skills, rules and hooks.
- [`marketplace_screen.rs`](../../../../src/console/marketplace_screen.rs#L1292) composes a scrolling grid with details for rules and hooks.
- [`table_layout.rs`](../../../../src/console/table_layout.rs#L17) already centralizes column sizing.
- [`setting_display_row`](../../../../src/console/config_screen.rs#L3625) and [Marketplace hook selection](../../../../src/console/marketplace_screen.rs#L1475) map logical selections around inserted rows separately.

The table variants differ in marker insertion, spacing, width limits, selection and scrollbar support. Settings can include leading rows and actions, while some views insert blank display rows. The scrolling grid calculates its offset separately from the standard table.

A common table renderer could handle headings, measured widths, selection, clipping and scrolling. Keep explicit options for checkboxes, action rows, separators and read-only views. A row mapping should distinguish selectable items from display-only rows. Preserve the final flexible column and define behavior on narrow terminals before consolidating variants.

## Candidate 3: Directory browser

**Locations**

- [`config_screen.rs`](../../../../src/console/config_screen.rs#L3305) stores browser state. [Directory enumeration](../../../../src/console/config_screen.rs#L3737) and the [input loop](../../../../src/console/config_screen.rs#L4880) handle movement, creation and selection.
- [`marketplace_screen.rs`](../../../../src/console/marketplace_screen.rs#L644) implements a second browser with listing, navigation, directory creation and root checks.
- [`tui.rs`](../../../../src/console/tui.rs#L646) implements another browser for setup. Its callers are in [`browser.rs`](../../../../src/console/browser.rs#L5).
- [`tui.rs`](../../../../src/console/tui.rs#L2371) already renders the browser for both screens.

The browsers repeat listing and key handling. They differ in symlink treatment, root limits, directory-name validation and how a selected path is stored. The project browser can also operate without a root limit. The setup browser opens a separate name prompt and enters a newly created directory.

A shared browser could own navigation, directory listing and creation. Keep the root, display path, allowed traversal and selection validation explicit. Project paths and specification locations remain bounded, local Marketplace sources are relative to the config directory, and Marketplace profile paths stay under the catalog directory. Repository and checkout selection retain their existing handling. Plan tests for symlinks, parent traversal, invalid names and platform path separators.

## Candidate 4: Single-value editing

**Locations**

- [`tui.rs`](../../../../src/console/tui.rs#L169) implements single-line field editing. [`prompt`](../../../../src/console/tui.rs#L592) repeats cursor and key handling.
- [`config_screen.rs`](../../../../src/console/config_screen.rs#L3229) stores a separate input buffer and cursor in `InputForm`.
- [`marketplace_screen.rs`](../../../../src/console/marketplace_screen.rs#L529) has a single-line `TextBuffer` used by its editors and browser.
- [`command_rule_editor.rs`](../../../../src/console/command_rule_editor.rs#L188) handles text paste and editing within rule fields.
- [`render_information`](../../../../src/console/marketplace_screen.rs#L1137) edits catalog and profile values in their existing rows. [Resource details](../../../../src/console/marketplace_screen.rs#L1292) show rule and hook edits in the details panel.
- The [project input form](../../../../src/console/config_screen.rs#L3239) and its [input loop](../../../../src/console/config_screen.rs#L4490) display scalar editing in the inspector. Environment variables use a two-field form.

Cursor movement, deletion, clearing and paste are implemented in several places. Marketplace information fields render the value inline and scroll horizontally to keep the cursor visible. Project scalar forms use a separate inspector view with wrapped text. The legacy field editor and prompt also differ when Left is pressed at the start. The field editor belongs to the unused `run_previous` workflow, while the setup browser still uses the prompt. The [`key` reader](../../../../src/console/tui.rs#L135) discards paste events while the [`input` reader](../../../../src/console/tui.rs#L143) exposes them. The project input loop routes paste to rule and agent editors, while the Marketplace input loop also routes it to scalar fields.

Consider a shared single-value buffer and inline field renderer. Define cursor visibility, paste routing, Enter, Esc and F2 behavior explicitly. Keep field validation and conversion in the caller. Test long values, Unicode, control characters, empty values and cancellation. The multiline editor is assessed separately below.

## Candidate 5: Boolean controls and selection lists

**Locations**

- [`MarketplaceToggleState`](../../../../src/console/config_screen.rs#L3190) and its [input handling](../../../../src/console/config_screen.rs#L4824) show an Enabled checkbox in an inspector, toggle with Space, confirm with Enter or Right, and cancel with Esc or Left.
- [Project specification settings](../../../../src/console/config_screen.rs#L3372) display checkboxes in the table and toggle directly with Space. [Agent settings](../../../../src/console/agent_settings.rs#L301) toggle with Space and also with Enter or Right on the Activate field.
- [Marketplace profile agents](../../../../src/console/marketplace_screen.rs#L2440) can be activated directly. Removing existing agent files requires a confirmation in [the editor](../../../../src/console/marketplace_screen.rs#L2199).
- [Marketplace flags](../../../../src/console/config_screen.rs#L2504) also have a status display and dedicated `g` and `p` shortcuts. The shared [`status_control`](../../../../src/console/tui.rs#L2562) is a display component.
- [Rule agent selection](../../../../src/console/command_rule_editor.rs#L234) and [hook agent selection](../../../../src/console/marketplace_screen.rs#L948) implement multi-selection with checkboxes. [Profile Activation](../../../../src/console/marketplace_screen.rs#L2179) selects the enum values `forced` and `optional`.

The checkbox symbols recur, but the controls have different focus, confirmation and persistence behavior. The two-value Activation field is an enum, and multi-selection has its own semantics. Rule agent selection also has an “All configured” state.

Consider a shared checkbox renderer and toggle interaction, plus a separate single- or multi-selection list where needed. Decide whether ordinary Boolean fields toggle directly in place or open a focused control. Preserve confirmation for destructive actions and the meaning of inherited, locked or all-selected states. Test Space, Enter, Esc, focus and draft updates for each agreed mode.

## Candidate 6: Multiline editor and file preview

**Locations**

- [`text_editor.rs`](../../../../src/console/text_editor.rs#L10) already contains the shared `TextEditor`, including [key handling](../../../../src/console/text_editor.rs#L82), paste, cursor scrolling and CRLF preservation.
- [Project agent settings](../../../../src/console/agent_settings.rs#L264) and [Marketplace documents](../../../../src/console/marketplace_screen.rs#L2159) both use it. Marketplace profile descriptions also use the editor through [the document mode](../../../../src/console/marketplace_screen.rs#L1950).
- [`render_text_panel`](../../../../src/console/text_editor.rs#L207) supplies the common preview and editor panel. The preview wraps long lines, while editing scrolls horizontally. Both use the shared scrollbar.

The editor and panel are shared. Their surrounding workflows differ. Project agent editing stores changes in the draft when Esc closes the editor. Marketplace document editing discards the edit on Esc and applies it to the draft with F2. Project F2 continues into configuration saving. Preview scrolling is controlled by each caller.

Consider keeping the existing multiline component and aligning its hosting, focus and edit lifecycle where appropriate. Agree on Esc and F2 behavior, preview offset reset, long-line display and paste before changing callers. Keep native file validation and save ownership in the respective screens.

## Candidate 7: Detail fields and preview layout

**Locations**

- [`tui.rs`](../../../../src/console/tui.rs#L2083) renders read-only detail fields with word wrapping and a measured label column.
- [`marketplace_screen.rs`](../../../../src/console/marketplace_screen.rs#L1241) wraps values by terminal width, maps fields to rendered lines and scrolls the active field into view in [`render_resource_table`](../../../../src/console/marketplace_screen.rs#L1292).
- [`agent_settings.rs`](../../../../src/console/agent_settings.rs#L317) and [`marketplace_screen.rs`](../../../../src/console/marketplace_screen.rs#L1020) each reserve a ten-row agent control panel and one blank row before the file preview.
- [`text_editor.rs`](../../../../src/console/text_editor.rs#L207) already renders the shared file preview and editor.

Detail views repeat panel sizing and label/value layout. Wrapping and spacing differ, and only the Marketplace field editor tracks rendered line starts for active-field visibility.

A shared detail-field renderer could support read-only and editable fields, blank rows, errors and active-field scrolling. A shared agent panel layout could reuse the existing preview component. Preserve explicit wrapping modes for prose, commands and file contents, and keep file paths and draft changes in the screen-specific code.

## Candidate 8: Scrolling and focus

**Locations**

- [`tui.rs`](../../../../src/console/tui.rs#L2290) supplies the neutral scrollbar with arrows. The [browser renderer](../../../../src/console/tui.rs#L2371) uses a list without that scrollbar.
- [`text_editor.rs`](../../../../src/console/text_editor.rs#L82) handles Shift+Up/Down separately from cursor movement and [renders scrollbars](../../../../src/console/text_editor.rs#L207).
- [`agent_settings.rs`](../../../../src/console/agent_settings.rs#L260) handles shifted arrows for the preview. [`marketplace_screen.rs`](../../../../src/console/marketplace_screen.rs#L2421) maintains its own preview offset.
- [`tui.rs`](../../../../src/console/tui.rs#L1603) and its [grid renderer](../../../../src/console/tui.rs#L1785) calculate viewport offsets differently.

The scrollbar appearance is already shared. Visibility, offset calculation and focus routing remain distributed. A common viewport helper could clamp offsets, reveal selected rows and handle manual scrolling. Define which region receives shifted arrows when a file editor, preview or list is focused. Check resizing, empty lists and separator rows.

## Candidate 9: Actions, legends and dialogs

**Locations**

- [`marketplace_screen.rs`](../../../../src/console/marketplace_screen.rs#L1059) derives available actions and builds a context-sensitive legend.
- [`config_screen.rs`](../../../../src/console/config_screen.rs#L4035) independently calculates actions and builds the project legend.
- [`tui.rs`](../../../../src/console/tui.rs#L1239) renders the legend. The [configuration exit dialog](../../../../src/console/tui.rs#L505) is already shared, while [field selection](../../../../src/console/tui.rs#L242), [confirmation](../../../../src/console/tui.rs#L321) and [prompt](../../../../src/console/tui.rs#L592) use the older shell.
- [`command_rule_editor.rs`](../../../../src/console/command_rule_editor.rs#L301) and [`marketplace_screen.rs`](../../../../src/console/marketplace_screen.rs#L846) provide separate choice or editing presentations.

The screens assemble shortcut labels independently. The older dialogs use a different shell and column layout. A shared action description could render available shortcuts and a shared choice/dialog widget could provide consistent focus and cancellation. The screens should continue to decide which actions are available and what they do.

## Candidate 10: Shell and two-pane layout outside configuration

**Locations**

- [`workspace_selector.rs`](../../../../src/cli/commands/workspace_selector.rs#L37) uses the older shell, a 30 percent navigation column and a separate details widget.
- [`tui.rs`](../../../../src/console/tui.rs#L1147) defines the older shell and [percentage-based columns](../../../../src/console/tui.rs#L1443). The [configuration shell](../../../../src/console/tui.rs#L1267) and [navigation columns](../../../../src/console/tui.rs#L1459) use different spacing and widths.
- [`tui.rs`](../../../../src/console/tui.rs#L2503) contains older list and details widgets used by the workspace selector and setup browser.

The same navigation-and-details pattern has separate chrome and layout rules. Decide which common shell or pane primitives can be reused by the selector and setup without forcing configuration tabs or shortcuts into those flows. Keep workspace selection and setup actions specific to their callers.

## Adoption audit

This inventory identifies active call sites where existing shared components are absent or only partly used. Some can reuse an existing widget directly. Others need a small extension or a shared lower-level renderer first.

| Active location | Existing component | Opportunity and boundary |
| --- | --- | --- |
| [Project rules and skills](../../../../src/console/config_screen.rs#L2047) | [`config_scrolling_grid_table`](../../../../src/console/tui.rs#L1769) | Project uses `config_grid_table`, while Marketplace rules and hooks use the scrolling variant. Consider the scrolling variant for long project lists and verify narrow-width behavior. |
| [Project profiles](../../../../src/console/config_screen.rs#L2228), [plugins](../../../../src/console/config_screen.rs#L2124), [hook selections](../../../../src/console/config_screen.rs#L2157) and [read-only plugin hooks](../../../../src/console/config_screen.rs#L2091) | [`config_scrollbar`](../../../../src/console/tui.rs#L2290) | Their specialized table renderers do not draw the shared scrollbar. Reuse it with the rendered table offset while retaining locked and read-only states. |
| [Project environment and specification tables](../../../../src/console/config_screen.rs#L4174), [agent tables](../../../../src/console/config_screen.rs#L4160) and [Marketplace agent overview](../../../../src/console/marketplace_screen.rs#L1799) | [`config_scrollbar`](../../../../src/console/tui.rs#L2290) | `config_settings_table` computes an offset but omits the scrollbar. Add shared scrolling to its table area while keeping leading settings and add actions separate. |
| [Directory browser](../../../../src/console/tui.rs#L2371) | [`config_scrollbar`](../../../../src/console/tui.rs#L2290) | The shared browser renders a stateful list without a scrollbar. Consider adding one using the displayed row count, including separators. |
| [Marketplace information](../../../../src/console/marketplace_screen.rs#L1137) and [project settings fields](../../../../src/console/config_screen.rs#L4213) | [`config_information`](../../../../src/console/tui.rs#L2448) and the [table layout helpers](../../../../src/console/table_layout.rs#L42) | The existing information widget has no inline editing state and inserts blank rows. Its only application call is in the unused `run_previous` workflow. Evaluate extending or replacing it with a shared inline field renderer that supports each view's spacing. |
| [Marketplace rule and hook details](../../../../src/console/marketplace_screen.rs#L1292) | [`config_detail_table`](../../../../src/console/tui.rs#L2083) | Marketplace has its own detail wrapping, field mapping and scroll logic. Project uses the shared read-only detail table. A shared renderer needs editable fields and active-cursor visibility before it can serve both. |
| [Marketplace fetch output](../../../../src/console/config_screen.rs#L850), [validation errors](../../../../src/console/tui.rs#L392) and [confirmation previews](../../../../src/console/tui.rs#L457) | [`render_text_panel`](../../../../src/console/text_editor.rs#L207) | These views render and scroll text independently. Reuse a read-only text viewport after separating it from file labels and Shift+arrow controls. Preserve word wrapping and the existing navigation keys for diagnostics. |
| [Skill descriptions](../../../../src/console/tui.rs#L1970) | [`render_text_panel`](../../../../src/console/text_editor.rs#L207) | The description is limited to three wrapped lines. If full inspection is desired, offer a scrollable preview or reuse its text rendering primitive. The compact field layout can remain. |
| [Catalog loading](../../../../src/console/config_screen.rs#L805) and [workspace selection](../../../../src/cli/commands/workspace_selector.rs#L99) | [`config_list`](../../../../src/console/tui.rs#L1482), [`config_detail_table`](../../../../src/console/tui.rs#L2083) | These use the older `list_focus` or `list` and `details` widgets. Consider the common list and field presentation with a shell suitable for each flow. Workspace selection has its own commands and no configuration tabs. |
| [Progress panel headings](../../../../src/console/tui.rs#L1027) | [`config_heading`](../../../../src/console/tui.rs#L1471) | The progress panel draws its heading separately. The existing heading renderer can be evaluated directly. Gauge and activity content remain specialized. |
| [Exit dialog options](../../../../src/console/tui.rs#L565) | [`config_list`](../../../../src/console/tui.rs#L1482) | The dialog builds its own list and selection styling. Reuse the list body or selection styling inside the existing modal to avoid adding a second panel border. The dialog is already shared by both editors. |

The [`config_key_value_table`](../../../../src/console/tui.rs#L2124) has no application call sites. It is exercised by tests. Its fixed headers and read-only table presentation make it a possible option for summaries that actually need a table. Existing compact or selectable fields need a different presentation.

The [`status_control`](../../../../src/console/tui.rs#L2562) is a display badge, so it cannot replace interactive Boolean controls directly. The shared checkbox and inline editing components discussed above still need to be designed.

## Planning boundaries

- Decide which candidates provide enough value before changing call sites. Tree, browser and table behavior have the clearest repeated logic.
- Keep project and Marketplace data models, save flows, validation and path policies separate.
- Prefer extending the existing shared widgets where practical. The review does not establish a need for a new UI framework.
- Compare rendered output and input sequences across both screens, including focus changes, disabled actions, long values, narrow terminals and platform-specific paths.
- Review existing tests in `tui.rs`, `table_layout.rs`, `text_editor.rs`, `agent_settings.rs`, `config_screen.rs` and `marketplace_screen.rs` before selecting new regression tests.
