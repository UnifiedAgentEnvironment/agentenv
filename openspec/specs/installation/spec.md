# AgentEnv installation

**Contract version:** 2.0.0

## Purpose

Install or update the AgentEnv CLI from published GitHub releases across supported operating systems.

## Requirements

### Requirement: Select a release and platform

The POSIX and PowerShell installers SHALL install the latest published release by default and SHALL accept an explicit release tag. They SHALL select the matching macOS, Linux, or Windows x64/arm64 binary. Re-running an installer for a normal installation SHALL update the local binary without changing registered workspaces.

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

#### Scenario: Install from an authenticated release

- **WHEN** a private release is accessible with the supplied GitHub token
- **THEN** the installer finds and downloads the platform asset and checksum through the release API

### Requirement: Configure the user's current shell once

The POSIX installer SHALL detect bash or zsh from the user's shell and add the installation directory and AgentEnv workspace initializer to the relevant user profile when no initializer is already present. The PowerShell installer SHALL do the equivalent in the current user's PowerShell profile. Re-running either installer SHALL not append duplicate initialization. An explicit no-shell-integration option SHALL leave profiles unchanged.

#### Scenario: Upgrade an installation with shell integration

- **WHEN** an installer runs again for the same user
- **THEN** the shell integration remains a single profile entry

### Requirement: Upgrade from AgentEnv

`agentenv upgrade` SHALL invoke the bundled installer for the latest release, or the release named by `--tag TAG`. It SHALL reuse the current installation directory unless explicitly overridden. On Windows the installer waits for the current process to exit before replacing it. Interactive upgrades display their result and wait for Enter.

#### Scenario: Upgrade from a Windows terminal

- **WHEN** the user runs an interactive upgrade on Windows
- **THEN** the installer opens a separate console for its completion report

#### Scenario: Upgrade to a pinned version

- **WHEN** a user runs `agentenv upgrade --tag 1.0`
- **THEN** AgentEnv runs the installer for the `1.0` release and retains the current installation location

### Requirement: Request consent for workspace migration

After installing the new binary during an upgrade, the installer SHALL invoke its workspace migration check. The check SHALL inspect registered workspaces without modifying them and request consent before migrating and reapplying any workspace. Quiet and noninteractive upgrades SHALL leave workspaces unchanged. A failed workspace migration SHALL leave the installed binary in place and report how to retry.

#### Scenario: Decline migration

- **WHEN** an upgrade finds workspaces requiring migration and the user declines
- **THEN** their files and registrations remain unchanged
- **AND** the user can run `agentenv workspace migrate` later

#### Scenario: Approve migration

- **WHEN** the user approves an upgrade's workspace migration
- **THEN** each eligible workspace is migrated and reapplied
- **AND** failures are reported individually for retry
