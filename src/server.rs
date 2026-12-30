// SPDX-FileCopyrightText: Copyright Logically Magic Inc. <hello@logicallymagic.com>
// SPDX-FileCopyrightText: Copyright Hamid Jahanzad <Hamid@Jahanzad.com>
// SPDX-FileCopyrightText: Copyright Contributors to the Real8:Floorplan
// SPDX-License-Identifier: Apache-2.0

//! Axum server setup for Real8:Floorplan - state binding and routes (`DESIGN.md` §4).

use crate::handlers::{self, AppState};
use axum::routing::{get, post};

/// Build the floorplan service state from the shell core.
pub async fn build_state(core: sentin8::shell::ServiceCore) -> anyhow::Result<AppState> {
    let config = crate::config::FloorplanConfig::from_env();
    let workload_registry = match sentin8::auth::workload_registry::WorkloadMap::boot_load(
        "real8:floorplan",
    )
    .await
    {
        Ok(map) => map,
        Err(error) => {
            tracing::warn!(%error, "floorplan: workload registry map unavailable at boot - certificate fallback fails closed");
            sentin8::auth::workload_registry::WorkloadMap::boot_load_empty("real8:floorplan")
        }
    };
    Ok(AppState {
        config: std::sync::Arc::new(config),
        pool: core.pool.clone(),
        policy: core.admin.policy.clone(),
        workload_registry,
    })
}

/// Add floorplan routes onto the shell router.
pub fn routes(router: axum::Router<AppState>) -> axum::Router<AppState> {
    router
        .route("/v1/health", get(handlers::health))
        .route(
            "/v1/designs",
            get(handlers::list_designs).post(handlers::upsert_design),
        )
        .route("/v1/designs/{id}", get(handlers::get_design))
        .route(
            "/v1/detections",
            get(handlers::list_detections).post(handlers::record_detection),
        )
        .route("/v1/detections/detect", post(handlers::detect_objects))
        .route(
            "/v1/detectors",
            get(handlers::list_detectors).post(handlers::register_detector),
        )
        // Operator surface (SDUI, DESIGN.md §4)
        .route("/v1/admin/ui/{*page}", get(crate::admin_ui::get_admin_ui))
        .route("/v1/admin/overview", get(crate::admin_ui::admin_overview))
        .route(
            "/v1/admin/detectors",
            get(crate::admin_ui::admin_detectors).post(crate::admin_ui::admin_register_detector),
        )
        .route(
            "/v1/admin/detectors/seed",
            post(crate::admin_ui::admin_seed_detectors),
        )
        .route("/v1/admin/designs", get(crate::admin_ui::admin_designs))
        .route(
            "/v1/admin/detections",
            get(crate::admin_ui::admin_detections),
        )
        .route("/v1/admin/settings", get(crate::admin_ui::admin_settings))
}
