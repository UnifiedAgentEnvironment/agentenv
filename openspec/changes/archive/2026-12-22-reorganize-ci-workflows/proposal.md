# Reorganize CI workflows

## Why

The shared CI workflow adds an extra job level and shows a skipped build
during development. Target checks appear as one serial job, making failures
harder to identify.

## What changes

- Use separate development, build and release workflows.
- Give native validation and each parallel target check a readable name.
- Group validation jobs in a reusable workflow and share their steps,
  target verification and native builds through local actions and scripts.
- Build on pushes to main and pull requests targeting main. Release only
  artifacts from a successful main push build of the tagged commit.
- Verify artifact checksums before publishing.

## Impact

Development pushes no longer display a build job. Pull requests targeting
main run both development verification and native builds. GitHub requires
reusable workflows to reside directly in the workflows directory.
The validation workflow is callable only. Shared steps use local actions
and scripts.
