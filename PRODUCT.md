<!--
SPDX-FileCopyrightText: Copyright Logically Magic Inc. <hello@logicallymagic.com>
SPDX-FileCopyrightText: Copyright Hamid Jahanzad <Hamid@Jahanzad.com>
SPDX-FileCopyrightText: Copyright Contributors to the Real8:Floorplan
SPDX-License-Identifier: Apache-2.0
-->

# Real8:Floorplan - detection model registry and detections

The detection model registry, floorplan designs and recorded detections. A detector carries its label set and the storage key of its artifact; a detection names a label from that set.

## Use cases

- A detector needs a non-empty, unique label set.
- A detection label must belong to the detector's registered set; an unknown label is refused.
- Bounding box values and confidence are in 0..1.
- The model artifact lives in Sentin8:Storage by key; the service stores the key only.

## Full documentation

See [architecture](README.md), [detailed design](DESIGN.md), [business
requirements](BUSINESS.md) and the [security model](SECURITY.md).
