<!--
SPDX-FileCopyrightText: Copyright Logically Magic Inc. <hello@logicallymagic.com>
SPDX-FileCopyrightText: Copyright Hamid Jahanzad <Hamid@Jahanzad.com>
SPDX-FileCopyrightText: Copyright Contributors to the Real8:Floorplan
SPDX-License-Identifier: Apache-2.0
-->

# Real8:Floorplan - Detailed Design Document

## 1. Scope & Context

The service owns the `floorplan` schema of the `real8` database and the `real8:floorplan` service identity. It owns no platform infrastructure and no other service's tables.

```mermaid
graph TD
    Caller -->|\"user token via BFF\"| Svc[Real8:Floorplan]
    Svc -->|\"FORCE RLS / floorplan schema\"| PG[(real8 database)]
    Svc -->|\"outbox / POST /v1/produce\"| Bus[Sentin8:Bus]
    Svc -->|\"POST /v1/audit\"| Sys[Sentin8:Sys]
    Svc -->|\"verify token\"| Auth[Sentin8:Auth]
    Svc -->|\"step-5 policy\"| Shield[Shield]
```

## 2. Runtime Architecture

```mermaid
graph TD
    subgraph Service
        Handle[HTTP handlers] --> State[AppState: config, pool, policy, workload map]
        Handle --> Store[(floorplan schema)]
        Store --> Outbox[outbox row]
        Store --> Audit[audit journal]
        Admin[SDUI admin surface] --> Store
    end
```

The service boots on `sentin8::shell` and loads the workload registry map for the certificate-fallback identity path. The shield policy engine is the one the shell booted; every handler verifies the identity then evaluates the action.

## 3. Data Model

- `floorplan.detectors` - keyed by `(env_id, code)`; Detection model registry rows
- `floorplan.detector_labels` - keyed by `(env_id, detector_id, label)`; Label set of a detector
- `floorplan.designs` - keyed by `(env_id, id)`; Floorplan designs under edit
- `floorplan.detections` - keyed by `(env_id, id)`; Recorded detections

A design's `rooms` column is one JSONB document holding the room list, not a
JSONB[] array; the read decodes the document and takes its elements, so a design
read or write never asks sqlx for a type the column never carried.

Every table enables and forces row-level security on `env_id`; the handler sets the tenant context on the connection before any statement. The `floorplan.outbox` and `floorplan.audit_journal` tables are created by the same `init.sql` and drained by the shell.

## 4. API Surface

| Route | Gate | Notes |
|---|---|---|
| `GET /v1/health` | none | Liveness |
| `GET /v1/designs` | `real8:floorplan:designs:read` | List designs |
| `GET /v1/designs/{id}` | `real8:floorplan:designs:read` | Read one design |
| `POST /v1/designs` | `real8:floorplan:designs:write` | Create a design |
| `GET /v1/detections` | `real8:floorplan:designs:read` | List detections |
| `POST /v1/detections` | `real8:floorplan:designs:write` | Record a detection |
| `GET /v1/detectors` | `real8:floorplan:detectors:read` | List detectors |
| `POST /v1/detectors` | `real8:floorplan:detectors:write` | Register or update a detector |

The operator surface (`/v1/admin/ui/{*page}` and the admin data routes) reads the same schema; the page path is a wildcard so a two-segment page (`detectors/new`) resolves. Emitted events:

| Event | When |
|---|---|
| `real8:floorplan:detector:registered` | A detector and its labels are registered |
| `real8:floorplan:detection:recorded` | A detection is recorded |

### Detection runs

`POST /v1/detections/detect` accepts the objects a client-side or model-side detector found for a design and persists the accepted ones. Every label is checked against `floorplan.detector_labels`; a label the operator never provisioned is rejected and reported in the run result's rejected count. The service records the run and does not invent labels. The app's three-dimensional stage and the two-dimensional editor both read the same design rows.

## 5. Cross-Cutting Concerns

### Authentication and authorization

Every handler verifies the bearer token (or the certificate workload identity) then evaluates the Shield action. The scope names are `real8:floorplan:*`.

### Tenant resolution and RLS

The handler resolves `env_id` from the verified identity, opens a transaction, and calls `sentin8_set_tenant_context` before any statement.

### Idempotency

A write is keyed by the entity's natural key; a repeated request with the same facts returns the existing row. The outbox writes in the same transaction.

### Audit journaling

A mutation writes an audit event in the same transaction. The shell pushes pending journal rows to `Sentin8:Sys` and retries on failure.

### Health and readiness

`/v1/health` returns status, service name, version and build hash.

## 6. Failure Modes & Recovery

| Situation | Behavior |
|---|---|
| Bus outage | The outbox row persists and the relay retries |
| Sys audit outage | Journal rows persist and the push loop retries |
| Database outage | The transaction rolls back; the handler returns 500 |
| Missing registry row | The handler refuses or reports the absence, never a fabricated value |

## 7. Concurrency & Performance Model

Reads are bounded by a limit on the list routes; writes are single-transaction. No handler calls another service on the request path.

## 8. Invariants, Insecure-Defaults Rejected, Unsafe Rationale

- A detector needs a non-empty, unique label set.
- A detection label must belong to the detector's registered set; an unknown label is refused.
- Bounding box values and confidence are in 0..1.
- The model artifact lives in Sentin8:Storage by key; the service stores the key only.
- Every table carries forced row-level security on `env_id`.

No `unsafe` code exists; the build forbids it.

## 9. Testing Strategy

- Unit tests pin the pure validation rules.
- Contract tests pin the SDUI surface and router-spec parity.
- The end-to-end suite drives the BFF proxy only.

## 10. Open Questions

- Detection runs store accepted objects with their label and confidence band. A future model version is a new detector row, not a schema change.

- See the group [DESIGN.md](../DESIGN.md) section 10.
