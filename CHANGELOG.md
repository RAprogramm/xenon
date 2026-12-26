# Changelog

All notable changes are generated from the commit history by `xenon dev changelog`.

## 0.8.0 - 2026-12-26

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
- the backups folder rotates to the five newest generations
- a failed update-cache write reports instead of vanishing
- a deleted active preset stops wedging every start
- a registry port is no longer read as the image tag
- an empty search secret file regenerates instead of running with a blank key
- the search port errors instead of colliding with the engine at the port ceiling
- a failed client-config sync warns instead of vanishing
- the weights download verifies the catalog checksum and the dead integrity pins are gone
- a failed tokenizer download leaves no partial file to skip forever
- the download token rides the process environment, not the podman arguments
- the start reports a failed weights download instead of booting on broken files
- the installer builds the widget package the manifest names
- the release grows the nearest tag, not the highest one
- the clippy lints accept the span tests and the download span
- the version bump follows the release, not the commit
- the container-removal warnings and the live-log confirmation reach the journal


### Maintenance
- the tree formats clean under the nightly rustfmt
- the dead apply and preset delete functions are gone
- the widget display names read as titles
- the lint msrv follows the toolchain
- the release steps the version to 0.8.0
- the hooks module ends with a single newline
- the release steps the version to 1.7.0
- the pre-commit gate runs every check CI runs and raises the version on every commit

