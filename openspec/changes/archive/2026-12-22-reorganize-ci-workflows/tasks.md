# Implementation tasks

- [x] Separate development, build and release workflow triggers.
- [x] Name validation jobs and run target checks in parallel.
- [x] Extract shared actions and release scripts.
- [x] Verify matching main builds and artifact checksums before publication.
- [x] Add local tests for release scripts and update documentation.
- [x] Verify the new workflows in GitHub Actions.

The [development run](https://github.com/UnifiedAgentEnvironment/agentenv/actions/runs/50921458991)
passed native validation and all six target checks. The [main build](https://github.com/UnifiedAgentEnvironment/agentenv/actions/runs/50854552892)
passed the native matrix, and the [release run](https://github.com/UnifiedAgentEnvironment/agentenv/actions/runs/50864513115)
published the verified assets successfully.
