// SPDX-FileCopyrightText: Copyright Logically Magic Inc. <hello@logicallymagic.com>
// SPDX-FileCopyrightText: Copyright Hamid Jahanzad <Hamid@Jahanzad.com>
// SPDX-FileCopyrightText: Copyright Contributors to the Real8:Floorplan
// SPDX-License-Identifier: Apache-2.0

//! Real8:Floorplan operator surface - SDUI page and data definitions
//! (`DESIGN.md` §4).

use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::Json;
use sentin8::sdui::page::{AdminPage, AdminUiPage};
use sentin8::sdui::response::AdminUiResponse;
use sentin8::sdui::widget::{
    FormFieldType, FormMethod, SduiWidget, TextAlign, WidgetCard, WidgetDataTable,
    WidgetDataTableColumn, WidgetForm, WidgetFormField, WidgetText, WidgetTextType,
};
use sqlx::Row;
use uuid::Uuid;

use crate::handlers::AppState;

/// Scopes that may open the floorplan operator surface.
const READ_SCOPES: &[&str] = &[
    "real8:floorplan:designs:read",
    "real8:floorplan:detectors:read",
];

/// Authorize any one of the given Shield actions after identity verification.
async fn authorize_any(
    state: &AppState,
    headers: &HeaderMap,
    actions: &[&str],
) -> Result<crate::auth::AuthContext, (StatusCode, String)> {
    let a = crate::auth::verify(&state.workload_registry, &state.config, headers).await?;
    let mut last = None;
    for action in actions {
        match crate::policy::require(
            &state.policy,
            &a,
            headers,
            sentin8::shield::EvalTarget::new(*action),
        )
        .await
        {
            Ok(_) => return Ok(a),
            Err(error) => last = Some(error),
        }
    }
    Err(last.unwrap_or((
        StatusCode::FORBIDDEN,
        "missing a real8:floorplan read scope".into(),
    )))
}

fn db_err() -> (StatusCode, String) {
    (StatusCode::INTERNAL_SERVER_ERROR, "database error".into())
}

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

fn float_value(value: &serde_json::Value) -> Option<f64> {
    value
        .as_f64()
        .or_else(|| value.as_str().and_then(|s| s.trim().parse::<f64>().ok()))
}

fn text_value(value: &serde_json::Value) -> Option<String> {
    value
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

fn col(key: &str, label: &str, sortable: bool) -> WidgetDataTableColumn {
    WidgetDataTableColumn {
        key: key.into(),
        label: label.into(),
        sortable,
        width: None,
        format: None,
    }
}

fn table(columns: Vec<WidgetDataTableColumn>, endpoint: &str, empty: &str) -> SduiWidget {
    SduiWidget::DataTable(WidgetDataTable {
        columns,
        data_endpoint: endpoint.into(),
        sortable: true,
        filterable: true,
        page_size: 50,
        empty_message: Some(empty.into()),
        row_link: None,
        row_actions: vec![],
    })
}

fn card(title: &str, body: &str) -> SduiWidget {
    SduiWidget::Card(WidgetCard {
        title: Some(title.into()),
        subtitle: None,
        children: vec![SduiWidget::Text(WidgetText {
            text: body.into(),
            text_type: WidgetTextType::Body,
            align: TextAlign::Left,
            max_lines: None,
        })],
        actions: vec![],
    })
}

fn form_field(
    key: &str,
    label: &str,
    field_type: FormFieldType,
    required: bool,
    placeholder: Option<&str>,
    help_text: Option<&str>,
) -> WidgetFormField {
    WidgetFormField {
        key: key.into(),
        label: label.into(),
        field_type,
        required,
        placeholder: placeholder.map(Into::into),
        default_value: None,
        options: None,
        validation: None,
        width: None,
        help_text: help_text.map(Into::into),
        visible_if: None,
    }
}

/// Resolve one admin page definition, or `None` for an unknown route.
///
/// Pure: no state, no authentication. The handler authorizes and then calls
/// this; the contract test asserts every registered page resolves.
pub fn page_definition(page: &str) -> Option<AdminUiPage> {
    match page {
        "overview" => Some(
            AdminPage::new("Floorplan Overview")
                .widget(card(
                    "Detection registry",
                    "Real8:Floorplan keeps the detection model registry per environment. \
                 A detector carries its label set, recorded metrics and the storage key of \
                 its model artifact; the artifact itself lives in Sentin8:Storage.",
                ))
                .widget(table(
                    vec![col("metric", "Metric", true), col("value", "Value", true)],
                    "/overview",
                    "No floorplan activity yet.",
                ))
                .build(),
        ),
        "designs" => Some(
            AdminPage::new("Designs")
                .widget(card(
                    "Floorplan designs",
                    "A design is a floorplan under edit: a boundary polygon and the room \
                 list as JSON. A detection points at one design.",
                ))
                .widget(table(
                    vec![
                        col("name", "Design", true),
                        col("rooms", "Rooms", true),
                        col("id", "Design id", false),
                    ],
                    "/designs",
                    "No designs recorded yet.",
                ))
                .build(),
        ),
        "detectors" => Some(
            AdminPage::new("Detectors")
                .widget(card(
                    "Detection models",
                    "A detector is a registry row: code, model family, recorded mean \
                 average precision, the storage key of the model artifact and its label \
                 set. A detector with an empty label set is refused.",
                ))
                .widget(table(
                    vec![
                        col("code", "Code", true),
                        col("model_family", "Model family", true),
                        col("average_precision", "Average precision", true),
                        col("labels", "Labels", false),
                        col("active", "Active", true),
                    ],
                    "/detectors",
                    "No detectors registered yet.",
                ))
                .build(),
        ),
        "detectors/new" => Some(
            AdminPage::new("Register Detector")
                .widget(card(
                    "Detector entry",
                    "Register a detection model and its label set. The label set is \
                 non-empty and unique within the detector; a detection naming a label \
                 outside the set is refused.",
                ))
                .widget(SduiWidget::Form(WidgetForm {
                    fields: vec![
                        form_field(
                            "code",
                            "Detector code",
                            FormFieldType::Text,
                            true,
                            Some("efficientdet-lite0"),
                            None,
                        ),
                        form_field(
                            "model_family",
                            "Model family",
                            FormFieldType::Text,
                            true,
                            Some("efficientdet_lite0"),
                            None,
                        ),
                        form_field(
                            "average_precision",
                            "Mean average precision",
                            FormFieldType::Decimal,
                            true,
                            Some("0.262"),
                            None,
                        ),
                        form_field(
                            "model_object_key",
                            "Model object key",
                            FormFieldType::Text,
                            true,
                            Some("floorplan/models/0/model.tflite"),
                            Some("the storage key of the model artifact"),
                        ),
                        form_field(
                            "labels",
                            "Labels",
                            FormFieldType::Textarea,
                            true,
                            Some("door1, table1, bed"),
                            Some("one label per line or comma separated"),
                        ),
                    ],
                    submit_endpoint: "/v1/admin/detectors".into(),
                    submit_label: "Register detector".into(),
                    cancel_label: "Cancel".into(),
                    method: FormMethod::Post,
                }))
                .build(),
        ),
        "detections" => Some(
            AdminPage::new("Detections")
                .widget(card(
                    "Recorded detections",
                    "A detection names the design, the detector and the label it reported, \
                 with a normalized bounding box and a confidence. The label must belong to \
                 the detector's registered label set.",
                ))
                .widget(table(
                    vec![
                        col("label", "Label", true),
                        col("design_id", "Design", false),
                        col("detector_id", "Detector", false),
                        col("confidence", "Confidence", true),
                    ],
                    "/detections",
                    "No detections recorded yet.",
                ))
                .build(),
        ),
        "settings" => Some(
            AdminPage::new("Floorplan Settings")
                .widget(card(
                    "Floorplan posture",
                    "The model artifact lives in Sentin8:Storage by key; this service stores \
                 the key only. A detection label must belong to the detector that reported it.",
                ))
                .widget(table(
                    vec![col("key", "Setting", true), col("value", "Value", false)],
                    "/settings",
                    "No settings.",
                ))
                .build(),
        ),
        _ => None,
    }
}

/// `GET /v1/admin/ui/{page}` - SDUI page definitions for the floorplan surface.
///
/// # Errors
/// Returns `403` when the caller holds no floorplan read scope and `404` for
/// an unknown page route.
#[utoipa::path(
    get,
    path = "/v1/admin/ui/{page}",
    params(("page" = String, Path, description = "Admin UI page route")),
    responses(
        (status = 200, description = "SDUI page definition", body = sentin8::sdui::AdminUiResponse),
        (status = 403, description = "Caller lacks a real8:floorplan read scope"),
        (status = 404, description = "Unknown page")
    ),
    security(("real8:floorplan:designs:read" = [])),
    tag = "admin-ui"
)]
pub async fn get_admin_ui(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(page): Path<String>,
) -> Result<Json<AdminUiResponse>, (StatusCode, String)> {
    let _ = authorize_any(&state, &headers, READ_SCOPES).await?;
    let Some(def) = page_definition(&page) else {
        return Err((
            StatusCode::NOT_FOUND,
            format!("Unknown admin UI page: {page}"),
        ));
    };
    Ok(Json(AdminUiResponse::page(def)))
}

/// `GET /v1/admin/overview` - the floorplan counters.
#[utoipa::path(
    get,
    path = "/v1/admin/overview",
    responses(
        (status = 200, description = "Overview metrics"),
        (status = 403, description = "Caller lacks a real8:floorplan read scope")
    ),
    security(("real8:floorplan:designs:read" = [])),
    tag = "admin-ui"
)]
pub async fn admin_overview(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    let a = authorize_any(&state, &headers, READ_SCOPES).await?;
    let env_id = a.env_id();
    let mut conn = state.pool.begin().await.map_err(|_| db_err())?;
    set_tenant_context(&mut conn, env_id)
        .await
        .map_err(|_| db_err())?;
    let metrics: Vec<(&str, &str)> = vec![
        (
            "Detectors",
            "SELECT count(*)::BIGINT FROM floorplan.detectors WHERE env_id = $1",
        ),
        (
            "Detector labels",
            "SELECT count(*)::BIGINT FROM floorplan.detector_labels WHERE env_id = $1",
        ),
        (
            "Designs",
            "SELECT count(*)::BIGINT FROM floorplan.designs WHERE env_id = $1",
        ),
        (
            "Detections",
            "SELECT count(*)::BIGINT FROM floorplan.detections WHERE env_id = $1",
        ),
    ];
    let mut rows = Vec::with_capacity(metrics.len());
    for (metric, sql) in metrics {
        let value: i64 = sqlx::query_scalar(sql)
            .bind(env_id)
            .fetch_one(&mut *conn)
            .await
            .map_err(|_| db_err())?;
        rows.push(serde_json::json!({ "id": metric, "metric": metric, "value": value }));
    }
    conn.commit().await.map_err(|_| db_err())?;
    Ok(Json(serde_json::Value::Array(rows)))
}

/// `GET /v1/admin/detectors` - the detector rows.
#[utoipa::path(
    get,
    path = "/v1/admin/detectors",
    responses(
        (status = 200, description = "Detectors"),
        (status = 403, description = "Caller lacks a real8:floorplan read scope")
    ),
    security(("real8:floorplan:detectors:read" = [])),
    tag = "admin-ui"
)]
pub async fn admin_detectors(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    let a = authorize_any(&state, &headers, READ_SCOPES).await?;
    let env_id = a.env_id();
    let mut conn = state.pool.begin().await.map_err(|_| db_err())?;
    set_tenant_context(&mut conn, env_id)
        .await
        .map_err(|_| db_err())?;
    let rows = sqlx::query(
        "SELECT d.id, d.code, d.model_family, d.average_precision, d.active, \
                COALESCE(array_agg(l.label ORDER BY l.sequence) FILTER (WHERE l.label IS NOT NULL), '{}') AS labels \
         FROM floorplan.detectors d \
         LEFT JOIN floorplan.detector_labels l ON l.env_id = d.env_id AND l.detector_id = d.id \
         WHERE d.env_id = $1 \
         GROUP BY d.id, d.code, d.model_family, d.average_precision, d.active \
         ORDER BY d.code LIMIT 200",
    )
    .bind(env_id)
    .fetch_all(&mut *conn)
    .await
    .map_err(|_| db_err())?;
    conn.commit().await.map_err(|_| db_err())?;
    let out: Vec<serde_json::Value> = rows
        .iter()
        .map(|row| {
            let id: Uuid = row.get("id");
            let labels: Vec<String> = row.get("labels");
            serde_json::json!({
                "id": id.to_string(),
                "code": row.get::<String, _>("code"),
                "model_family": row.get::<String, _>("model_family"),
                "average_precision": row.get::<f64, _>("average_precision"),
                "labels": labels.join(","),
                "active": row.get::<bool, _>("active"),
            })
        })
        .collect();
    Ok(Json(serde_json::Value::Array(out)))
}

/// `POST /v1/admin/detectors` - register a detector from the SDUI form.
#[utoipa::path(
    post,
    path = "/v1/admin/detectors",
    request_body = serde_json::Value,
    responses(
        (status = 200, description = "Redirect to detectors"),
        (status = 400, description = "Invalid form input"),
        (status = 403, description = "Caller lacks real8:floorplan:detectors:write")
    ),
    security(("real8:floorplan:detectors:write" = [])),
    tag = "admin-ui"
)]
pub async fn admin_register_detector(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<serde_json::Value>,
) -> Result<Json<AdminUiResponse>, (StatusCode, String)> {
    let _ = authorize_any(&state, &headers, &["real8:floorplan:detectors:write"]).await?;
    let labels_raw = body["labels"].as_str().unwrap_or("");
    let labels: Vec<String> = labels_raw
        .split(|c: char| c == ',' || c == '\n' || c == '\r')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .collect();
    let request = crate::handlers::DetectorBody {
        code: text_value(&body["code"])
            .ok_or_else(|| (StatusCode::BAD_REQUEST, "code is required".to_string()))?,
        model_family: text_value(&body["model_family"]).ok_or_else(|| {
            (
                StatusCode::BAD_REQUEST,
                "model_family is required".to_string(),
            )
        })?,
        average_precision: float_value(&body["average_precision"]).unwrap_or(0.0),
        model_object_key: text_value(&body["model_object_key"]).ok_or_else(|| {
            (
                StatusCode::BAD_REQUEST,
                "model_object_key is required".to_string(),
            )
        })?,
        labels,
        active: Some(true),
    };
    let _ = crate::handlers::register_detector(State(state), headers, Json(request)).await?;
    Ok(Json(AdminUiResponse::redirect("detectors")))
}

/// `POST /v1/admin/detectors/seed` - apply the embedded detector profile.
///
/// Idempotent: a detector already registered is left untouched.
#[utoipa::path(
    post,
    path = "/v1/admin/detectors/seed",
    request_body = serde_json::Value,
    responses(
        (status = 200, description = "Redirect to detectors"),
        (status = 400, description = "Invalid seed profile"),
        (status = 403, description = "Caller lacks real8:floorplan:detectors:write")
    ),
    security(("real8:floorplan:detectors:write" = [])),
    tag = "admin-ui"
)]
pub async fn admin_seed_detectors(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(_body): Json<serde_json::Value>,
) -> Result<Json<AdminUiResponse>, (StatusCode, String)> {
    let a = authorize_any(&state, &headers, &["real8:floorplan:detectors:write"]).await?;
    let profile = crate::seed::profile().map_err(|error| (StatusCode::BAD_REQUEST, error))?;
    let mut conn = state.pool.begin().await.map_err(|_| db_err())?;
    set_tenant_context(&mut conn, a.env_id())
        .await
        .map_err(|_| db_err())?;
    for detector in &profile.detectors {
        let row = sqlx::query(
            "INSERT INTO floorplan.detectors \
             (env_id, code, model_family, average_precision, model_object_key, active) \
             VALUES ($1, $2, $3, $4, $5, true) \
             ON CONFLICT (env_id, code) DO NOTHING \
             RETURNING id",
        )
        .bind(a.env_id())
        .bind(&detector.code)
        .bind(&detector.model_family)
        .bind(detector.average_precision)
        .bind(&detector.model_object_key)
        .fetch_optional(&mut *conn)
        .await
        .map_err(|_| db_err())?;
        let Some(row) = row else {
            continue;
        };
        let detector_id: Uuid = row.get("id");
        for (sequence, label) in detector.labels.iter().enumerate() {
            sqlx::query(
                "INSERT INTO floorplan.detector_labels (env_id, detector_id, label, sequence) \
                 VALUES ($1, $2, $3, $4) \
                 ON CONFLICT (env_id, detector_id, label) DO NOTHING",
            )
            .bind(a.env_id())
            .bind(detector_id)
            .bind(label)
            .bind(sequence as i32)
            .execute(&mut *conn)
            .await
            .map_err(|_| db_err())?;
        }
    }
    conn.commit().await.map_err(|_| db_err())?;
    Ok(Json(AdminUiResponse::redirect("detectors")))
}

/// `GET /v1/admin/designs` - the design rows.
#[utoipa::path(
    get,
    path = "/v1/admin/designs",
    responses(
        (status = 200, description = "Designs"),
        (status = 403, description = "Caller lacks a real8:floorplan read scope")
    ),
    security(("real8:floorplan:designs:read" = [])),
    tag = "admin-ui"
)]
pub async fn admin_designs(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    let a = authorize_any(&state, &headers, READ_SCOPES).await?;
    let env_id = a.env_id();
    let mut conn = state.pool.begin().await.map_err(|_| db_err())?;
    set_tenant_context(&mut conn, env_id)
        .await
        .map_err(|_| db_err())?;
    let rows = sqlx::query(
        "SELECT id, name, jsonb_array_length(rooms) AS rooms \
         FROM floorplan.designs WHERE env_id = $1 \
         ORDER BY updated_at DESC LIMIT 200",
    )
    .bind(env_id)
    .fetch_all(&mut *conn)
    .await
    .map_err(|_| db_err())?;
    conn.commit().await.map_err(|_| db_err())?;
    let out: Vec<serde_json::Value> = rows
        .iter()
        .map(|row| {
            let id: Uuid = row.get("id");
            serde_json::json!({
                "id": id.to_string(),
                "name": row.get::<String, _>("name"),
                "rooms": row.get::<i32, _>("rooms"),
            })
        })
        .collect();
    Ok(Json(serde_json::Value::Array(out)))
}

/// `GET /v1/admin/detections` - the detection rows.
#[utoipa::path(
    get,
    path = "/v1/admin/detections",
    responses(
        (status = 200, description = "Detections"),
        (status = 403, description = "Caller lacks a real8:floorplan read scope")
    ),
    security(("real8:floorplan:detectors:read" = [])),
    tag = "admin-ui"
)]
pub async fn admin_detections(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    let a = authorize_any(&state, &headers, READ_SCOPES).await?;
    let env_id = a.env_id();
    let mut conn = state.pool.begin().await.map_err(|_| db_err())?;
    set_tenant_context(&mut conn, env_id)
        .await
        .map_err(|_| db_err())?;
    let rows = sqlx::query(
        "SELECT id, design_id, detector_id, label, confidence \
         FROM floorplan.detections WHERE env_id = $1 \
         ORDER BY created_at DESC LIMIT 200",
    )
    .bind(env_id)
    .fetch_all(&mut *conn)
    .await
    .map_err(|_| db_err())?;
    conn.commit().await.map_err(|_| db_err())?;
    let out: Vec<serde_json::Value> = rows
        .iter()
        .map(|row| {
            let id: Uuid = row.get("id");
            serde_json::json!({
                "id": id.to_string(),
                "design_id": row.get::<Uuid, _>("design_id").to_string(),
                "detector_id": row.get::<Uuid, _>("detector_id").to_string(),
                "label": row.get::<String, _>("label"),
                "confidence": row.get::<f64, _>("confidence"),
            })
        })
        .collect();
    Ok(Json(serde_json::Value::Array(out)))
}

/// `GET /v1/admin/settings` - the floorplan posture rows.
#[utoipa::path(
    get,
    path = "/v1/admin/settings",
    responses(
        (status = 200, description = "Settings"),
        (status = 403, description = "Caller lacks a real8:floorplan read scope")
    ),
    security(("real8:floorplan:detectors:read" = [])),
    tag = "admin-ui"
)]
pub async fn admin_settings(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    let a = authorize_any(&state, &headers, READ_SCOPES).await?;
    let rows = vec![
        serde_json::json!({
            "id": "environment",
            "key": "Environment",
            "value": a.env_id().to_string(),
        }),
        serde_json::json!({
            "id": "artifact",
            "key": "Model artifact",
            "value": "stored in Sentin8:Storage by key - this service stores the key only",
        }),
        serde_json::json!({
            "id": "labels",
            "key": "Detection labels",
            "value": "every detection label must belong to its detector's registered set",
        }),
    ];
    Ok(Json(serde_json::Value::Array(rows)))
}
