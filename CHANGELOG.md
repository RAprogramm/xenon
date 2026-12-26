# Changelog

All notable changes are generated from the commit history by `xenon dev changelog`.

## 0.7.9 - 2026-12-26

### Added
- the journal records wider than the human view
- every journal record carries a unique run id
- the journal records every line the terminal prints and the lifecycle of the run
- the context heals against the weights author's own facts, and the containers are judged by their state


### Changed
- map_or replaces map_or_else where the fallback needs no closure


### Fixed
- the container-removal warnings and the live-log confirmation reach the journal


### Maintenance
- the pre-commit gate runs every check CI runs and raises the version on every commit

