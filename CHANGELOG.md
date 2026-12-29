# Changelog

All notable changes are generated from the commit history with git-cliff.

## 0.10.1 - 2026-12-29

### Added
- keep the replaced binary as a recovery anchor beside the installed one
- name the applied scopes and the continuing command when an upgrade stops mid-run
- let the update command survive an unreachable upstream and report as JSON with an updates signal
- status compares engine parameters running against the next start
- config context validates and reports the context and pool pair
- config set validates engine parameters
- shared validation module for engine parameters
- the widget and panel carry the package kind and its served id
- the cache settings are documented and status names what the folder holds
- the weight surfaces hold their hands off a loom package
- status and doctor name what a loom package refuses
- the loom knobs are settings and doctor warns on a one-row serve
- the package kind rides status, the catalog, and the tool routing
- status tells a loom program from a checkpoint without false engine facts
- a loom program package serves through the main-model start path
- the panel and bar follow the accepted layout
- the formatted log keeps the podman stamp on every line
- the widget document names the served models and their facts
- the panel body scrolls and the npu row takes focus
- the log tail folds a run of identical lines
- the panel model tab leads with the model and its meters
- the bar reads the window speed beside the chats and the footer offers Refresh
- the status tab leads with the speed cards and the model as its subtitle
- the update table names the version each component carries and the newest one
- the long operations record spans of their own
- the journal records the start of every span
- every mirrored terminal record carries its kind
- the journal records wider than the human view
- every journal record carries a unique run id
- the journal records every line the terminal prints and the lifecycle of the run
- the context heals against the weights author's own facts, and the containers are judged by their state


### Changed
- git automation leaves the program for hooks and CI
- the machine check takes the device access as an argument
- remove the preset subsystem
- the panel body fills the window the host opens
- map_or replaces map_or_else where the fallback needs no closure


### Documentation
- show the Mandara bar item and the panel in the README
- add a CONTRIBUTING guide
- the readme stops pointing at the deleted 96 GB guide
- the architecture lists the dependencies and the commands that remain
- the readme names the typo lint and the hook truth
- the stderr tail comment reads sought
- the preset approach is removed as a mistaken implementation
- readme and troubleshooting carry the loom package behavior
- the readme names the bar speed with its chats and the panel averages
- the readme describes the status and the update reports as they print
- the control layer describes what it does
- the repo download doc limits the checksum claim to fresh files


### Fixed
- satisfy the quality gate in the fetch warning and the snapshot test
- bring the update and upgrade messages in line with the message style guide
- let the fetch report and the refresh outcome decide the closing lines instead of claiming success
- name the real config key in the dry-run plan and make the prune advice true
- make a full upgrade warn over a failing CLI build instead of aborting the run
- refresh the upstream registry at the start of the upgrade and stop treating a stale cache as fresh
- the machine check yields to the preflight skip flag
- the changelog date follows the newest commit, not the clock
- the release version never steps back below the manifests
- the mandara views pass the clippy gates
- a blank model id override counts as absent on package starts
- the panel opens at the height its content fills
- the machine line names its format arguments
- dev install deploys the widget manifest beside the wasm
- the log tones every level its prefixes mark
- the widget names the model the way the status table does
- the bar item carries its icon in every state and no static width
- the status retries the memory read and marks n/a when it still fails
- the widget shows a short offline block with retry when the server is down
- the engine row reads ahead of stable when the local image is newer
- the update check line prints the age once
- the status header is one line and the models table drops the path row
- the machine report collapses to one line in the status
- the server block leads with one line carrying the state, the version and the port
- the trend sentence names the previous days, not yesterday
- the metrics journal write reports instead of vanishing
- the executor resets its busy flag through a panic
- the unparseable environment variable warns instead of vanishing
- the empty environment variable reads as unset
- the settings write refuses what the file format cannot hold
- concurrent state writes no longer lose a key
- the unreadable preset no longer reads as missing
- the failed catalog fetch keeps the previous answer
- the knowledge chunks never grow past the hard cap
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
- sync the lockfile with the plugin version [skip ci]
- bump the xenon plugin to 0.10.1 [skip ci]
- CodSpeed measures the voice pipeline and the download check on every pull request
- the dependency policy records every duplicate with its reason
- the workflow lints pass and the actions run on the current node runtime
- the linter component arrives and the archive stays outside the checkout
- the pinned nightly reaches the gate by symlink
- the runner pins the tool versions the gate was green with
- the gate runs the typos lint and the runner carries the gate tools
- release 0.10.0
- release 0.9.0
- the toolchain step installs the pinned release and passes the lint gates
- refresh the lockfile to the newest patch versions
- the runner installs the pinned toolchain the crates need
- up ver
- the release steps the version to 0.8.1
- the doc links resolve and the quality gate passes
- the tree formats clean under the nightly rustfmt
- the dead apply and preset delete functions are gone
- the widget display names read as titles
- the lint msrv follows the toolchain
- the release steps the version to 0.8.0
- the hooks module ends with a single newline
- the release steps the version to 1.7.0
- the pre-commit gate runs every check CI runs and raises the version on every commit


### Other
- Merge pull request #1 from RAprogramm/codspeed/setup-benchmarks

ci: CodSpeed measures the voice pipeline and the download check on every pull request


### Tests
- the config sandbox carries a reserve that fits any machine
- the executor tests hold one guard so they stop reading each other's busy flag

