// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! The hardware column: the three device cards with their load
//! sparklines and stat pairs, and the memory panel below them.

use gpui::{IntoElement, ParentElement, Styled, div};

use crate::{
    snapshot::Snapshot,
    strings::{Locale, t_in},
    theme::COLUMN_GAP,
    views::Scale,
    widgets::fmt
};

pub mod cards;
pub mod memory;

use cards::{DeviceCard, count, gpu_stat_values};
use memory::memory_panel;

/// The number of samples the load history keeps.
const HISTORY_LEN: usize = 30;

/// The load history of one metric: the newest `HISTORY_LEN` samples,
/// the oldest dropped past the window.
#[derive(Debug, Default)]
pub struct History {
    samples: Vec<f64>
}

impl History {
    /// The history every card without samples shares.
    pub const EMPTY: Self = Self {
        samples: Vec::new()
    };

    /// An empty history.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Appends one sample, dropping the oldest past the window.
    pub fn push(&mut self, sample: f64) {
        if self.samples.len() == HISTORY_LEN {
            self.samples.remove(0);
        }
        self.samples.push(sample);
    }

    /// The samples, oldest first.
    #[must_use]
    pub fn values(&self) -> &[f64] {
        &self.samples
    }

    /// The values the sparkline draws: a flat baseline while the metric
    /// carries no samples.
    #[must_use]
    pub fn spark_values(&self) -> Vec<f64> {
        if self.samples.is_empty() {
            vec![0.0; HISTORY_LEN]
        } else {
            self.samples.clone()
        }
    }
}

/// The CPU card's stat trio: clock from cpufreq, power stays an em dash
/// (no sensor on this host), temperature from the k10temp hwmon.
fn cpu_stat_values(s: &Snapshot, locale: Locale) -> [String; 3] {
    let dash = "—".to_string();
    [
        s.cpu_clock.map_or_else(
            || dash.clone(),
            |value| format!("{} {}", fmt(value, 0), t_in("unit.mhz", locale))
        ),
        dash.clone(),
        s.cpu_temp.map_or_else(
            || dash.clone(),
            |value| format!("{} {}", fmt(value, 0), t_in("unit.c", locale))
        )
    ]
}

/// The hardware column: the three device cards and the memory panel.
///
/// The GPU card reads its load from the shared telemetry history; the
/// NPU and CPU cards carry no load source on this kernel and draw the
/// flat baseline with dashes until one exists. The column takes its
/// width from the body row's weights and every metric from the density
/// the window asks for.
#[must_use]
pub fn hardware_column(
    s: &Snapshot,
    gpu_load: &History,
    cpu_load: &History,
    locale: Locale,
    compact: bool,
    sc: Scale
) -> impl IntoElement {
    let th = s.theme;
    let gpu = s.machine.gpu.as_ref();
    let npu = s.machine.npu.as_ref();
    let telemetry = s.gpu.as_ref();
    let gpu_busy = telemetry
        .and_then(|card| card.busy)
        .or_else(|| gpu_load.values().last().copied());
    let gpu_spec = gpu.map_or_else(|| "—".to_string(), |info| info.name.clone());
    let npu_spec = npu.map_or_else(
        || "—".to_string(),
        |info| format!("{} · {}", info.driver, t_in("spec.npu.note", locale))
    );
    let cores = s.machine.cpu.threads / 2;
    let cpu_spec = t_in("spec.cpu", locale)
        .replace("%model%", &s.machine.cpu.model)
        .replace("%cores%", &fmt(count(cores), 0))
        .replace("%threads%", &fmt(count(s.machine.cpu.threads), 0));
    let npu_models = s
        .fleet
        .iter()
        .filter(|model| {
            model.device == xenon::model_catalog::Device::Npu
                && model.state == xenon::fleet::FleetState::Installed
        })
        .count();
    let clock_label = t_in("stat.clock", locale);
    let power_label = t_in("stat.power", locale);
    let temp_label = t_in("stat.temp", locale);
    let models_label = t_in("stat.models", locale);
    let mut gpu_values = gpu_stat_values(telemetry, locale);
    gpu_values[0] = s.gpu_clock.map_or_else(
        || "—".to_string(),
        |value| format!("{} {}", fmt(value, 0), t_in("unit.mhz", locale))
    );
    let gpu_stats = [
        (clock_label.as_str(), gpu_values[0].clone()),
        (power_label.as_str(), gpu_values[1].clone()),
        (temp_label.as_str(), gpu_values[2].clone())
    ];
    let dash = "—".to_string();
    let npu_stats = [
        (models_label.as_str(), fmt(count(npu_models), 0)),
        (power_label.as_str(), dash.clone()),
        (temp_label.as_str(), dash)
    ];
    let cpu_values = cpu_stat_values(s, locale);
    let cpu_stats = [
        (clock_label.as_str(), cpu_values[0].clone()),
        (power_label.as_str(), cpu_values[1].clone()),
        (temp_label.as_str(), cpu_values[2].clone())
    ];
    let gap = if compact {
        sc.px(8.0)
    } else {
        sc.px(f32::from(COLUMN_GAP))
    };
    div()
        .flex()
        .flex_col()
        .gap(gap)
        .child(
            DeviceCard::new(t_in("card.gpu", locale), th.gpu, &th)
                .load(gpu_busy)
                .spec(gpu_spec)
                .history(t_in("card.gpu", locale), gpu_load)
                .stats(&gpu_stats)
                .compact(compact)
                .scale(sc)
        )
        .child(
            DeviceCard::new(t_in("card.npu", locale), th.npu, &th)
                .spec(npu_spec)
                .history(t_in("card.npu", locale), &History::EMPTY)
                .stats(&npu_stats)
                .compact(compact)
                .scale(sc)
        )
        .child(
            DeviceCard::new(t_in("card.cpu", locale), th.text, &th)
                .load(s.cpu_busy)
                .spec(cpu_spec)
                .history(t_in("card.cpu", locale), cpu_load)
                .stats(&cpu_stats)
                .compact(compact)
                .scale(sc)
        )
        .child(memory_panel(&s.mem, locale, sc, &th).flex_grow(1.0))
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_history_drops_the_oldest_past_thirty_samples() {
        let mut history = super::History::new();
        for i in 1..=31u32 {
            history.push(f64::from(i));
        }
        assert_eq!(history.values().len(), 30);
        assert_eq!(history.values().first(), Some(&2.0));
        assert_eq!(history.values().last(), Some(&31.0));
    }
}
