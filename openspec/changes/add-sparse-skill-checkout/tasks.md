# Implementation tasks

## 1. Contract

- [ ] Agree on the optional `sparse` field and directory semantics with the
  framework project configuration contract.
- [ ] Update framework documentation and relevant examples after approval.
- [ ] Parse and validate the field for Git-backed standalone skills.

## 2. Source preparation and cache

- [ ] Add sparse-aware source keys, fetch and checkout handling, and safe
  fallback when the server does not support blob filtering.
- [ ] Keep sparse cache entries distinct from full and other sparse sources.
- [ ] Preserve verified offline fallback, revision checks and asset ownership.
- [ ] Update skill resolution, Doctor and startup verification.

## 3. Configuration and documentation

- [ ] Add the Git skill field to the project editor and preserve it on save.
- [ ] Document the field, its limits and the large-repository example.

## 4. Verification

- [ ] Test multiple sparse paths, full checkout coexistence, refs, assets,
  unsafe paths, missing skills, offline fallback and repeated Apply.
- [ ] Test editor round trips and existing declarations without `sparse`.
- [ ] Run formatting, Clippy and the complete test suite.
