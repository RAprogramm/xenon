# Changelog

All notable changes are generated from the commit history with git-cliff.

## 0.10.1 - 2027-01-01

### Added
- refresh the knowledge base in the update report
- show the newest upstream date on the folded model row
- show the upstream update date in the update report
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
- stop the update date lookup after a timed-out freshness check
- group the up-to-date models into one summary row
- unify the progress indicators on one module
- git automation leaves the program for hooks and CI
- the machine check takes the device access as an argument
- remove the preset subsystem
- the panel body fills the window the host opens
- map_or replaces map_or_else where the fallback needs no closure


### Documentation
- add the integrations guide for coding agents
- limit the update report's unheld-model claim to GPU models
- align the documented MSRV with the toolchain
- bring the update report documentation to the final behavior
- rewrite the update report wording to be direct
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
- key curl staging trees by the unchanged relative path
- namespace the curl temps and credit staged bytes in the space estimate
- verify curl fetches in a temp and match sidecar directories exactly
- resolve the re-review findings on the update command
- clear the quality gate findings that block the push
- resolve the open review findings on the update command
- give the health probe five seconds so a live engine is not reported stopped
- trust a live engine over a stale podman state
- publish link_next_url and clear the clippy findings
- process model check results while scheduling
- read per-folder HF metadata SHA and report unknown when listing fails
- tighten update report verdicts, fallback handling, and prune order
- import sleep instead of naming its path in the update tests
- refuse unsafe manifest paths in the NPU check fetch
- re-derive the checkpoint when refreshing an added-model record
- refuse unsafe listing paths in the download sink
- read the recheck listing with the tolerant parser
- download an added model again when its folder is incomplete
- save the refreshed model record only after a successful download
- honor the force flag when selecting knowledge pages
- read an NPU row by the manifest pin, not the repository head
- show the model's install key beside its label in the model table
- check the update report's models concurrently within a bound
- handle unread versions and add the CLI upgrade hint in the update report
- base the update verdict on the files the upstream lists
- list added models in the update report by author and repository
- name the model being checked on the update spinner
- name the checks still running on the update spinner
- read model CURRENT as the held revision date, never after LATEST
- legend line explaining the update report dates
- suggest typeable model keys in completions
- resolve the remaining label prose through the catalog
- resolve install, remove, and switch prose through the catalog label
- resolve display labels through the catalog on every human-facing surface
- show model labels in display surfaces, keep keys in machine output
- show the running step while printing permanent step lines
- keep every update step as a permanent line
- state a model update as update available
- state the model dates in the update report cells
- keep the test sandbox off the desktop notice bus
- state the CLI staleness as the repository age it measures
- state a value in every update report cell
- name every NPU model check as its own step
- read the CLI current column from the installed binary
- import the manifest read instead of the inline path
- state the CLI staleness as the repository age it measures
- drop the NPU catalog row from the update report and name every installed model
- carry the real versions in the update report columns
- list every installed model in the update report instead of folding the current ones
- serialize the knowledge manifest writes and retry only the failed pages
- honor the command-hint promise in the update report
- keep the background registry refresh off the terminal
- merge the knowledge manifest against its latest snapshot
- mark the knowledge base stale when a page download fails
- drop stale and unreadable pages from the merged manifest
- keep failed knowledge downloads eligible for retry
- satisfy the inline-comment quality gate in the new tests
- keep the download bar length current with the reported total
- describe the update report by its refresh outcome
- carry the repair advice into the JSON update document
- keep the new-NPU-models line grammatical in the singular
- reword the new-NPU-models warning line
- give the update report's CLI warning a subject
- name every progress step in the update report
- satisfy the path-import quality gate in the progress reporter
- state registry freshness once in the update report
- keep the NPU catalog verdict short and list new names under the table
- make the update table columns carry versions and verdicts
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
- up deps
- up deps
- update zbus past the dbus vulnerability advisory
- format the update report rows with the nightly formatter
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
- Merge pull request #2 from RAprogramm/update-command

fix: rework the update report output
- Merge pull request #1 from RAprogramm/codspeed/setup-benchmarks

ci: CodSpeed measures the voice pipeline and the download check on every pull request


### Tests
- the config sandbox carries a reserve that fits any machine
- the executor tests hold one guard so they stop reading each other's busy flag

