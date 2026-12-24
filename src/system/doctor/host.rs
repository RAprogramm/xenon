// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The numbers the host has to meet: the kernel release, the graphics
//! target, the resident memory, and the floor it clears.

use super::{
    budget::{Resident, floor_gib, floor_overrun, resident_set},
    check::Check
};
use crate::{
    config::Config,
    model_catalog::info,
    registry::{local::load, npu::npu_models},
    server::{last_used_model, last_used_name},
    system::machine::memory,
    weights::gibibytes_f64
};

/// `6.18.4-cachyos` → `(6, 18, 4)`.
#[must_use]
pub fn parse_release(release: &str) -> Option<(u32, u32, u32)> {
    let core = release.split(['-', '+']).next()?;
    let mut parts = core.split('.');
    let major = parts.next()?.parse().ok()?;
    let minor = parts.next()?.parse().ok()?;
    let patch = parts.next().unwrap_or("0").parse().ok()?;
    Some((major, minor, patch))
}

/// The `gfx_target_version` the Strix Halo GPU reports.
pub const GFX_TARGET: u64 = 110_501;

/// The big model the machine records as its own, weighed from the catalogs.
///
/// The record names a registry key or an added model: the stock one weighs
/// what its catalog page says, the added one the weights it publishes.
#[must_use]
pub fn recorded_resident() -> Option<Resident> {
    if let Some(key) = last_used_model() {
        return info(key.as_str()).map(|entry| Resident {
            name: entry.name.to_string(),
            gib:  entry.gib
        });
    }
    let name = last_used_name()?;
    let entry = load()
        .ok()?
        .into_iter()
        .find(|local| local.model.key == name)?;
    Some(Resident {
        name: entry.model.key.clone(),
        gib:  gibibytes_f64(entry.model.total_bytes())
    })
}

/// The host-memory floor: the models that would load must keep it free.
///
/// The big model is the one the machine records as its own — the model the
/// next `xenon model use` without a name loads — resolved through the catalogs.
pub fn check_host_floor(config: Option<&Config>) -> Check {
    let Some(config) = config else {
        return Check::ok(
            "Host floor",
            "no settings loaded — the floor is not weighed"
        );
    };
    if config.halogen_npu_host_floor_gib == Some(0) {
        return Check::ok(
            "Host floor",
            "the floor is off: HALOGEN_NPU_HOST_FLOOR_GIB is 0"
        );
    }
    if npu_models(config).is_none() {
        return Check::ok(
            "Host floor",
            "no NPU models named — the floor does not apply"
        );
    }
    let free = gibibytes_f64(memory().available);
    if free <= 0.0 {
        return Check::warn("Host floor", "the host memory does not read");
    }
    let floor = floor_gib(config);
    let items = resident_set(config, recorded_resident());
    match floor_overrun(&items, floor, free) {
        None => Check::ok(
            "Host floor",
            format!(
                "~{:.1} GiB of models against {:.1} GiB free — the floor keeps {floor:.0} GiB",
                items.iter().map(|item| item.gib).sum::<f64>(),
                free
            )
        ),
        Some(overrun) => Check::fail(
            "Host floor",
            format!(
                "the models that would load cross the floor — needed ~{needed:.1} GiB, {free:.1} GiB free, floor {floor:.0} GiB: {cross} cross",
                needed = overrun.needed_gib,
                free = overrun.free_gib,
                floor = overrun.floor_gib,
                cross = overrun
                    .crosses
                    .iter()
                    .map(|item| item.name.as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            )
        )
    }
}
