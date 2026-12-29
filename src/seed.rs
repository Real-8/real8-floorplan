// SPDX-FileCopyrightText: Copyright Logically Magic Inc. <hello@logicallymagic.com>
// SPDX-FileCopyrightText: Copyright Hamid Jahanzad <Hamid@Jahanzad.com>
// SPDX-FileCopyrightText: Copyright Contributors to the Real8:Floorplan
// SPDX-License-Identifier: Apache-2.0

//! Deployment detector profile (`DESIGN.md` §3 - configuration).
//!
//! A detection model is a registry row: its code, family, label set, recorded
//! metrics and the storage key of its artifact. A deployment loads its
//! profile through the operator surface; a re-trained model is another profile
//! row, never a release. The seed file is data: [`SEED_PROFILE`] is compiled
//! in so an operator can apply it from a fresh environment, and the apply is
//! idempotent so a later operator edit survives a re-seed.

use serde::{Deserialize, Serialize};

/// The embedded deployment detector profile.
pub const SEED_PROFILE: &str = include_str!("../seed/profile.json");

/// One detector in the deployment profile.
#[derive(Debug, Clone, Deserialize, Serialize, PartialEq)]
pub struct SeedDetector {
    /// Stable detector code.
    pub code: String,
    /// Model family the detector belongs to.
    pub model_family: String,
    /// Mean average precision recorded for the model.
    pub average_precision: f64,
    /// Storage key of the model artifact.
    pub model_object_key: String,
    /// Labels the detector can report.
    pub labels: Vec<String>,
}

/// The deployment detector profile.
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct SeedProfile {
    /// Detector rows.
    pub detectors: Vec<SeedDetector>,
}

/// Parse one profile document.
///
/// # Errors
/// Returns a message when the document does not decode, a code repeats, a
/// label set is empty, or a label repeats within one detector.
pub fn parse(json: &str) -> Result<SeedProfile, String> {
    let profile: SeedProfile =
        serde_json::from_str(json).map_err(|error| format!("invalid detector profile: {error}"))?;
    if profile.detectors.is_empty() {
        return Err("detector profile: no detectors".into());
    }
    let mut codes = std::collections::BTreeSet::new();
    for detector in &profile.detectors {
        if detector.code.trim().is_empty() {
            return Err("detector profile: every detector needs a code".into());
        }
        if !codes.insert(detector.code.clone()) {
            return Err(format!(
                "detector profile: detector '{}' repeats",
                detector.code
            ));
        }
        if detector.labels.is_empty() {
            return Err(format!(
                "detector profile: detector '{}' needs at least one label",
                detector.code
            ));
        }
        let mut labels = std::collections::BTreeSet::new();
        for label in &detector.labels {
            let label = label.trim();
            if label.is_empty() {
                return Err(format!(
                    "detector profile: detector '{}' has an empty label",
                    detector.code
                ));
            }
            if !labels.insert(label.to_string()) {
                return Err(format!(
                    "detector profile: detector '{}' repeats label '{label}'",
                    detector.code
                ));
            }
        }
    }
    Ok(profile)
}

/// Parse the embedded deployment profile.
///
/// # Errors
/// Returns a message when the embedded profile is not valid.
pub fn profile() -> Result<SeedProfile, String> {
    parse(SEED_PROFILE)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_embedded_profile_parses() {
        let profile = profile().expect("embedded profile is valid");
        assert!(!profile.detectors.is_empty());
        assert!(profile.detectors.iter().all(|d| !d.labels.is_empty()));
    }

    #[test]
    fn a_detector_without_labels_is_refused() {
        let json = r#"{"detectors":[{"code":"x","model_family":"y","average_precision":0.1,"model_object_key":"k","labels":[]}]}"#;
        assert!(parse(json).is_err());
    }

    #[test]
    fn a_repeated_code_is_refused() {
        let json = r#"{"detectors":[
            {"code":"x","model_family":"y","average_precision":0.1,"model_object_key":"k","labels":["a"]},
            {"code":"x","model_family":"y","average_precision":0.1,"model_object_key":"k","labels":["a"]}
        ]}"#;
        assert!(parse(json).is_err());
    }
}
