// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! The kernel the engine needs, and the kernel parameters it asks for.

/// The kernel the wrapper needs, major and minor.
pub const MINIMUM_KERNEL: (u32, u32) = (7, 0);

/// The kernel parameter that passes the accelerator through the IOMMU.
pub const PARAM_IOMMU: &str = "iommu.passthrough=1";
/// The kernel parameter that hides the accelerator from its driver.
pub const PARAM_IOMMU_OFF: &str = "amd_iommu=off";
/// The kernel parameter that caps the TTM pool at 120 GiB on a 128 GB machine.
pub const PARAM_TTM: &str = "ttm.pages_limit=31457280";
/// The kernel parameter that sizes the GTT window at 120 GiB.
pub const PARAM_GTT_SIZE: &str = "amdgpu.gttsize=122880";

/// The kernel parameters the machine report reads from the command line.
///
/// The passthrough reaches the kernel in three spellings, and every one of
/// them means the same to the engine, so all three are read.
pub const KERNEL_PARAMETERS: [&str; 6] = [
    PARAM_IOMMU,
    "iommu=pt",
    "iommu=passthrough",
    "amd_iommu",
    "ttm.pages_limit",
    "amdgpu.gttsize",
];

/// Whether one kernel parameter passes the accelerator through the IOMMU.
#[must_use]
pub fn is_passthrough(parameter: &str) -> bool {
    parameter.starts_with(PARAM_IOMMU)
        || parameter.starts_with("iommu=pt")
        || parameter.starts_with("iommu=passthrough")
}

/// Whether the kernel command line carries the argument that hides the NPU.
///
/// The argument counts only as a whole token, so a parameter that merely
/// carries the text inside it does not answer.
#[must_use]
pub fn cmdline_hides_npu(cmdline: &str) -> bool {
    cmdline
        .split_whitespace()
        .any(|token| token.starts_with(PARAM_IOMMU_OFF))
}

/// Whether the kernel command line passes the accelerator through the IOMMU.
///
/// The parameter counts only as a whole token, so a parameter that merely
/// carries the text inside it does not answer.
#[must_use]
pub fn cmdline_has_passthrough(cmdline: &str) -> bool {
    cmdline.split_whitespace().any(is_passthrough)
}

/// Whether the kernel command line caps the TTM pool.
///
/// The parameter counts only as a whole token, so a parameter that merely
/// carries the text inside it does not answer.
#[must_use]
pub fn cmdline_has_ttm(cmdline: &str) -> bool {
    cmdline
        .split_whitespace()
        .any(|token| token.starts_with("ttm.pages_limit="))
}

/// Whether the kernel command line sizes the GTT window.
///
/// The parameter counts only as a whole token, so a parameter that merely
/// carries the text inside it does not answer.
#[must_use]
pub fn cmdline_has_gtt(cmdline: &str) -> bool {
    cmdline
        .split_whitespace()
        .any(|token| token.starts_with("amdgpu.gttsize="))
}

/// Whether a kernel version meets the minimum the engine needs.
///
/// # Arguments
///
/// * `major` — the major number of the kernel release.
/// * `minor` — the minor number of the kernel release.
#[must_use]
pub const fn kernel_ok(major: u32, minor: u32) -> bool {
    major > MINIMUM_KERNEL.0 || (major == MINIMUM_KERNEL.0 && minor >= MINIMUM_KERNEL.1)
}

/// The version of a kernel release.
///
/// # Arguments
///
/// * `release` — the release the kernel reports, for example `7.0.0-rc5`.
///
/// # Returns
///
/// The major and the minor number, when the release carries them.
/// The major and minor of a kernel release string like `7.1.2-1-foo`.
#[must_use]
pub fn kernel_version(release: &str) -> Option<(u32, u32)> {
    let mut parts = release.split('.');
    let major = parts.next()?.parse::<u32>().ok()?;
    let minor = parts.next()?.split('-').next()?.parse::<u32>().ok()?;
    Some((major, minor))
}

#[cfg(test)]
mod tests {
    use super::{
        MINIMUM_KERNEL, cmdline_has_gtt, cmdline_has_passthrough, cmdline_has_ttm,
        cmdline_hides_npu, is_passthrough, kernel_ok,
    };

    #[test]
    fn every_passthrough_spelling_is_understood() {
        assert!(is_passthrough("iommu.passthrough=1"));
        assert!(is_passthrough("iommu=pt"));
        assert!(is_passthrough("iommu=passthrough"));
        assert!(!is_passthrough("iommu.passthrough=0"));
        assert!(!is_passthrough("amd_iommu=off"));
    }

    #[test]
    fn the_hiding_argument_counts_only_as_a_whole_token() {
        assert!(cmdline_hides_npu("amd_iommu=off"));
        assert!(cmdline_hides_npu("ro quiet amd_iommu=off splash"));
        assert!(!cmdline_hides_npu("ro quiet"));
        assert!(!cmdline_hides_npu("iommu.passthrough=1"));
        assert!(!cmdline_hides_npu("notamd_iommu=off"));
    }

    #[test]
    fn the_param_helpers_read_every_recommended_parameter() {
        let full = "quiet splash iommu.passthrough=1 ttm.pages_limit=31457280 \
                    amdgpu.gttsize=122880";
        assert!(!cmdline_hides_npu(full));
        assert!(cmdline_has_passthrough(full));
        assert!(cmdline_has_ttm(full));
        assert!(cmdline_has_gtt(full));

        let hidden = "amd_iommu=off iommu.passthrough=1";
        assert!(cmdline_hides_npu(hidden));
        assert!(cmdline_has_passthrough(hidden));
        assert!(!cmdline_has_ttm(hidden));
        assert!(!cmdline_has_gtt(hidden));

        assert!(!cmdline_has_passthrough(""));
        assert!(!cmdline_has_ttm(""));
        assert!(!cmdline_has_gtt(""));
    }

    #[test]
    fn the_kernel_check_matches_the_minimum() {
        let (minimum_major, minimum_minor) = MINIMUM_KERNEL;
        assert!(kernel_ok(minimum_major, minimum_minor));
        assert!(kernel_ok(minimum_major + 1, 0));
        assert!(kernel_ok(minimum_major, minimum_minor + 1));
        assert!(!kernel_ok(minimum_major - 1, u32::MAX));
    }
}
