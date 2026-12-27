// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The doctor: the host checks a start depends on, in one pass.
//!
//! The checks come from the upstream documentation and were verified live on
//! the reference machine: the kernel floor for gfx1151 with KFD's shared
//! virtual memory, the GPU firmware, the BIOS memory carve-out, the GTT
//! state, the memlock limit, the IOMMU switch, the NPU device and its
//! fabric-clock unit, and the client settings.

mod budget;
mod context;
mod loom;
mod weights;

pub use budget::{Overrun, Resident, floor_gib, floor_overrun, resident_set};

impl Check {
    fn new(level: Level, name: &str, detail: String) -> Self {
        Self {
            name: name.to_string(),
            level,
            detail
        }
    }

    #[must_use]
    pub fn ok(name: &str, detail: impl Into<String>) -> Self {
        Self::new(Level::Ok, name, detail.into())
    }

    #[must_use]
    pub fn warn(name: &str, detail: impl Into<String>) -> Self {
        Self::new(Level::Warn, name, detail.into())
    }

    #[must_use]
    pub fn fail(name: &str, detail: impl Into<String>) -> Self {
        Self::new(Level::Fail, name, detail.into())
    }
}

#[cfg(test)]
mod tests {
    use host::parse_release;

    use super::*;

    fn resident(name: &str, gib: f64) -> Resident {
        Resident {
            name: name.to_string(),
            gib
        }
    }

    #[test]
    fn the_over_budget_serve_is_refused_with_names_and_figures() {
        let items = vec![
            resident("main", 10.0),
            resident("first", 10.0),
            resident("second", 10.0),
        ];
        let overrun = floor_overrun(&items, 4.0, 20.0).expect("the set crosses");
        assert_eq!(overrun.needed_gib, 30.0);
        assert_eq!(overrun.free_gib, 20.0);
        assert_eq!(overrun.floor_gib, 4.0);
        let crosses: Vec<&str> = overrun
            .crosses
            .iter()
            .map(|item| item.name.as_str())
            .collect();
        assert_eq!(crosses, ["first", "second"]);
        let refusal = overrun.refusal();
        assert!(refusal.contains("first (10.0 GiB)"));
        assert!(refusal.contains("second (10.0 GiB)"));
        assert!(refusal.contains("Needed: ~30.0 GiB"));
        assert!(refusal.contains("Free: 20.0 GiB"));
        assert!(refusal.contains("Floor: 4 GiB"));
        assert!(refusal.contains("503 host_memory"));
        assert!(refusal.contains("xenon config set HALOGEN_NPU_MODELS"));
    }

    /// # Notes
    ///
    /// - The boundary: the free memory keeps exactly the floor after the load.
    #[test]
    fn the_under_budget_serve_proceeds() {
        let items = vec![resident("main", 10.0), resident("small", 10.0)];
        assert!(floor_overrun(&items, 4.0, 100.0).is_none());
        assert!(floor_overrun(&items, 4.0, 24.0).is_none());
        assert!(floor_overrun(&items, 4.0, 23.5).is_some());
    }

    #[test]
    fn an_empty_set_never_crosses() {
        assert!(floor_overrun(&[], 4.0, 0.5).is_none());
    }

    #[test]
    fn the_release_parses_with_a_suffix() {
        assert_eq!(parse_release("7.3.9-2-cachyos"), Some((7, 3, 9)));
        assert_eq!(parse_release("6.18.4"), Some((6, 18, 4)));
        assert_eq!(parse_release("6.18"), Some((6, 18, 0)));
        assert_eq!(parse_release("cachyos"), None);
    }

    #[test]
    fn the_floor_compares_by_parts() {
        assert!((7, 3, 9) >= (6, 18, 4));
        assert!((6, 18, 3) < (6, 18, 4));
    }

    #[test]
    fn the_cwsr_formula_holds_for_the_reference_machine() {
        let cwsr = 19_185_664_u64;
        let ctl = 16_384_u64;
        let simd = 80_u64;
        assert_eq!(ctl + (simd / 2) * 479_232, cwsr);
    }

    #[test]
    fn the_svm_bit_lives_in_the_reference_capability() {
        let capability = 671_326_848_u64;
        assert!(capability & 0x0800_0000 != 0);
    }
}

mod check;
mod host;
mod report;

pub use check::{Check, any_failed, run};
pub use report::Level;
