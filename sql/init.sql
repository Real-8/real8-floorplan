-- SPDX-FileCopyrightText: Copyright Logically Magic Inc. <hello@logicallymagic.com>
-- SPDX-FileCopyrightText: Copyright Hamid Jahanzad <Hamid@Jahanzad.com>
-- SPDX-FileCopyrightText: Copyright Contributors to the Real8:Floorplan
-- SPDX-License-Identifier: Apache-2.0

-- Real8:Floorplan - schema `floorplan`: the detection model registry, its
-- label sets, the floorplan designs and the recorded detections.

CREATE SCHEMA IF NOT EXISTS floorplan;

CREATE TABLE IF NOT EXISTS floorplan.detectors (
    id                  UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    env_id              UUID NOT NULL,
    code                TEXT NOT NULL,
    model_family        TEXT NOT NULL,
    average_precision   DOUBLE PRECISION NOT NULL DEFAULT 0,
    model_object_key    TEXT NOT NULL,
    active              BOOLEAN NOT NULL DEFAULT true,
    created_at          TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at          TIMESTAMPTZ NOT NULL DEFAULT now(),
    UNIQUE (env_id, code)
);

CREATE TABLE IF NOT EXISTS floorplan.detector_labels (
    env_id          UUID NOT NULL,
    detector_id     UUID NOT NULL REFERENCES floorplan.detectors (id) ON DELETE CASCADE,
    label           TEXT NOT NULL,
    sequence        INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY (env_id, detector_id, label)
);

CREATE TABLE IF NOT EXISTS floorplan.designs (
    id              UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    env_id          UUID NOT NULL,
    name            TEXT NOT NULL,
    boundary        JSONB NOT NULL DEFAULT '{}'::jsonb,
    rooms           JSONB NOT NULL DEFAULT '[]'::jsonb,
    created_at      TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at      TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE TABLE IF NOT EXISTS floorplan.detections (
    id              UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    env_id          UUID NOT NULL,
    design_id       UUID NOT NULL REFERENCES floorplan.designs (id) ON DELETE CASCADE,
    detector_id     UUID NOT NULL REFERENCES floorplan.detectors (id),
    label           TEXT NOT NULL,
    bounding_box    DOUBLE PRECISION[] NOT NULL CHECK (array_length(bounding_box, 1) = 4),
    confidence      DOUBLE PRECISION NOT NULL CHECK (confidence >= 0 AND confidence <= 1),
    created_at      TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE INDEX IF NOT EXISTS idx_detections_design
    ON floorplan.detections (env_id, design_id);

ALTER TABLE floorplan.detectors ENABLE ROW LEVEL SECURITY;
ALTER TABLE floorplan.detectors FORCE ROW LEVEL SECURITY;
DROP POLICY IF EXISTS floorplan_detectors_tenant ON floorplan.detectors;
CREATE POLICY floorplan_detectors_tenant ON floorplan.detectors
    USING (sentin8_context_initialized() AND env_id = sentin8_current_env_id())
    WITH CHECK (sentin8_context_initialized() AND env_id = sentin8_current_env_id());
ALTER TABLE floorplan.detector_labels ENABLE ROW LEVEL SECURITY;
ALTER TABLE floorplan.detector_labels FORCE ROW LEVEL SECURITY;
DROP POLICY IF EXISTS floorplan_detector_labels_tenant ON floorplan.detector_labels;
CREATE POLICY floorplan_detector_labels_tenant ON floorplan.detector_labels
    USING (sentin8_context_initialized() AND env_id = sentin8_current_env_id())
    WITH CHECK (sentin8_context_initialized() AND env_id = sentin8_current_env_id());
ALTER TABLE floorplan.designs ENABLE ROW LEVEL SECURITY;
ALTER TABLE floorplan.designs FORCE ROW LEVEL SECURITY;
DROP POLICY IF EXISTS floorplan_designs_tenant ON floorplan.designs;
CREATE POLICY floorplan_designs_tenant ON floorplan.designs
    USING (sentin8_context_initialized() AND env_id = sentin8_current_env_id())
    WITH CHECK (sentin8_context_initialized() AND env_id = sentin8_current_env_id());
ALTER TABLE floorplan.detections ENABLE ROW LEVEL SECURITY;
ALTER TABLE floorplan.detections FORCE ROW LEVEL SECURITY;
DROP POLICY IF EXISTS floorplan_detections_tenant ON floorplan.detections;
CREATE POLICY floorplan_detections_tenant ON floorplan.detections
    USING (sentin8_context_initialized() AND env_id = sentin8_current_env_id())
    WITH CHECK (sentin8_context_initialized() AND env_id = sentin8_current_env_id());


-- Local outbox (DBX producer path: written in the same transaction as the
-- domain change; the shell's relay drains it to Sentin8:Bus).
CREATE TABLE IF NOT EXISTS floorplan.outbox (
    id                  UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    env_id              UUID NOT NULL,
    event_type          TEXT NOT NULL,
    stream_family       TEXT NOT NULL,
    payload             JSONB NOT NULL,
    publisher_id_token  TEXT,
    publisher_subject   TEXT,
    relayed             BOOLEAN NOT NULL DEFAULT false,
    relayed_at          TIMESTAMPTZ,
    relay_attempts      INTEGER NOT NULL DEFAULT 0,
    next_retry_at       TIMESTAMPTZ,
    created_at          TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE INDEX IF NOT EXISTS idx_floorplan_outbox_unrelayed
    ON floorplan.outbox (created_at) WHERE relayed = false;
ALTER TABLE floorplan.outbox ENABLE ROW LEVEL SECURITY;
ALTER TABLE floorplan.outbox FORCE ROW LEVEL SECURITY;
DROP POLICY IF EXISTS floorplan_outbox_select ON floorplan.outbox;
CREATE POLICY floorplan_outbox_select ON floorplan.outbox FOR SELECT
    USING (sentin8_context_initialized() AND env_id = sentin8_current_env_id());
DROP POLICY IF EXISTS floorplan_outbox_insert ON floorplan.outbox;
CREATE POLICY floorplan_outbox_insert ON floorplan.outbox FOR INSERT
    WITH CHECK (sentin8_context_initialized() AND env_id = sentin8_current_env_id());
DROP POLICY IF EXISTS floorplan_outbox_update ON floorplan.outbox;
CREATE POLICY floorplan_outbox_update ON floorplan.outbox FOR UPDATE
    USING (sentin8_context_initialized() AND env_id = sentin8_current_env_id());

CREATE OR REPLACE FUNCTION floorplan.floorplan_notify_outbox() RETURNS TRIGGER
LANGUAGE plpgsql AS $fn$
BEGIN
    PERFORM pg_notify('floorplan_outbox_changed', '');
    RETURN NEW;
END;
$fn$;
DROP TRIGGER IF EXISTS floorplan_outbox_notify ON floorplan.outbox;
CREATE TRIGGER floorplan_outbox_notify AFTER INSERT ON floorplan.outbox
    FOR EACH ROW EXECUTE FUNCTION floorplan.floorplan_notify_outbox();

-- Local audit spill journal (pushed to Sentin8:Sys by the shell).
CREATE TABLE IF NOT EXISTS floorplan.audit_journal (
    id              UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    env_id          UUID NOT NULL,
    action          TEXT NOT NULL,
    target_resource_type TEXT,
    target_resource_id    TEXT,
    actor_user_id   TEXT,
    actor_subject_type TEXT,
    severity        TEXT NOT NULL DEFAULT 'info',
    correlation_id  TEXT,
    before_state    JSONB,
    after_state     JSONB,
    details         JSONB,
    pushed          BOOLEAN NOT NULL DEFAULT false,
    pushed_at       TIMESTAMPTZ,
    created_at      TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE INDEX IF NOT EXISTS idx_floorplan_audit_journal_unpushed
    ON floorplan.audit_journal (created_at) WHERE pushed = false;
ALTER TABLE floorplan.audit_journal ENABLE ROW LEVEL SECURITY;
ALTER TABLE floorplan.audit_journal FORCE ROW LEVEL SECURITY;
DROP POLICY IF EXISTS floorplan_audit_journal_dml ON floorplan.audit_journal;
CREATE POLICY floorplan_audit_journal_dml ON floorplan.audit_journal
    USING (sentin8_context_initialized() AND env_id = sentin8_current_env_id())
    WITH CHECK (sentin8_context_initialized() AND env_id = sentin8_current_env_id());

DO $$
BEGIN
    IF EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'real8_floorplan_service') THEN
        ALTER ROLE real8_floorplan_service SET search_path = floorplan, public;
        GRANT USAGE ON SCHEMA floorplan TO real8_floorplan_service;
        GRANT SELECT, INSERT, UPDATE, DELETE ON ALL TABLES IN SCHEMA floorplan TO real8_floorplan_service;
        GRANT USAGE, SELECT ON ALL SEQUENCES IN SCHEMA floorplan TO real8_floorplan_service;
    END IF;
END $$;
