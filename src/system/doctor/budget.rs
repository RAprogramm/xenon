// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The host-memory budget: the floor the server keeps free, the residents
//! that weigh it down, and the overrun the floor names.

use crate::{
    config::Config,
    model_catalog::info,
    registry::npu::{model_size_gib, npu_models}
};

/// The host-memory floor the server keeps free when the configuration names
/// none: the upstream default of `HALOGEN_NPU_HOST_FLOOR_GIB`.
const HOST_FLOOR_DEFAULT_GIB: u64 = 4;

/// The host-memory floor the configuration names, in gibibytes.
#[must_use]
pub fn floor_gib(config: &Config) -> f64 {
    let floor = config
        .halogen_npu_host_floor_gib
        .unwrap_or(HOST_FLOOR_DEFAULT_GIB);
    f64::from(u32::try_from(floor).unwrap_or(u32::MAX))
}

/// One model the host-memory floor weighs.
#[derive(Debug, Clone, PartialEq)]
pub struct Resident {
    /// The name the refusal carries.
    pub name: String,
    /// The host memory the model takes once in use, in GiB.
    pub gib:  f64
}

/// The figures of a serve that crosses the host-memory floor.
#[derive(Debug, Clone, PartialEq)]
pub struct Overrun {
    /// The models that cross the line, in load order.
    pub crosses:    Vec<Resident>,
    /// The host memory the models that would load take, in GiB.
    pub needed_gib: f64,
    /// The host memory free when the serve is weighed, in GiB.
    pub free_gib:   f64,
    /// The floor the server keeps free, in GiB.
    pub floor_gib:  f64
}

impl Overrun {
    /// The refusal, one line per figure.
    #[must_use]
    pub fn refusal(&self) -> String {
        let crosses = self
            .crosses
            .iter()
            .map(|item| format!("{} ({:.1} GiB)", item.name, item.gib))
            .collect::<Vec<String>>()
            .join(", ");
        format!(
            "The serve is refused: the models that would load cross the host-memory floor.\n\
             Needed: ~{needed:.1} GiB of host memory.\n\
             Free: {free:.1} GiB of host memory.\n\
             Floor: {floor:.0} GiB the server keeps free — past the floor a request answers 503 host_memory.\n\
             The models that cross: {crosses}.\n\
             Name fewer models: xenon config set HALOGEN_NPU_MODELS <names>.",
            needed = self.needed_gib,
            free = self.free_gib,
            floor = self.floor_gib
        )
    }
}

/// Weigh the models a serve loads against the host memory the floor reserves.
///
/// The models load in order and each takes its share of host memory. The
/// serve crosses the line when the free memory minus the loaded share drops
/// under the floor: the server then answers 503 `host_memory` instead of the
/// host running out of memory. The models from the first crossing on are the
/// ones that cross.
///
/// # Arguments
///
/// * `items` — the models that would load, in load order.
/// * `floor_gib` — the host memory the floor reserves, in GiB.
/// * `free_gib` — the host memory free now, in GiB.
///
/// # Returns
///
/// `None` when the set fits: the free memory keeps the floor after every
/// load. `Some` with the figures when the serve crosses.
#[must_use]
pub fn floor_overrun(items: &[Resident], floor_gib: f64, free_gib: f64) -> Option<Overrun> {
    if items.is_empty() {
        return None;
    }
    let needed_gib: f64 = items.iter().map(|item| item.gib).sum();
    if free_gib - needed_gib >= floor_gib {
        return None;
    }
    let mut taken = 0.0;
    let crosses = items
        .iter()
        .filter_map(|item| {
            taken += item.gib;
            (free_gib - taken < floor_gib).then(|| Resident {
                name: item.name.clone(),
                gib:  item.gib
            })
        })
        .collect();
    Some(Overrun {
        crosses,
        needed_gib,
        free_gib,
        floor_gib
    })
}

/// The models a serve loads: the big model and the NPU set the
/// configuration names.
///
/// The floor weighs the set only when the configuration names NPU models:
/// the NPU engine runs on them. A name the catalog does not know
/// contributes the size its files take on disk.
#[must_use]
pub fn resident_set(config: &Config, main: Option<Resident>) -> Vec<Resident> {
    let Some(named) = npu_models(config) else {
        return Vec::new();
    };
    let mut items = main.into_iter().collect::<Vec<Resident>>();
    for name in named
        .split(',')
        .map(str::trim)
        .filter(|name| !name.is_empty())
    {
        let Some(gib) = info(name)
            .map(|entry| entry.gib)
            .or_else(|| model_size_gib(name))
        else {
            continue;
        };
        items.push(Resident {
            name: (*name).to_string(),
            gib
        });
    }
    items
}
