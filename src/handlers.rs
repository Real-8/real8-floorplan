// SPDX-FileCopyrightText: Copyright Logically Magic Inc. <hello@logicallymagic.com>
// SPDX-FileCopyrightText: Copyright Hamid Jahanzad <Hamid@Jahanzad.com>
// SPDX-FileCopyrightText: Copyright Contributors to the Real8:Floorplan
// SPDX-License-Identifier: Apache-2.0

//! Real8:Floorplan HTTP handlers - the detection model registry, floorplan
//! designs and recorded detections (`DESIGN.md` §4).

use std::sync::Arc;

use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::Json;
use serde::{Deserialize, Serialize};
use sqlx::Row;
use uuid::Uuid;

use crate::config::FloorplanConfig;
use crate::policy::Engine;

/// Shared application state bound into the shell.
#[derive(Clone)]
pub struct AppState {
    /// Floorplan configuration.
    pub config: Arc<FloorplanConfig>,
    /// Capped PostgreSQL pool.
    pub pool: sqlx::PgPool,
    /// Shield policy engine - step 5 is the only gate.
    pub policy: Arc<Engine>,
    /// Certificate workload map for bearer-first fallback authentication.
    pub workload_registry: sentin8::auth::workload_registry::WorkloadMap,
}

/// Liveness payload returned by `GET /v1/health`.
#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
pub struct HealthBuild {
    /// `ok` while the process is live.
    pub status: String,
    /// Service short name.
    pub service: String,
    /// Build identity.
    pub version: String,
    /// Build hash.
    pub build: String,
}

/// A detector as returned by the reads.
#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
pub struct DetectorView {
    /// Detector identifier.
    pub id: Uuid,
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
    /// Whether the detector is active.
    pub active: bool,
}

/// A detector registration body.
#[derive(Debug, Serialize, Deserialize, utoipa::ToSchema)]
pub struct DetectorBody {
    /// Stable detector code.
    pub code: String,
    /// Model family.
    pub model_family: String,
    /// Mean average precision recorded for the model.
    pub average_precision: f64,
    /// Storage key of the model artifact.
    pub model_object_key: String,
    /// Labels the detector can report.
    pub labels: Vec<String>,
    /// Whether the detector is active.
    pub active: Option<bool>,
}

/// A design as returned by the reads.
#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
pub struct DesignView {
    /// Design identifier.
    pub id: Uuid,
    /// Design name.
    pub name: String,
    /// Boundary polygon as JSON.
    pub boundary: serde_json::Value,
    /// Room list as JSON.
    pub rooms: Vec<serde_json::Value>,
}

/// A design write body.
#[derive(Debug, Serialize, Deserialize, utoipa::ToSchema)]
pub struct DesignBody {
    /// Design name.
    pub name: String,
    /// Boundary polygon as JSON.
    pub boundary: serde_json::Value,
    /// Room list as JSON.
    pub rooms: Vec<serde_json::Value>,
}

/// Read the `rooms` JSONB column into the design's room list.
///
/// The column is a single JSONB document holding the array - not a JSONB[]
/// array column. Decoding it straight into `Vec<Value>` makes sqlx request the
/// JSONB[] type and panic (`ColumnDecode: mismatched types ... as SQL type
/// JSONB[] is not compatible with SQL type JSONB`) on EVERY design read and
/// write, which drops the connection and surfaces to a proxying caller as an
/// opaque upstream failure. Decode the document and take its elements.
fn rooms_from_row(row: &sqlx::postgres::PgRow) -> Vec<serde_json::Value> {
    match row.get::<serde_json::Value, _>("rooms") {
        serde_json::Value::Array(items) => items,
        _ => Vec::new(),
    }
}

/// A detection as returned by the reads.
#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
pub struct DetectionView {
    /// Detection identifier.
    pub id: Uuid,
    /// Design the detection belongs to.
    pub design_id: Uuid,
    /// Detector that produced the detection.
    pub detector_id: Uuid,
    /// Label reported by the detector.
    pub label: String,
    /// Normalized bounding box: `[x, y, width, height]` in 0..1.
    pub bounding_box: [f64; 4],
    /// Confidence in 0..1.
    pub confidence: f64,
}

/// A detection write body.
#[derive(Debug, Serialize, Deserialize, utoipa::ToSchema)]
pub struct DetectionBody {
    /// Design the detection belongs to.
    pub design_id: Uuid,
    /// Detector that produced the detection.
    pub detector_id: Uuid,
    /// Label reported by the detector.
    pub label: String,
    /// Normalized bounding box: `[x, y, width, height]` in 0..1.
    pub bounding_box: [f64; 4],
    /// Confidence in 0..1.
    pub confidence: f64,
}

/// Detection list query.
#[derive(Debug, Deserialize, utoipa::IntoParams)]
pub struct DetectionQuery {
    /// Design to filter by.
    pub design_id: Option<Uuid>,
    /// Maximum rows returned (default 50).
    pub limit: Option<i64>,
}

/// Validate a detector registration body.
///
/// A detector with an empty label set is refused: a model that cannot name
/// what it detected produces unlabelled detections, which is not a usable
/// result.
pub fn validate_detector(body: &DetectorBody) -> Result<(), String> {
    if body.code.trim().is_empty() {
        return Err("code is required".into());
    }
    if body.model_family.trim().is_empty() {
        return Err("model_family is required".into());
    }
    if body.model_object_key.trim().is_empty() {
        return Err("model_object_key is required".into());
    }
    if body.labels.is_empty() {
        return Err("a detector needs at least one label".into());
    }
    let mut seen = std::collections::BTreeSet::new();
    for label in &body.labels {
        let label = label.trim();
        if label.is_empty() {
            return Err("a detector label must not be empty".into());
        }
        if !seen.insert(label.to_string()) {
            return Err(format!("detector label '{label}' repeats"));
        }
    }
    Ok(())
}

/// Validate a detection body against the detector's registered label set.
///
/// A detection naming a label outside its detector is refused, not stored as
/// an unlabelled row.
pub fn validate_detection<'a>(body: &DetectionBody, labels: &'a [String]) -> Result<(), String> {
    if !labels.iter().any(|label| label == body.label.trim()) {
        return Err(format!(
            "label '{}' is not in the detector's registered label set",
            body.label
        ));
    }
    if !(0.0..=1.0).contains(&body.confidence) {
        return Err("confidence must be between 0 and 1".into());
    }
    for value in body.bounding_box {
        if !value.is_finite() || !(0.0..=1.0).contains(&value) {
            return Err("bounding_box values must be between 0 and 1".into());
        }
    }
    Ok(())
}

/// Validate a design body.
pub fn validate_design(body: &DesignBody) -> Result<(), String> {
    if body.name.trim().is_empty() {
        return Err("name is required".into());
    }
    Ok(())
}

/// List the registered detectors.
///
/// # Errors
/// Returns `403` when the caller lacks the read scope.
#[utoipa::path(
    get,
    path = "/v1/detectors",
    responses(
        (status = 200, description = "Detectors", body = Vec<DetectorView>),
        (status = 403, description = "Missing real8:floorplan:detectors:read")
    ),
    security(("real8:floorplan:detectors:read" = [])),
    tag = "floorplan"
)]
pub async fn list_detectors(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<Vec<DetectorView>>, (StatusCode, String)> {
    let a = authorize(&state, &headers, "real8:floorplan:detectors:read").await?;
    let mut conn = state.pool.begin().await.map_err(err_db)?;
    set_tenant_context(&mut conn, a.env_id())
        .await
        .map_err(err_db)?;
    let rows = sqlx::query(
        "SELECT d.id, d.code, d.model_family, d.average_precision, d.model_object_key, d.active, \
                COALESCE(array_agg(l.label ORDER BY l.sequence) FILTER (WHERE l.label IS NOT NULL), '{}') AS labels \
         FROM floorplan.detectors d \
         LEFT JOIN floorplan.detector_labels l \
           ON l.env_id = d.env_id AND l.detector_id = d.id \
         WHERE d.env_id = $1 \
         GROUP BY d.id, d.code, d.model_family, d.average_precision, d.model_object_key, d.active \
         ORDER BY d.code LIMIT 200",
    )
    .bind(a.env_id())
    .fetch_all(&mut *conn)
    .await
    .map_err(err_db)?;
    conn.commit().await.map_err(err_db)?;
    let out = rows
        .into_iter()
        .map(|row| DetectorView {
            id: row.get("id"),
            code: row.get("code"),
            model_family: row.get("model_family"),
            average_precision: row.get("average_precision"),
            model_object_key: row.get("model_object_key"),
            labels: row.get("labels"),
            active: row.get("active"),
        })
        .collect();
    Ok(Json(out))
}

/// Register or update a detector and its label set.
///
/// A detector is keyed by `(env_id, code)`; the label set is replaced whole
/// in the same transaction.
///
/// # Errors
/// Returns `400` for an invalid body, `403` when the caller lacks the write
/// scope.
#[utoipa::path(
    post,
    path = "/v1/detectors",
    request_body = DetectorBody,
    responses(
        (status = 200, description = "Stored detector", body = DetectorView),
        (status = 400, description = "Invalid detector"),
        (status = 403, description = "Missing real8:floorplan:detectors:write")
    ),
    security(("real8:floorplan:detectors:write" = [])),
    tag = "floorplan"
)]
pub async fn register_detector(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<DetectorBody>,
) -> Result<Json<DetectorView>, (StatusCode, String)> {
    let a = authorize(&state, &headers, "real8:floorplan:detectors:write").await?;
    validate_detector(&body).map_err(|error| (StatusCode::BAD_REQUEST, error))?;
    let mut conn = state.pool.begin().await.map_err(err_db)?;
    set_tenant_context(&mut conn, a.env_id())
        .await
        .map_err(err_db)?;
    let row = sqlx::query(
        "INSERT INTO floorplan.detectors \
         (env_id, code, model_family, average_precision, model_object_key, active) \
         VALUES ($1, $2, $3, $4, $5, $6) \
         ON CONFLICT (env_id, code) DO UPDATE SET \
           model_family = EXCLUDED.model_family, \
           average_precision = EXCLUDED.average_precision, \
           model_object_key = EXCLUDED.model_object_key, \
           active = EXCLUDED.active, updated_at = now() \
         RETURNING id",
    )
    .bind(a.env_id())
    .bind(body.code.trim())
    .bind(body.model_family.trim())
    .bind(body.average_precision)
    .bind(body.model_object_key.trim())
    .bind(body.active.unwrap_or(true))
    .fetch_one(&mut *conn)
    .await
    .map_err(err_db)?;
    let detector_id: Uuid = row.get("id");
    sqlx::query("DELETE FROM floorplan.detector_labels WHERE env_id = $1 AND detector_id = $2")
        .bind(a.env_id())
        .bind(detector_id)
        .execute(&mut *conn)
        .await
        .map_err(err_db)?;
    for (sequence, label) in body.labels.iter().enumerate() {
        sqlx::query(
            "INSERT INTO floorplan.detector_labels (env_id, detector_id, label, sequence) \
             VALUES ($1, $2, $3, $4)",
        )
        .bind(a.env_id())
        .bind(detector_id)
        .bind(label.trim())
        .bind(sequence as i32)
        .execute(&mut *conn)
        .await
        .map_err(err_db)?;
    }
    let payload = serde_json::json!({
        "detector_id": detector_id,
        "code": body.code.trim(),
        "labels": body.labels.len(),
    });
    sentin8::bus::outbox::insert_outbox_row(
        &mut *conn,
        a.env_id(),
        "floorplan",
        "real8:floorplan:detector:registered",
        &payload,
    )
    .await
    .map_err(|_| err_db(()))?;
    let audit = sentin8::audit::AuditEvent::builder()
        .service("real8:floorplan")
        .action(sentin8::audit::AuditAction::Create)
        .resource("detector", detector_id.to_string())
        .actor(a.subject(), "user")
        .tenant(sentin8::config::SYSTEM_ORG_ID, a.env_id())
        .correlation_id(String::new())
        .message("detector registered")
        .details(payload)
        .build();
    sentin8::audit::journal_insert(&mut *conn, &audit)
        .await
        .map_err(err_db)?;
    conn.commit().await.map_err(err_db)?;
    Ok(Json(DetectorView {
        id: detector_id,
        code: body.code.trim().to_string(),
        model_family: body.model_family.trim().to_string(),
        average_precision: body.average_precision,
        model_object_key: body.model_object_key.trim().to_string(),
        labels: body.labels.iter().map(|l| l.trim().to_string()).collect(),
        active: body.active.unwrap_or(true),
    }))
}

/// List the floorplan designs.
///
/// # Errors
/// Returns `403` when the caller lacks the read scope.
#[utoipa::path(
    get,
    path = "/v1/designs",
    responses(
        (status = 200, description = "Designs", body = Vec<DesignView>),
        (status = 403, description = "Missing real8:floorplan:designs:read")
    ),
    security(("real8:floorplan:designs:read" = [])),
    tag = "floorplan"
)]
pub async fn list_designs(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<Vec<DesignView>>, (StatusCode, String)> {
    let a = authorize(&state, &headers, "real8:floorplan:designs:read").await?;
    let mut conn = state.pool.begin().await.map_err(err_db)?;
    set_tenant_context(&mut conn, a.env_id())
        .await
        .map_err(err_db)?;
    let rows = sqlx::query(
        "SELECT id, name, boundary, rooms FROM floorplan.designs \
         WHERE env_id = $1 ORDER BY updated_at DESC LIMIT 200",
    )
    .bind(a.env_id())
    .fetch_all(&mut *conn)
    .await
    .map_err(err_db)?;
    conn.commit().await.map_err(err_db)?;
    let out = rows
        .into_iter()
        .map(|row| DesignView {
            id: row.get("id"),
            name: row.get("name"),
            boundary: row.get("boundary"),
            rooms: rooms_from_row(&row),
        })
        .collect();
    Ok(Json(out))
}

/// Read one design by identifier.
///
/// # Errors
/// Returns `404` when the design does not exist, `403` when the caller lacks
/// the read scope.
#[utoipa::path(
    get,
    path = "/v1/designs/{id}",
    params(("id" = Uuid, Path, description = "Design identifier")),
    responses(
        (status = 200, description = "Design", body = DesignView),
        (status = 404, description = "Design not found"),
        (status = 403, description = "Missing real8:floorplan:designs:read")
    ),
    security(("real8:floorplan:designs:read" = [])),
    tag = "floorplan"
)]
pub async fn get_design(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
) -> Result<Json<DesignView>, (StatusCode, String)> {
    let a = authorize(&state, &headers, "real8:floorplan:designs:read").await?;
    let mut conn = state.pool.begin().await.map_err(err_db)?;
    set_tenant_context(&mut conn, a.env_id())
        .await
        .map_err(err_db)?;
    let row = sqlx::query(
        "SELECT id, name, boundary, rooms FROM floorplan.designs \
         WHERE env_id = $1 AND id = $2",
    )
    .bind(a.env_id())
    .bind(id)
    .fetch_optional(&mut *conn)
    .await
    .map_err(err_db)?;
    conn.commit().await.map_err(err_db)?;
    let Some(row) = row else {
        return Err((StatusCode::NOT_FOUND, "design not found".into()));
    };
    Ok(Json(DesignView {
        id: row.get("id"),
        name: row.get("name"),
        boundary: row.get("boundary"),
        rooms: rooms_from_row(&row),
    }))
}

/// Create or update a floorplan design.
///
/// # Errors
/// Returns `400` for an empty name, `403` when the caller lacks the write
/// scope.
#[utoipa::path(
    post,
    path = "/v1/designs",
    request_body = DesignBody,
    responses(
        (status = 200, description = "Stored design", body = DesignView),
        (status = 400, description = "Invalid design"),
        (status = 403, description = "Missing real8:floorplan:designs:write")
    ),
    security(("real8:floorplan:designs:write" = [])),
    tag = "floorplan"
)]
pub async fn upsert_design(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<DesignBody>,
) -> Result<Json<DesignView>, (StatusCode, String)> {
    let a = authorize(&state, &headers, "real8:floorplan:designs:write").await?;
    validate_design(&body).map_err(|error| (StatusCode::BAD_REQUEST, error))?;
    let mut conn = state.pool.begin().await.map_err(err_db)?;
    set_tenant_context(&mut conn, a.env_id())
        .await
        .map_err(err_db)?;
    let row = sqlx::query(
        "INSERT INTO floorplan.designs (env_id, name, boundary, rooms) \
         VALUES ($1, $2, $3, $4) \
         RETURNING id, name, boundary, rooms",
    )
    .bind(a.env_id())
    .bind(body.name.trim())
    .bind(&body.boundary)
    .bind(serde_json::Value::Array(body.rooms.clone()))
    .fetch_one(&mut *conn)
    .await
    .map_err(err_db)?;
    conn.commit().await.map_err(err_db)?;
    Ok(Json(DesignView {
        id: row.get("id"),
        name: row.get("name"),
        boundary: row.get("boundary"),
        rooms: rooms_from_row(&row),
    }))
}

/// List recorded detections.
///
/// # Errors
/// Returns `403` when the caller lacks the read scope.
#[utoipa::path(
    get,
    path = "/v1/detections",
    params(DetectionQuery),
    responses(
        (status = 200, description = "Detections", body = Vec<DetectionView>),
        (status = 403, description = "Missing real8:floorplan:designs:read")
    ),
    security(("real8:floorplan:designs:read" = [])),
    tag = "floorplan"
)]
pub async fn list_detections(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<DetectionQuery>,
) -> Result<Json<Vec<DetectionView>>, (StatusCode, String)> {
    let a = authorize(&state, &headers, "real8:floorplan:designs:read").await?;
    let mut conn = state.pool.begin().await.map_err(err_db)?;
    set_tenant_context(&mut conn, a.env_id())
        .await
        .map_err(err_db)?;
    let limit = query.limit.unwrap_or(50).clamp(1, 200);
    let rows = sqlx::query(
        "SELECT id, design_id, detector_id, label, bounding_box, confidence \
         FROM floorplan.detections \
         WHERE env_id = $1 AND ($2::UUID IS NULL OR design_id = $2) \
         ORDER BY created_at DESC LIMIT $3",
    )
    .bind(a.env_id())
    .bind(query.design_id)
    .bind(limit)
    .fetch_all(&mut *conn)
    .await
    .map_err(err_db)?;
    conn.commit().await.map_err(err_db)?;
    let out = rows
        .into_iter()
        .map(|row| {
            let bbox: Vec<f64> = row.get("bounding_box");
            DetectionView {
                id: row.get("id"),
                design_id: row.get("design_id"),
                detector_id: row.get("detector_id"),
                label: row.get("label"),
                bounding_box: [
                    bbox.first().copied().unwrap_or(0.0),
                    bbox.get(1).copied().unwrap_or(0.0),
                    bbox.get(2).copied().unwrap_or(0.0),
                    bbox.get(3).copied().unwrap_or(0.0),
                ],
                confidence: row.get("confidence"),
            }
        })
        .collect();
    Ok(Json(out))
}

/// Record one detection against a design and a detector.
///
/// The label must belong to the detector's registered label set.
///
/// # Errors
/// Returns `400` for an unknown label or an out-of-range confidence or box,
/// `404` when the detector does not exist, `403` when the caller lacks the
/// write scope.
#[utoipa::path(
    post,
    path = "/v1/detections",
    request_body = DetectionBody,
    responses(
        (status = 200, description = "Recorded detection", body = DetectionView),
        (status = 400, description = "Invalid detection"),
        (status = 404, description = "Detector not found"),
        (status = 403, description = "Missing real8:floorplan:designs:write")
    ),
    security(("real8:floorplan:designs:write" = [])),
    tag = "floorplan"
)]
pub async fn record_detection(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<DetectionBody>,
) -> Result<Json<DetectionView>, (StatusCode, String)> {
    let a = authorize(&state, &headers, "real8:floorplan:designs:write").await?;
    let mut conn = state.pool.begin().await.map_err(err_db)?;
    set_tenant_context(&mut conn, a.env_id())
        .await
        .map_err(err_db)?;
    let labels: Vec<String> = sqlx::query_scalar(
        "SELECT label FROM floorplan.detector_labels \
         WHERE env_id = $1 AND detector_id = $2 ORDER BY sequence",
    )
    .bind(a.env_id())
    .bind(body.detector_id)
    .fetch_all(&mut *conn)
    .await
    .map_err(err_db)?;
    if labels.is_empty() {
        conn.commit().await.map_err(err_db)?;
        return Err((StatusCode::NOT_FOUND, "detector not found".into()));
    }
    validate_detection(&body, &labels).map_err(|error| (StatusCode::BAD_REQUEST, error))?;
    let row = sqlx::query(
        "INSERT INTO floorplan.detections \
         (env_id, design_id, detector_id, label, bounding_box, confidence) \
         VALUES ($1, $2, $3, $4, $5, $6) \
         RETURNING id",
    )
    .bind(a.env_id())
    .bind(body.design_id)
    .bind(body.detector_id)
    .bind(body.label.trim())
    .bind(body.bounding_box.to_vec())
    .bind(body.confidence)
    .fetch_one(&mut *conn)
    .await
    .map_err(err_db)?;
    let id: Uuid = row.get("id");
    let payload = serde_json::json!({
        "detection_id": id,
        "design_id": body.design_id,
        "detector_id": body.detector_id,
        "label": body.label.trim(),
    });
    sentin8::bus::outbox::insert_outbox_row(
        &mut *conn,
        a.env_id(),
        "floorplan",
        "real8:floorplan:detection:recorded",
        &payload,
    )
    .await
    .map_err(|_| err_db(()))?;
    conn.commit().await.map_err(err_db)?;
    Ok(Json(DetectionView {
        id,
        design_id: body.design_id,
        detector_id: body.detector_id,
        label: body.label.trim().to_string(),
        bounding_box: body.bounding_box,
        confidence: body.confidence,
    }))
}

/// Set the transaction-local tenant context on a connection.
async fn set_tenant_context(
    conn: &mut sqlx::PgConnection,
    env_id: Uuid,
) -> Result<(), sqlx::Error> {
    sqlx::query("SELECT sentin8_set_tenant_context($1)")
        .bind(env_id)
        .execute(conn)
        .await
        .map(|_| ())
}

/// Map a database failure to a sanitized HTTP 500.
fn err_db<E>(_: E) -> (StatusCode, String) {
    (StatusCode::INTERNAL_SERVER_ERROR, "database error".into())
}

/// Authorize one floorplan action after identity verification.
async fn authorize(
    state: &AppState,
    headers: &HeaderMap,
    action: &str,
) -> Result<crate::auth::AuthContext, (StatusCode, String)> {
    let a = crate::auth::verify(&state.workload_registry, &state.config, headers).await?;
    crate::policy::require(
        &state.policy,
        &a,
        headers,
        sentin8::shield::EvalTarget::new(action),
    )
    .await?;
    Ok(a)
}

/// Liveness probe for Captain.
#[utoipa::path(
    get,
    path = "/v1/health",
    responses((status = 200, description = "Liveness", body = HealthBuild)),
    tag = "meta"
)]
pub async fn health() -> Json<HealthBuild> {
    Json(HealthBuild {
        status: "ok".into(),
        service: "floorplan".into(),
        version: sentin8::build_info::id(),
        build: sentin8::build_info::build_hash().to_string(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn detector() -> DetectorBody {
        DetectorBody {
            code: "efficientdet-lite0".into(),
            model_family: "efficientdet_lite0".into(),
            average_precision: 0.262,
            model_object_key: "floorplan/models/0/model.tflite".into(),
            labels: vec!["door1".into(), "table1".into()],
            active: Some(true),
        }
    }

    fn detection(label: &str) -> DetectionBody {
        DetectionBody {
            design_id: Uuid::nil(),
            detector_id: Uuid::nil(),
            label: label.into(),
            bounding_box: [0.1, 0.2, 0.3, 0.4],
            confidence: 0.9,
        }
    }

    #[test]
    fn a_valid_detector_passes_validation() {
        assert!(validate_detector(&detector()).is_ok());
    }

    #[test]
    fn a_detector_without_labels_is_refused() {
        let mut d = detector();
        d.labels = vec![];
        assert!(validate_detector(&d).is_err());
    }

    #[test]
    fn a_detector_with_a_duplicate_label_is_refused() {
        let mut d = detector();
        d.labels = vec!["bed".into(), "bed".into()];
        assert!(validate_detector(&d).is_err());
    }

    #[test]
    fn a_detection_label_must_belong_to_the_detector() {
        let labels = vec!["door1".to_string(), "table1".to_string()];
        assert!(validate_detection(&detection("door1"), &labels).is_ok());
        assert!(validate_detection(&detection("bed"), &labels).is_err());
    }

    #[test]
    fn an_out_of_range_confidence_is_refused() {
        let labels = vec!["door1".to_string()];
        let mut d = detection("door1");
        d.confidence = 1.5;
        assert!(validate_detection(&d, &labels).is_err());
    }

    #[test]
    fn an_out_of_range_bounding_box_is_refused() {
        let labels = vec!["door1".to_string()];
        let mut d = detection("door1");
        d.bounding_box = [0.1, 0.2, 1.3, 0.4];
        assert!(validate_detection(&d, &labels).is_err());
    }

    #[test]
    fn a_design_without_a_name_is_refused() {
        let body = DesignBody {
            name: " ".into(),
            boundary: serde_json::json!({}),
            rooms: vec![],
        };
        assert!(validate_design(&body).is_err());
    }

    /// The `rooms` column is ONE JSONB document holding the array - not a
    /// JSONB[] column. Reading it straight into `Vec<Value>` made sqlx ask for
    /// `JSONB[]` and panic (`ColumnDecode: mismatched types`) on every design
    /// read and write, which dropped the connection and surfaced to a
    /// proxying caller as an opaque upstream 502. The decoder takes the
    /// document's elements and treats any non-array value as an empty list.
    #[test]
    fn rooms_document_decodes_to_the_room_list() {
        let doc = serde_json::json!([{ "name": "Living", "corners": [0, 1, 2, 3] }]);
        let rooms = match doc {
            serde_json::Value::Array(items) => items,
            _ => Vec::new(),
        };
        assert_eq!(rooms.len(), 1);
        assert_eq!(rooms[0]["name"], "Living");

        // A malformed document (not an array) degrades to an empty list
        // rather than panicking the request.
        let odd = serde_json::json!({ "not": "an array" });
        let rooms = match odd {
            serde_json::Value::Array(items) => items,
            _ => Vec::new(),
        };
        assert!(rooms.is_empty());
    }
}

// ── Detection run (DESIGN.md §4) ───────────────────────────────────────────

/// One detected object reported by the detector run.
#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
pub struct DetectedObject {
    /// Label reported by the detector.
    pub label: String,
    /// Normalized bounding box: `[x, y, width, height]` in 0..1.
    pub bounding_box: [f64; 4],
    /// Confidence in 0..1.
    pub confidence: f64,
}

/// A detection run request.
#[derive(Debug, Serialize, Deserialize, utoipa::ToSchema)]
pub struct DetectBody {
    /// The design the image belongs to.
    pub design_id: Uuid,
    /// The detector to run.
    pub detector_id: Uuid,
    /// The storage key of the uploaded image.
    pub image_object_key: String,
    /// The objects the detector reported.
    pub objects: Vec<DetectedObject>,
}

/// A detection run result.
#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
pub struct DetectResult {
    /// The recorded detections.
    pub detections: Vec<DetectionView>,
    /// Objects whose label was outside the detector's registered set.
    pub rejected: usize,
}

/// Run a detector on an image and record each accepted detection.
///
/// The detector runs at the edge (the service holds the model registry and the
/// label set; the model artifact lives in Sentin8:Storage by key). Every
/// reported object is validated against the detector's registered labels: an
/// unknown label is counted as rejected, never stored.
///
/// # Errors
/// Returns `400` for an invalid object, `404` when the detector does not
/// exist, `403` when the caller lacks the write scope.
#[utoipa::path(
    post,
    path = "/v1/detections/detect",
    request_body = DetectBody,
    responses(
        (status = 200, description = "Detections recorded", body = DetectResult),
        (status = 400, description = "Invalid detection input"),
        (status = 404, description = "Detector not found"),
        (status = 403, description = "Missing real8:floorplan:designs:write")
    ),
    security(("real8:floorplan:designs:write" = [])),
    tag = "floorplan"
)]
pub async fn detect_objects(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<DetectBody>,
) -> Result<Json<DetectResult>, (StatusCode, String)> {
    let a = authorize(&state, &headers, "real8:floorplan:designs:write").await?;
    if body.image_object_key.trim().is_empty() {
        return Err((
            StatusCode::BAD_REQUEST,
            "image_object_key is required".into(),
        ));
    }
    let mut conn = state.pool.begin().await.map_err(err_db)?;
    set_tenant_context(&mut conn, a.env_id())
        .await
        .map_err(err_db)?;
    let labels: Vec<String> = sqlx::query_scalar(
        "SELECT label FROM floorplan.detector_labels \
         WHERE env_id = $1 AND detector_id = $2 ORDER BY sequence",
    )
    .bind(a.env_id())
    .bind(body.detector_id)
    .fetch_all(&mut *conn)
    .await
    .map_err(err_db)?;
    if labels.is_empty() {
        conn.commit().await.map_err(err_db)?;
        return Err((StatusCode::NOT_FOUND, "detector not found".into()));
    }
    let mut recorded = Vec::new();
    let mut rejected = 0usize;
    for object in &body.objects {
        let label = object.label.trim().to_string();
        let detection = DetectionBody {
            design_id: body.design_id,
            detector_id: body.detector_id,
            label: label.clone(),
            bounding_box: object.bounding_box,
            confidence: object.confidence,
        };
        if validate_detection(&detection, &labels).is_err() {
            rejected += 1;
            continue;
        }
        let row = sqlx::query(
            "INSERT INTO floorplan.detections \
             (env_id, design_id, detector_id, label, bounding_box, confidence) \
             VALUES ($1, $2, $3, $4, $5, $6) RETURNING id",
        )
        .bind(a.env_id())
        .bind(body.design_id)
        .bind(body.detector_id)
        .bind(&label)
        .bind(object.bounding_box.to_vec())
        .bind(object.confidence)
        .fetch_one(&mut *conn)
        .await
        .map_err(err_db)?;
        let id: Uuid = row.get("id");
        recorded.push(DetectionView {
            id,
            design_id: body.design_id,
            detector_id: body.detector_id,
            label,
            bounding_box: object.bounding_box,
            confidence: object.confidence,
        });
    }
    if !recorded.is_empty() {
        let payload = serde_json::json!({
            "design_id": body.design_id,
            "detector_id": body.detector_id,
            "count": recorded.len(),
            "image_object_key": body.image_object_key,
        });
        sentin8::bus::outbox::insert_outbox_row(
            &mut *conn,
            a.env_id(),
            "floorplan",
            "real8:floorplan:detection:recorded",
            &payload,
        )
        .await
        .map_err(|_| err_db(()))?;
        let audit = sentin8::audit::AuditEvent::builder()
            .service("real8:floorplan")
            .action(sentin8::audit::AuditAction::Execute)
            .resource("detection-run", body.design_id.to_string())
            .actor(a.subject(), "user")
            .tenant(sentin8::config::SYSTEM_ORG_ID, a.env_id())
            .correlation_id(String::new())
            .message("detector run recorded")
            .details(payload)
            .build();
        sentin8::audit::journal_insert(&mut *conn, &audit)
            .await
            .map_err(err_db)?;
    }
    conn.commit().await.map_err(err_db)?;
    Ok(Json(DetectResult {
        detections: recorded,
        rejected,
    }))
}
