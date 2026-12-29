//! Manual updates without a UAC prompt. The hourly `WinRust-update` scheduled task is disabled:
//! install/update never creates it and stops/deletes any existing copy; only a check the user
//! starts (or explicitly approves) downloads anything.
//! It reads the latest release's signed manifest (manifest.rs), downloads only the exes whose hash differs from the
//! installed copy, checks each against the manifest and swaps it in. Nothing new is installed and no setting is changed:
//! only files already installed for this user get replaced.
//!
//! A running exe cannot be overwritten but can be renamed: the old one becomes `<name>.exe.old` (deleted on the next run)
//! and the new one is used from the program's next start (sign-in, reboot, or when rs-shell restarts it).
use crate::*;
mod engine;
mod manifest;
mod schedule;
mod swap;
use engine::{ReleaseConfig, ReleaseTransport, apply_targets, check_release, combine_outcomes, available_version, needs_update, place_own};
use i18n::install::{ARP_KEY as ARP, LEGACY_ARP_KEY, autoupdate_enabled, home, self_exe, version_file};
use manifest::{marker_outdated, sha256_hex, ver};

/// The owner's ed25519 public key (`winrust-sign keygen`). The private half never enters the repository.
const KEY: &str = include_str!("../../update-key.pub");
pub(crate) const BASE: &str = i18n::install::RELEASE_BASE;
const TASK: &str = "WinRust-update";
const UPDATER_LNK: &str = "WinRust Updater";

mod apply;
mod locks;
mod settings;
mod release_targets;
mod stage2;
mod watch;

use apply::*;
use locks::*;
use settings::*;
use release_targets::*;
use stage2::*;
use watch::*;

pub(crate) use apply::{autoupdate, autoupdate_apply};
pub(crate) use settings::{
    manual_check, probe_latest, set_autoupdate, set_notify_only, sync_updater_presence,
    sync_version_markers, tracked_version, updater_sync,
};
pub(crate) use release_targets::StaleCheck;
pub(crate) use watch::{
    NEWER, autoupdate_watch, current, internet_online, look_for_update, NOTIFY_SUPPRESSED,
};
