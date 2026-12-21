# Spec Delta

## ADDED Requirements

### Requirement: Consistent configuration widgets

The project and Marketplace configuration editors SHALL use consistent presentation and interaction behavior for equivalent controls. Shared controls SHALL preserve the data validation, path boundaries and save behavior of each editor.

#### Scenario: Navigate equivalent controls

- **WHEN** a user navigates equivalent tree, table or choice controls in either editor
- **THEN** selection markers, focus and keyboard actions follow the same conventions
- **AND** separators and other display-only rows cannot be selected as data items

#### Scenario: View long content

- **WHEN** a list, detail field or file preview exceeds its visible area
- **THEN** the relevant control keeps the selected item or edit cursor visible as appropriate
- **AND** scrolling affects the focused region without changing an unrelated selection

#### Scenario: Browse within a bounded directory

- **WHEN** an editor opens a directory browser with a root boundary
- **THEN** navigation and selection cannot escape that root
- **AND** the stored path follows the rules of the field being edited

#### Scenario: Edit equivalent text fields

- **WHEN** a user edits equivalent text fields in either editor
- **THEN** cursor movement, deletion and paste follow the same conventions
- **AND** inline scalar edits keep the value visible alongside its label in the existing form
- **AND** multiline fields retain their multiline behavior and cancellation remains available

#### Scenario: Edit Boolean and multiple selections

- **WHEN** a user edits a Boolean or a set of selected values
- **THEN** equivalent controls show their current state and follow consistent toggle and confirmation conventions
- **AND** locked values and actions that remove files retain their safeguards

#### Scenario: Close a multiline editor

- **WHEN** a user accepts or cancels an edit in a project or Marketplace document
- **THEN** Esc returns an existing document to its preview or information view with the edited text held in memory
- **AND** adding files for a previously inactive Marketplace agent requires explicit acceptance
- **AND** saving the complete configuration follows the owning editor's workflow
