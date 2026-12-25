# Changelog

All notable changes are generated from the commit history by `xenon dev changelog`.

## 0.7.0 - 2026-12-25

### Added
- the machine reads itself — events and about over MCP, a panic line in the journal, and a doctor check on request-record privacy
- a structured JSON journal of every run, with an env-filter view on stderr
- the context the next start runs with, and a get that never refuses a known key
- a dry run for every command that changes the machine
- a command that would ask refuses a run with no terminal
- the command tree answers as a schema and a search
- every failure exits with the code of its class
- a failure names the model or the setting it meant
- the data commands answer with --json
- the help groups the commands and marks the destructive ones
- the weights folder answers what it declares about itself
- an added model keeps its weights in a folder of its author
- the shell completion suggests the models on the machine now
- the watched accounts bring their new models into the catalog
- domain codes for the model and setup refusals
- the list and the MCP show the added models with their publisher, and remove drops a record
- the added-model record carries its publisher and its task
- the errors name themselves — tool_not_found, host_floor_crossed
- the voice stack moves into its own crate and the streams stay bounded
- the disk report names what the machine does not use
- the fleet says the main model reads images
- the settings that change the answers warn the reader
- the cache budget weighs the whole folder and prunes oldest first
- the doctor reads the host-memory floor before a serve
- the download refuses before it starts when the disk holds less
- the models table lists every id the server serves
- the journal names the engine version and the GPU busy share
- the engine upgrade moves to the version the upstream publishes
- the knowledge search answers with whole passages
- the voice tool loop controls the machine
- the learn run digests the community model cards into the knowledge base
- profile settings apply to added models by name
- model use serves an added community model
- the route tool — code mode over the fleet API
- install added models by name
- add community models through the model catalog
- stream the reply sentence by sentence to the speaker
- the loader names the element the research parses
- collect the official site page as a knowledge page
- collect every account repository with its model card


### Changed
- drop the gib_from_bytes wrapper
- one home for the gibibyte maths
- every podman call goes through src/podman
- the card walk reads the one source the telemetry reads
- each duplicate constructor delegates to one primary
- one type holds the knobs of an engine start
- write the CLI report lines through one locked stream handle
- write the NPU report lines through one locked stream handle
- stop the wasted memory moves and allocations in loops
- rename the names that lie about a read
- the MCP tools split into the catalog, the compute, the speech and the control
- the pretty log splits into the entries, the noise and the access log
- the release file splits into the version and the manifests
- the podman commands split into the calls, the probes, the teardown and the service
- the status view splits into the report, the models table and the next step
- the status query splits into probes, metrics and containers
- the setup commands split into the update report and the NPU rows
- the model commands split into installing, adding and removing
- the voice file splits into the commands, the daemon and the models
- the widget files split into the document, the rates and the refresh
- the session work splits into listening, replying and speaking
- the npu commands split into the models and the host
- give the paths tests the PathBuf they read
- drop the paths import the module no longer needs
- the paths split into the disk and the pruned record
- the status report splits into the build and the sections
- the podman commands split out of the podman module
- the configuration type splits from its accessors
- the model catalog splits into the entries and the rules
- the voice text splits into the speech and the reply fold
- the status output splits into the answer and the rows
- the preset check splits into the check, the cost and the report
- the disk report splits into the artifact and the walk
- the widget env splits into the cadence and the files
- the preset splits into the store, the disk, the record and the sections
- the doctor splits into the checks, the host numbers and the report
- the analyst splits into the answer, the run and the state
- the settings split into the accessors and the group table
- the start hands the container run to the launch module
- the shells and the completions leave the args — the CLI surface keeps its commands
- the session keeps its shape and hands the work to the work module
- the fleet word goes — the models tool answers what the fleet tool did
- the local catalog splits into the records and the source scan
- the duplex keeps the listener and hands the frame machinery to the loop
- the duplex splits into the listener and the listening machinery
- the voice tools join the voice loop — the hands leave the loop
- the mountpoint walk joins the mountpoints — the syscalls leave the plan
- the podman helpers split into the containers, the images, and the secrets
- the upgrade handler doc names the errors it returns
- the setup handler splits into the init and the upgrade
- the settings table splits into the fields and the engine environment
- the doctor splits into the checks and the memory budget
- the preset checks split into the checks and the threshold arithmetic
- the upstream research splits into the analyst and the render
- the MCP server splits into the requests and the tools
- the audio module splits into devices, echo, frames, and render
- the voice loop splits into the loop and the session
- the container spec splits into shapes, env, mounts, build, and command
- one task vocabulary — the catalog and the shared crate name a task the same way
- rename the shared crate to xenon-models and purge fleet from the names
- the two largest modules split into named pieces
- the container builders and the runners share one home
- one helper carries the join-error mapping of the voice tasks
- the per-model settings concept is the preset
- config resolution, duplicate-key handling, and the stale sweep wiring
- the duplex listener opens the microphone through the shared opener
- the repeated test scaffolds become helpers
- one sample take and one idle links builder in the voice module
- one scan of system device folders
- one reader for the readme command table section
- one JSON POST behind the mcp client
- one container spec assembly and one mount-test command builder
- one reader for the hugging face file listing
- one recursive directory size walker
- one table shell for the models listings
- one chat completion answer reader
- the pre-push gate enforces itself in one place
- the status output owns its counters through one metrics type
- one clock and one knowledge search answer
- one multipart request builder and one DRM card scan
- one NPU side builder and one mount-test scaffold in the container spec
- one microphone opener and one device scan in the audio module
- one reader for the settings file and no repeated test
- the models dir read goes through the config helper
- share the mock http server between the test modules


### Documentation
- the rules a model's facts and the engine's parameters follow
- the module size rule the tree is held to
- the names the code speaks — the shared catalog, the task vocabulary, the record
- the architecture names the tree as it is
- the decide tool names the criteria shape the route answers
- the knowledge search answers with whole passages
- add the architecture document


### Fixed
- a model's context is the native length it was built for
- the help names what a command costs instead of claiming it cannot be undone
- the model list names the stage it is on instead of a silent wait
- the engine pull keeps one line on the screen instead of the podman stream
- the upgrade says one fact per line and names the unread folders for what they hold
- the added model row names the task and the recipe, not the re-uploader
- the async status path leaves the runtime threads
- the container probes leave the runtime threads
- podman_stdout turns a failed command into an error
- the split roots join the tree — the presets and the upgrade keep their halves
- the added-model key never collides and the stock source reads the catalog
- the terminal text speaks the settled names — Halogen Flash, model files, no jargon
- the voice switch reads the settings file the way the CLI does
- the listener channel stops being unbounded
- an IO refusal without an OS code reads as a permission denial
- the test sandboxes carry a kernel-named temporary directory
- the runtime no longer waits on podman, health probes or kill
- the protocol owns the descriptor while the server runs
- the upgrade keeps a moving tag moving, never pins it
- the control queue loses no command to a drain racing an enqueue
- the session scratch survives its siblings and cleans up after itself
- the echo canceller gets its reference in order and the probe runs hermetic
- the voice machine tool speaks the executor's true verdict
- the community digest marks itself as unverified third-party text
- the status names the model the server serves and where it runs from
- the state whitelist carries the preset key
- the daemon rejects its own voice coming back
- the listener cancels its own echo in every mode
- the voice listener hears the frame it took, not an emptied buffer
- the stale sweep, the config editor, and the catalog read stop guessing
- two voice sessions no longer share one scratch folder


### Maintenance
- the catalog holds the repository instead of scanning for it
- the tool checks go through one door and the docs name the deps
- the manifest carries the models crate under its new name and the tokio time feature
- tokio carries the features the code uses, not all of them
- the dependency policy gate joins the one check command
- the tree passes the formatter
- set the version to 0.6.0
- ignore the mockup screenshots in the project root


### Other
- fix all cargo qual issues — named format args, imported paths, blank lines
- rustfmt formatting fixes
- Revert "chore: ignore the mockup screenshots in the project root"

This reverts commit 5bb74697fce2ad6a0372268922db9dffc5921d98.
- apply the nightly rustfmt formatting to the voice module


### Tests
- the facts tests import what they call

