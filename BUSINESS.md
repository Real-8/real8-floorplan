<!--
SPDX-FileCopyrightText: Copyright Logically Magic Inc. <hello@logicallymagic.com>
SPDX-FileCopyrightText: Copyright Hamid Jahanzad <Hamid@Jahanzad.com>
SPDX-FileCopyrightText: Copyright Contributors to the Real8:Floorplan
SPDX-License-Identifier: Apache-2.0
-->

# Real8:Floorplan - Business Requirements & Functionality

> Audience: product owners and business analysts. See [architecture](README.md)
> and [detailed design](DESIGN.md).

## 1. Business Purpose

The detection model registry, floorplan designs and recorded detections. A detector carries its label set and the storage key of its artifact; a detection names a label from that set.

## 2. Business Scope (What the service Provides)

- A detector needs a non-empty, unique label set.
- A detection label must belong to the detector's registered set; an unknown label is refused.
- Bounding box values and confidence are in 0..1.
- The model artifact lives in Sentin8:Storage by key; the service stores the key only.
- Every table carries forced row-level security on `env_id`.
- A detection run validates every object label against the detector label set and refuses an unknown label.

## 3. Business Capabilities

| Capability | Business rule |
|---|---|
| A detector needs a non-empty | A detector needs a non-empty, unique label set. |
| A detection label must belong to the detector's registered set; an unknown label is refused | A detection label must belong to the detector's registered set; an unknown label is refused. |
| Bounding box values and confidence are in 0 | Bounding box values and confidence are in 0..1. |
| The model artifact lives in Sentin8:Storage by key; the service stores the key only | The model artifact lives in Sentin8:Storage by key; the service stores the key only. |
| Every table carries forced row-level security on `env_id` | Every table carries forced row-level security on `env_id`. |
| A detection run rejects unknown labels | A detection run validates every object label against the detector label set and refuses an unknown label. |

## 4. Business Events (Outbound)

| Event | Fires when |
|---|---|
| `real8:floorplan:detector:registered` | A detector and its labels are registered |
| `real8:floorplan:detection:recorded` | A detection is recorded |

## 5. Business Rules & Invariants

- A detector needs a non-empty, unique label set.
- A detection label must belong to the detector's registered set; an unknown label is refused.
- Bounding box values and confidence are in 0..1.
- The model artifact lives in Sentin8:Storage by key; the service stores the key only.
- Every table carries forced row-level security on `env_id`.

## 6. Target-User Roles & Use Cases

| Role | Use case |
|---|---|
| Real estate agent | Reads and updates the records this service owns |
| Operator | Reviews the service's operator page in the console |
| Model operator | Loads the provisioned rows this service reads |

## 7. KPIs / Success Criteria

- A write commits in one transaction with its outbox and audit rows.
- A repeated request with the same key does not create a duplicate.
- Every operator page resolves and reads a served data endpoint.

## 8. Dependencies & Reliance on Other Services

| Dependency | Purpose |
|---|---|
| Sentin8:Auth | Token verification and workload identity |
| Shield | Authorization decisions |
| Sentin8:Bus | Domain events |
| Sentin8:Sys | Audit journal ingest |
| Sentin8:BFF | Ingress for the app and console |

## 9. Acceptance Criteria

- The unit tests pass.
- The router and the OpenAPI document stay in parity.
- Every registered SDUI page resolves and its data endpoint is served.

## 10. Open Business Questions

- See the group [BUSINESS.md](../BUSINESS.md) section 10.
