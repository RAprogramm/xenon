// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! The window's view model: the app state the views render, the hook the
//! clicks act through, and the event loop that feeds both.
//!
//! Every piece of UI state lives on [`CenterView`], so a click repaints
//! the moment its handler answers and no view reads a global. The poll
//! thread publishes [`Event`]s; commands run on threads of their own and
//! report their outcomes the same way.

use std::{collections::HashSet, mem::take, sync::Arc, time::Duration};

use gpui::{
    App, AppContext, AsyncApp, Context, Entity, IntoElement, Pixels, Render, Rgba, ScrollHandle,
    SharedString, Window, div, font, prelude::*, px
};
use tokio::sync::mpsc::{Receiver, Sender};
use xenon::control::Command;

use crate::{
    actions::{Event, NPU_KEY, PendingChange, run_batch, run_command},
    poll,
    snapshot::{self, Snapshot},
    strings::{Locale, t_in},
    theme::{
        COLUMN_GAP, HEADER_HEIGHT, LEFT_COLUMN, PAGE_PADDING, PANEL_PADDING, PANEL_RADIUS,
        RIGHT_COLUMN, Theme, UI_FONT
    },
    views::{
        Columns, Scale, columns, compact_modes, confirm,
        hardware::{self, History},
        models, side, specialists,
        topbar::top_bar
    }
};

/// The cadence the poll thread asks the machine at.
const POLL_INTERVAL: Duration = Duration::from_secs(1);

/// The opacity the page keeps while its data is stale.
const STALE_DIM: f32 = 0.45;

/// The events buffered between the producers and the app loop.
pub const EVENT_CHANNEL: usize = 64;

/// The gap between columns and panels, as a share of the window width:
/// the mockup's 12 gap over the 1440 wide page.
fn layout_gap(width: Pixels) -> Pixels {
    width * (f32::from(COLUMN_GAP) / 1440.0)
}

/// The page padding, as a share of the window width: the mockup's 16
/// padding over the 1440 wide page.
fn layout_pad(width: Pixels) -> Pixels {
    width * (f32::from(PAGE_PADDING) / 1440.0)
}

/// The header row height, as a share of the window height: the mockup's
/// 64 header over the 900 tall page.
fn layout_header(height: Pixels) -> Pixels {
    height * (f32::from(HEADER_HEIGHT) / 900.0)
}

/// The window's own state: what the user queued, forced, and waits for.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct UiState {
    /// Whether a command runs right now: clicks stay refused and the
    /// buttons stay dimmed.
    pub busy:            bool,
    /// Whether the poll thread could not answer this round: the page
    /// keeps its last snapshot and dims until the next good one.
    pub stale:           bool,
    /// Whether the user forced every column open.
    pub forced_panels:   bool,
    /// The model a switch heads for, held from the click until the
    /// switch ends, so the panel can ring the card.
    pub pending_switch:  Option<String>,
    /// The update rows the user took care of.
    pub updates_done:    HashSet<String>,
    /// The config changes the confirmation strip shows.
    pub pending_changes: Vec<PendingChange>,
    /// The error the last command reported, until the next success.
    pub last_error:      Option<String>
}

impl UiState {
    /// Begins a command: records the busy flag and the switch target the
    /// views ring. Answers `false` when a command already runs, leaving
    /// the state alone.
    pub fn begin_command(&mut self, target: Option<String>) -> bool {
        if self.busy {
            return false;
        }
        self.busy = true;
        self.pending_switch = target;
        true
    }

    /// Ends a command: releases the busy flag, drops the switch target,
    /// and records the error for the banner, `None` clearing it.
    pub fn finish_command(&mut self, error: Option<String>) {
        self.busy = false;
        self.last_error = error;
        self.pending_switch = None;
    }

    /// Queues one config change for the confirmation strip, replacing
    /// whatever the queue already holds for the same key.
    pub fn queue_change(&mut self, change: PendingChange) {
        match self
            .pending_changes
            .iter()
            .position(|held| held.key == change.key)
        {
            Some(at) => self.pending_changes[at] = change,
            None => self.pending_changes.push(change)
        }
    }

    /// The value the queue already holds for one key, so a queued change
    /// builds on the last click instead of the config on disk.
    #[must_use]
    pub fn pending_value(&self, key: &str) -> Option<String> {
        self.pending_changes
            .iter()
            .find(|held| held.key == key)
            .and_then(PendingChange::value)
            .map(str::to_string)
    }

    /// Takes every queued change and empties the queue.
    pub fn take_changes(&mut self) -> Vec<PendingChange> {
        take(&mut self.pending_changes)
    }

    /// Marks one update row as taken care of.
    pub fn mark_update_done(&mut self, id: &str) {
        self.updates_done.insert(id.to_string());
    }

    /// Whether the user pressed the update button on this row.
    #[must_use]
    pub fn update_done(&self, id: &str) -> bool {
        self.updates_done.contains(id)
    }

    /// Flips the forced-column state and returns the state it took.
    pub const fn toggle_panels(&mut self) -> bool {
        self.forced_panels = !self.forced_panels;
        self.forced_panels
    }

    /// Queues the NPU selection: one pending change carrying the joined
    /// list, labelled with the list or the off word when it empties.
    pub fn queue_npu_selection(&mut self, prefix: &str, value: String, locale: Locale) {
        let label = if value.is_empty() {
            format!("{prefix} → {}", t_in("confirm.off", locale))
        } else {
            format!("{prefix} → {value}")
        };
        self.queue_change(PendingChange {
            key: NPU_KEY.to_string(),
            label,
            command: Command::SetField {
                key: NPU_KEY.to_string(),
                value
            }
        });
    }
}

/// The handle the clicks act through: it updates [`CenterView`] and asks
/// for the repaint right away, so a click answers this frame.
#[derive(Clone)]
pub struct UiHook {
    view: Entity<CenterView>
}

impl UiHook {
    /// The hook a view builder hands to its clicks.
    #[must_use]
    pub fn new(view: &Entity<CenterView>) -> Self {
        Self {
            view: view.clone()
        }
    }

    /// Updates the view state and asks for the repaint in one step; a
    /// closed window leaves the update unheard.
    pub fn update(
        &self,
        cx: &mut App,
        apply: impl FnOnce(&mut CenterView, &mut Context<CenterView>)
    ) {
        self.view.update(cx, apply);
    }

    /// Starts a command through the view's busy gate, so a double click
    /// never queues a second run.
    pub fn run(&self, command: Command, cx: &mut App) {
        self.update(cx, |view, _| {
            if !view.ui.begin_command(None) {
                return;
            }
            run_command(command, view.events.clone());
        });
    }

    /// Switches the served model: the busy gate takes the target, the
    /// panel rings the card, and the switch runs on its own thread.
    pub fn switch_model(&self, key: String, cx: &mut App) {
        self.update(cx, |view, _| {
            if !view.ui.begin_command(Some(key.clone())) {
                return;
            }
            run_command(Command::Serve(Some(key)), view.events.clone());
        });
    }

    /// Queues one config change for the confirmation strip.
    pub fn queue_change(&self, change: PendingChange, cx: &mut App) {
        self.update(cx, |view, cx| {
            view.ui.queue_change(change);
            cx.notify();
        });
    }

    /// Queues the NPU selection the click asked for.
    pub fn queue_npu_selection(&self, prefix: &str, value: String, cx: &mut App) {
        self.update(cx, |view, cx| {
            view.ui
                .queue_npu_selection(prefix, value, crate::strings::locale());
            cx.notify();
        });
    }

    /// Writes every queued change through the control layer on one
    /// thread and empties the queue. An empty queue does nothing.
    pub fn confirm_changes(&self, cx: &mut App) {
        self.update(cx, |view, _| {
            let batch: Vec<Command> = view
                .ui
                .take_changes()
                .into_iter()
                .map(|change| change.command)
                .collect();
            if batch.is_empty() {
                return;
            }
            view.ui.busy = true;
            run_batch(batch, view.events.clone());
        });
    }

    /// Drops every queued change without writing anything.
    pub fn cancel_changes(&self, cx: &mut App) {
        self.update(cx, |view, cx| {
            view.ui.take_changes();
            cx.notify();
        });
    }

    /// Flips the forced-column state.
    pub fn toggle_panels(&self, cx: &mut App) {
        self.update(cx, |view, cx| {
            view.ui.toggle_panels();
            cx.notify();
        });
    }

    /// Marks one update row as taken care of.
    pub fn mark_update_done(&self, id: &str, cx: &mut App) {
        self.update(cx, |view, cx| {
            view.ui.mark_update_done(id);
            cx.notify();
        });
    }
}

/// The window: the latest snapshot, the load histories, and the UI state
/// every view renders from.
pub struct CenterView {
    snapshot:       Option<Arc<Snapshot>>,
    gpu_load:       History,
    cpu_load:       History,
    pub(crate) ui:  UiState,
    events:         Sender<Event>,
    journal_scroll: ScrollHandle,
    journal_len:    usize
}

impl CenterView {
    /// A window that renders its placeholder until the first snapshot
    /// arrives.
    #[must_use]
    pub fn new(events: Sender<Event>) -> Self {
        Self {
            snapshot: None,
            gpu_load: History::new(),
            cpu_load: History::new(),
            ui: UiState::default(),
            events,
            journal_scroll: ScrollHandle::new(),
            journal_len: 0
        }
    }

    /// Applies one event from the producers: a snapshot replaces the last
    /// one, a command outcome releases the busy gate, and every event
    /// asks for the repaint.
    fn apply(&mut self, event: Event, cx: &mut Context<Self>) {
        match event {
            Event::Snapshot(Ok(snapshot)) => {
                if let Some(busy) = snapshot.gpu.as_ref().and_then(|gpu| gpu.busy) {
                    self.gpu_load.push(busy);
                }
                if let Some(busy) = snapshot.cpu_busy {
                    self.cpu_load.push(busy);
                }
                if snapshot.log.len() != self.journal_len {
                    self.journal_scroll.scroll_to_bottom();
                    self.journal_len = snapshot.log.len();
                }
                self.ui.stale = false;
                self.snapshot = Some(snapshot);
            }
            Event::Snapshot(Err(error)) => {
                self.ui.stale = true;
                eprintln!("The status query failed. {error}");
            }
            Event::Command(error) => self.ui.finish_command(error)
        }
        cx.notify();
    }
}

/// The placeholder panel the body shows while a column waits for its
/// content, drawn on the theme's panel ground.
fn placeholder(sc: Scale, theme: &Theme) -> gpui::Div {
    div()
        .flex_grow(1.0)
        .bg(theme.panel_bg)
        .border_1()
        .border_color(theme.panel_border)
        .rounded(sc.px(f32::from(PANEL_RADIUS)))
        .p(sc.px(f32::from(PANEL_PADDING)))
}

/// One banner line under the top bar.
fn banner(text: SharedString, fg: Rgba, border: Rgba, sc: Scale, theme: &Theme) -> gpui::Div {
    div()
        .flex()
        .flex_row()
        .flex_wrap()
        .items_center()
        .gap(sc.px(10.0))
        .bg(theme.panel_bg)
        .border_1()
        .border_color(border)
        .rounded(sc.px(f32::from(PANEL_RADIUS)))
        .px(sc.px(14.0))
        .py(sc.px(8.0))
        .text_size(sc.txt(12.0))
        .text_color(fg)
        .child(text)
}

/// The banners under the top bar: the command error first, then the
/// stale notice the poll failures raise.
fn banners(ui: &UiState, sc: Scale, theme: &Theme) -> Vec<gpui::AnyElement> {
    let mut lines = Vec::new();
    if let Some(error) = &ui.last_error {
        lines.push(
            banner(
                SharedString::from(error.clone()),
                theme.warn_fg,
                theme.warn_fg,
                sc,
                theme
            )
            .into_any_element()
        );
    }
    if ui.stale {
        lines.push(
            banner(
                t_in("banner.stale", crate::strings::locale()).into(),
                theme.amber,
                theme.amber,
                sc,
                theme
            )
            .into_any_element()
        );
    }
    lines
}

/// The page parts one body row renders from: the state the clicks act
/// on and the histories the cards draw.
struct Page<'a> {
    snapshot: &'a Snapshot,
    ui:       &'a UiState,
    hook:     &'a UiHook,
    journal:  &'a ScrollHandle,
    gpu_load: &'a History,
    cpu_load: &'a History
}

/// The body row: the hardware column, the centre column, and the right
/// column, in the tier the window width asks for.
fn body_row(page: &Page, width: Pixels, height: Pixels, sc: Scale) -> gpui::AnyElement {
    let snapshot = page.snapshot;
    let ui = page.ui;
    let hook = page.hook;
    let (_, compact_h) = compact_modes(width, height);
    let gap = layout_gap(width);
    let left_w = sc.px(f32::from(LEFT_COLUMN));
    let right_w = sc.px(f32::from(RIGHT_COLUMN));
    let hardware = div().flex().flex_col().child(hardware::hardware_column(
        snapshot,
        page.gpu_load,
        page.cpu_load,
        crate::strings::locale(),
        compact_h,
        sc
    ));
    let center = div()
        .flex()
        .flex_col()
        .gap(gap)
        .flex_grow(1.0)
        .min_w(px(0.0))
        .min_h(px(0.0))
        .overflow_hidden()
        .child(models::models_panel(snapshot, ui, hook, sc))
        .child(specialists::specialists_panel(snapshot, ui, hook, sc));
    let right = div()
        .flex()
        .flex_col()
        .w(right_w)
        .overflow_hidden()
        .child(side::side_column(snapshot, ui, hook, page.journal, sc));
    let row = div()
        .flex()
        .flex_row()
        .gap(gap)
        .flex_grow(1.0)
        .min_h(px(0.0));
    let tier = if ui.forced_panels {
        Columns::Full
    } else {
        columns(width)
    };
    match tier {
        Columns::Full => row
            .child(hardware.w(left_w))
            .child(center)
            .child(right)
            .into_any_element(),
        Columns::NoRight => row
            .child(hardware.w(left_w))
            .child(center)
            .into_any_element(),
        Columns::LeftOnly => div()
            .flex()
            .flex_col()
            .gap(gap)
            .flex_grow(1.0)
            .min_w(px(0.0))
            .min_h(px(0.0))
            .overflow_hidden()
            .child(hardware.w_full())
            .child(center)
            .into_any_element()
    }
}

impl Render for CenterView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let width = window.bounds().size.width;
        let height = window.bounds().size.height;
        let sc = Scale::for_size(width, height);
        let theme = self
            .snapshot
            .as_ref()
            .map_or_else(Theme::live, |snapshot| snapshot.theme);
        let hook = UiHook {
            view: cx.entity()
        };
        let dim = if self.ui.stale { STALE_DIM } else { 1.0 };
        let header = self.snapshot.as_ref().map_or_else(
            || {
                div()
                    .h(layout_header(height))
                    .opacity(STALE_DIM)
                    .into_any_element()
            },
            |snapshot| {
                div()
                    .child(top_bar(snapshot, &self.ui, &hook, width, sc))
                    .into_any_element()
            }
        );
        let body = self.snapshot.as_ref().map_or_else(
            || {
                div()
                    .opacity(STALE_DIM)
                    .flex_grow(1.0)
                    .min_h(px(0.0))
                    .child(placeholder(sc, &theme))
                    .into_any_element()
            },
            |snapshot| {
                div()
                    .opacity(dim)
                    .flex_grow(1.0)
                    .min_h(px(0.0))
                    .child(body_row(
                        &Page {
                            snapshot,
                            ui: &self.ui,
                            hook: &hook,
                            journal: &self.journal_scroll,
                            gpu_load: &self.gpu_load,
                            cpu_load: &self.cpu_load
                        },
                        width,
                        height,
                        sc
                    ))
                    .into_any_element()
            }
        );
        let confirm = confirm::confirm_strip(&self.ui, &hook, sc, &theme);
        div()
            .size_full()
            .bg(theme.page_bg)
            .font(font(UI_FONT))
            .flex()
            .flex_col()
            .gap(layout_gap(width))
            .p(layout_pad(width))
            .child(header)
            .children(banners(&self.ui, sc, &theme))
            .children(confirm)
            .child(body)
    }
}

/// Feeds the window: spawns the poll thread onto the event channel and
/// the app loop that applies each event to the view.
pub fn start(
    view: Entity<CenterView>,
    events: Sender<Event>,
    receiver: Receiver<Event>,
    cx: &mut App
) {
    let handle = poll::spawn(
        POLL_INTERVAL,
        move |runtime| {
            Event::Snapshot(
                runtime
                    .block_on(snapshot::build())
                    .map(Arc::new)
                    .map_err(|error| error.to_string())
            )
        },
        events
    );
    drop(handle);
    let mut rx = receiver;
    cx.spawn(async move |cx: &mut AsyncApp| {
        while let Some(event) = rx.recv().await {
            cx.update_entity(&view, |view, cx| view.apply(event, cx));
        }
    })
    .detach();
}

#[cfg(test)]
mod tests {
    use std::{collections::HashSet, sync::Arc};

    use gpui::AppContext as _;
    use tokio::sync::mpsc;
    use xenon::control::Command;

    use super::{CenterView, Event, UiState};
    use crate::{
        actions::{NPU_KEY, PendingChange},
        strings::Locale
    };

    fn change(key: &str, value: &str) -> PendingChange {
        PendingChange {
            key:     key.to_string(),
            label:   format!("{key} → {value}"),
            command: Command::SetField {
                key:   key.to_string(),
                value: value.to_string()
            }
        }
    }

    #[test]
    fn the_busy_gate_refuses_a_second_command_and_releases_on_finish() {
        let mut state = UiState::default();
        assert!(state.begin_command(Some("qwen3.8".to_string())));
        assert!(state.busy);
        assert_eq!(state.pending_switch.as_deref(), Some("qwen3.8"));
        assert!(!state.begin_command(Some("flint".to_string())));
        assert_eq!(state.pending_switch.as_deref(), Some("qwen3.8"));
        state.finish_command(Some("boom".to_string()));
        assert!(!state.busy);
        assert_eq!(state.pending_switch, None);
        assert_eq!(state.last_error.as_deref(), Some("boom"));
        state.finish_command(None);
        assert_eq!(state.last_error, None);
    }

    #[test]
    fn the_pending_queue_holds_one_change_per_key() {
        let mut state = UiState::default();
        state.queue_change(change("a", "1"));
        state.queue_change(change("b", "2"));
        state.queue_change(change("a", "3"));
        assert_eq!(state.pending_changes.len(), 2);
        assert_eq!(state.pending_value("a").as_deref(), Some("3"));
        assert_eq!(state.pending_value("missing"), None);
        let batch = state.take_changes();
        assert_eq!(batch.len(), 2);
        assert_eq!(state.pending_changes.len(), 0);
        assert_eq!(state.pending_value("a"), None);
    }

    #[test]
    fn the_npu_selection_queues_under_its_own_key_and_labels_the_off_word() {
        let mut state = UiState::default();
        state.queue_npu_selection("NPU", "asr,tts".to_string(), Locale::English);
        assert_eq!(state.pending_value(NPU_KEY).as_deref(), Some("asr,tts"));
        assert_eq!(state.pending_changes[0].label, "NPU → asr,tts");
        state.queue_npu_selection("NPU", String::new(), Locale::English);
        assert_eq!(state.pending_changes.len(), 1);
        assert_eq!(state.pending_changes[0].label, "NPU → off");
        assert_eq!(state.pending_value(NPU_KEY).as_deref(), Some(""));
    }

    #[test]
    fn the_update_marks_land_in_the_state() {
        let mut state = UiState::default();
        assert!(!state.update_done("server"));
        state.mark_update_done("server");
        assert!(state.update_done("server"));
    }

    #[test]
    fn the_panel_toggle_flips_the_forced_column_state() {
        let mut state = UiState::default();
        assert!(!state.forced_panels);
        assert!(state.toggle_panels());
        assert!(state.forced_panels);
        assert!(!state.toggle_panels());
    }

    #[gpui::test]
    fn a_snapshot_event_replaces_the_state_and_an_error_marks_it_stale(cx: &gpui::TestAppContext) {
        let (tx, _rx) = mpsc::channel(1);
        cx.update(|cx| {
            let view = cx.new(|_| CenterView::new(tx));
            let stale = view.update(cx, |view, cx| {
                view.apply(
                    Event::Snapshot(Err("the engine did not answer".to_string())),
                    cx
                );
                (view.ui.stale, view.snapshot.is_none())
            });
            assert!(stale.0);
            assert!(stale.1);
            let recovered = view.update(cx, |view, cx| {
                view.apply(
                    Event::Snapshot(Ok(Arc::new(crate::snapshot::fixture()))),
                    cx
                );
                (view.ui.stale, view.snapshot.is_some())
            });
            assert!(!recovered.0);
            assert!(recovered.1);
            let finished = view.update(cx, |view, cx| {
                view.apply(Event::Command(Some("stop failed".to_string())), cx);
                view.ui.busy = true;
                view.apply(Event::Command(None), cx);
                (view.ui.busy, view.ui.last_error.is_none())
            });
            assert!(!finished.0, "the outcome releases the busy gate");
            assert!(finished.1, "a success clears the error banner");
        });
    }

    #[test]
    fn the_updates_done_set_keeps_its_rows_across_reads() {
        let mut state = UiState::default();
        state.mark_update_done("checkpoint");
        let snapshot: HashSet<String> = state.updates_done.clone();
        assert_eq!(snapshot.len(), 1);
    }
}
