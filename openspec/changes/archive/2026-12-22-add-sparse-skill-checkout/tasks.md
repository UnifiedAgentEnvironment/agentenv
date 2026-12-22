# Implementation tasks

## 1. Contract

- [x] Define the optional `sparse` field and directory semantics in the
  framework project configuration contract.
- [x] Update framework documentation and relevant examples.
- [x] Parse and validate the field for Git-backed standalone skills.

## 2. Source preparation and cache

- [x] Add sparse-aware source keys, fetch and checkout handling, and safe
  fallback when the server does not support blob filtering.
- [x] Keep sparse cache entries distinct from full and other sparse sources.
- [x] Preserve verified offline fallback, revision checks and asset ownership.
- [x] Update skill resolution, Doctor and startup verification.

## 3. Configuration and documentation

- [x] Add the Git skill field to the project editor and preserve it on save.
- [x] Document the field, its limits and the large-repository example.

## 4. Verification

- [x] Test multiple sparse paths, full checkout coexistence, refs, assets,
  unsafe paths, missing skills, offline fallback and repeated Apply.
- [x] Test editor round trips and existing declarations without `sparse`.
- [x] Run formatting, Clippy and the complete test suite.
