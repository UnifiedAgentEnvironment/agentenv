# Sparse checkout for Git skills

## Scope and input

Use an optional `sparse` path on standalone `github` and `remote` skill
declarations at root or under a project path. It names the directory containing
the skill's `SKILL.md`, relative to the Git repository root. Reject absolute
paths, parent traversal and unsafe components. Reject the field for `local`
and `marketplace` skills. Do not infer the directory from the skill name.

The selected directory must contain a regular `SKILL.md` whose frontmatter
name matches the declaration and whose description is nonempty. Resolve only
that file when `sparse` is set. Copy all regular assets below that directory
using the existing safety and ownership checks. Without `sparse`, retain
recursive discovery and ambiguity detection.

## Git and caching

Fetch the declared ref, or HEAD, with depth one and no tags. Request
`--filter=blob:none` and configure sparse checkout before materializing the
selected directory. Git servers may ignore the filter. In that case, retain
the sparse working tree and report that transfer filtering was unavailable
when detectable. Never broaden the selected working tree silently.

Include the sparse directory in the prepared-source key and cache identity.
Different directories at the same remote and ref must not reuse an incomplete
snapshot. A full checkout for a Marketplace or another skill remains separate.
Record and verify the resolved commit and selected assets as today. Preserve
offline fallback only for a matching, verified cache entry. Keep cache entries
usable after temporary staging directories are removed.

## Interfaces and compatibility

Add the field to the framework's project configuration contract and examples
alongside the implementation. Expose it in the skill editor for Git sources,
with validation and a repository-relative directory hint. Preserve existing
fields when editing or saving. Doctor checks the declared ref and directory;
start verifies installed content without a network fetch.

## Verification

Use local Git repositories with multiple skills, nested assets, different refs,
and shared remotes. Cover full and sparse checkouts together, cache isolation,
offline fallback, missing or mismatched metadata, unsafe paths and assets,
repeated apply, and doctor drift. Exercise servers with and without filtering
where possible. Git filtering reduces blob transfer only when the server
supports it.
