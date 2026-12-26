# Changelog

All notable changes are generated from the commit history by `xenon dev changelog`.

## 1.7.0 - 2026-12-26

### Added
- the long operations record spans of their own
- the journal records the start of every span
- every mirrored terminal record carries its kind
- the journal records wider than the human view
- every journal record carries a unique run id
- the journal records every line the terminal prints and the lifecycle of the run
- the context heals against the weights author's own facts, and the containers are judged by their state


### Changed
- map_or replaces map_or_else where the fallback needs no closure


### Fixed
- the clippy lints accept the span tests and the download span
- the version bump follows the release, not the commit
- the container-removal warnings and the live-log confirmation reach the journal


### Maintenance
- the pre-commit gate runs every check CI runs and raises the version on every commit

