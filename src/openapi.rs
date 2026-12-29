// SPDX-FileCopyrightText: Copyright Logically Magic Inc. <hello@logicallymagic.com>
// SPDX-FileCopyrightText: Copyright Hamid Jahanzad <Hamid@Jahanzad.com>
// SPDX-FileCopyrightText: Copyright Contributors to the Real8:Floorplan
// SPDX-License-Identifier: Apache-2.0

//! OpenAPI document for Real8:Floorplan.

use crate::admin_ui;
use crate::handlers;
use utoipa::OpenApi;

/// The floorplan service's HTTP contract.
#[derive(OpenApi)]
#[openapi(
    paths(
        handlers::health,
        handlers::list_detectors,
        handlers::register_detector,
        handlers::list_designs,
        handlers::get_design,
        handlers::upsert_design,
        handlers::list_detections,
        handlers::record_detection,
        handlers::detect_objects,
        admin_ui::get_admin_ui,
        admin_ui::admin_overview,
        admin_ui::admin_detectors,
        admin_ui::admin_register_detector,
        admin_ui::admin_seed_detectors,
        admin_ui::admin_designs,
        admin_ui::admin_detections,
        admin_ui::admin_settings,
    ),
    components(schemas(
        handlers::HealthBuild,
        handlers::DetectorView,
        handlers::DetectorBody,
        handlers::DesignView,
        handlers::DesignBody,
        handlers::DetectionView,
        handlers::DetectionBody,
        handlers::DetectedObject,
        handlers::DetectBody,
        handlers::DetectResult,
    )),
    tags(
        (name = "floorplan", description = "Real8:Floorplan - detection model registry and detections"),
        (name = "meta", description = "Liveness"),
        (name = "admin-ui", description = "SDUI admin UI"),
    )
)]
pub struct FloorplanOpenApi;
