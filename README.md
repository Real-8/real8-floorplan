<!--
SPDX-FileCopyrightText: Copyright Logically Magic Inc. <hello@logicallymagic.com>
SPDX-FileCopyrightText: Copyright Hamid Jahanzad <Hamid@Jahanzad.com>
SPDX-FileCopyrightText: Copyright Contributors to the Real8:Floorplan
SPDX-License-Identifier: Apache-2.0
-->

# Real8:Floorplan - detection model registry and detections

[![License: Apache 2.0](https://img.shields.io/badge/License-Apache_2.0-blue.svg)](LICENSE)

## 1. Summary

The detection model registry, floorplan designs and recorded detections. A detector carries its label set and the storage key of its artifact; a detection names a label from that set.

## 2. Motivation

Real estate data arrives from many boards in many shapes. The Floorplan service owns one piece of that data behind one schema and one PostgreSQL role, so a board is a registry row, a model is a provisioned row, and a place is a shared index rather than something every feature recomputes.

## 3. Architecture & High-Level Design

```mermaid
graph TD
    subgraph platform[\"Sentin8 platform\"]
        AUTH[\"Sentin8:Auth\"]
        SHIELD[\"Shield\"]
        BUS[\"Sentin8:Bus\"]
        SYS[\"Sentin8:Sys\"]
        BFF[\"Sentin8:BFF /proxy/real8-floorplan/*\"]
    end
    subgraph real8[\"real8 vertical\"]
        SVC[\"Real8:Floorplan\"]
        PEER[\"other real8 services\"]
    end
    PG[(real8 database, schema floorplan)]
    BFF -->|\"user token\"| SVC
    SVC <-->|\"FORCE RLS / floorplan schema\"| PG
    SVC -->|\"verify token\"| AUTH
    SVC -->|\"step-5 policy\"| SHIELD
    SVC -->|\"outbox relay / POST /v1/produce\"| BUS
    SVC -->|\"M2M / POST /v1/audit\"| SYS
    PEER -->|\"events\"| BUS
    BUS -->|\"events\"| PEER
```

The service runs as the `real8-floorplan` binary on the Sentin8 shell. It exposes its public routes and its SDUI operator surface over the `floorplan` schema. [DESIGN.md](DESIGN.md) documents the schema, the routes, the registration and the recovery behavior.

## 4. Key Traits and Data Structures

- `floorplan.detectors` - keyed by `(env_id, code)`; Detection model registry rows
- `floorplan.detector_labels` - keyed by `(env_id, detector_id, label)`; Label set of a detector
- `floorplan.designs` - keyed by `(env_id, id)`; Floorplan designs under edit
- `floorplan.detections` - keyed by `(env_id, id)`; Recorded detections

## 5. Rationale, Trade-offs, and Alternatives

- **One schema and one role per service.** Cross-schema writes never happen; a change is a row plus its owner API or the Bus event.
- **Operator-provisioned rows over code constants.** A board, a regression prefix or a detector is a row an operator loads; a new one is data, not a release.
- **Outbox-first events.** The event row commits in the same transaction as the domain change; a Bus outage delays delivery but never loses it.
- **Rejected:** sharing one schema across services, geocoding or recomputing on the request path, storing credentials as values, and treating a missing row as a zero or default answer.

## 6. Internal Implementation & Invariants

- A detection run validates every object label against `floorplan.detector_labels`; an unknown label is rejected and counted, never stored as a detection.
- A run that rejects every object returns the rejected count rather than failing the request.

- A detector needs a non-empty, unique label set.
- A detection label must belong to the detector's registered set; an unknown label is refused.
- Bounding box values and confidence are in 0..1.
- The model artifact lives in Sentin8:Storage by key; the service stores the key only.
- Every table carries forced row-level security on `env_id`.

## 7. Unresolved Questions / Future Designs

- See the group [DESIGN.md](../DESIGN.md) section 10 and the vertical [BUSINESS.md](../BUSINESS.md) section 10.

## Full documentation

See [architecture](README.md), [detailed design](DESIGN.md), [business requirements](BUSINESS.md), [product](PRODUCT.md) and the [security model](SECURITY.md).
