# AgentEnv installation

**Contract version:** 2.0.0

## Purpose

Install or update the AgentEnv CLI from published GitHub releases across supported operating systems.

## Requirements

### Requirement: Select a release and platform

The POSIX and PowerShell installers SHALL install the latest published release by default and SHALL accept an explicit release tag. They SHALL select the matching macOS, Linux, or Windows x64/arm64 binary. Re-running an installer SHALL update the local binary without changing registered workspaces.

#### Scenario: Install a pinned release

- **WHEN** a user passes `1.0`
- **THEN** the installer downloads assets from that release rather than the latest release

### Requirement: Verify before replacement

Each release SHALL publish a target-named binary and a SHA-256 sidecar. Installers SHALL verify the checksum and execute the candidate binary's version command before replacing the installed binary. A failed download, checksum, or version check SHALL leave the previous binary in place. Installation SHALL use a user-writable directory and shall not require administrator privileges.

#### Scenario: Download is corrupted

- **WHEN** the binary does not match its release checksum
- **THEN** installation fails and the previously installed binary remains usable

### Requirement: Support private releases

When `GH_TOKEN` or `GITHUB_TOKEN` is available, installers SHALL use the GitHub release API to locate and download assets from a private release. A public release SHALL not require a GitHub token.

### Requirement: Configure the user's current shell once

The POSIX installer SHALL detect bash or zsh from the user's shell and add the installation directory and AgentEnv workspace initializer to the relevant user profile when no initializer is already present. The PowerShell installer SHALL do the equivalent in the current user's PowerShell profile. Re-running either installer SHALL not append duplicate initialization. An explicit no-shell-integration option SHALL leave profiles unchanged.

#### Scenario: Upgrade an installation with shell integration

- **WHEN** an installer runs again for the same user
- **THEN** the shell integration remains a single profile entry

### Requirement: Upgrade from AgentEnv

`agentenv upgrade` SHALL invoke the bundled release installer for the latest release. `agentenv upgrade --tag TAG` SHALL install the specified release. It SHALL preserve the current binary's installation directory unless an explicit install-directory override is provided. On Windows the installer SHALL wait for the running AgentEnv process to exit before replacing the executable. Interactive upgrades SHALL show the result and wait for Enter. On Windows the interactive installer SHALL display its report in a separate console.

#### Scenario: Upgrade to a pinned version

- **WHEN** a user runs `agentenv upgrade --tag 1.0`
- **THEN** AgentEnv runs the installer for the `1.0` release and retains the current installation location
