-- Schéma initial du studio. Toutes les dates en UTC (timestamptz), identifiants UUID.
-- Les montants sont en micro-unités (i64) avec devise ISO 4217 (ADR-005).

CREATE EXTENSION IF NOT EXISTS pgcrypto;

-- ---------------------------------------------------------------- identité
CREATE TABLE users (
    id              uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    oidc_sub        text NOT NULL UNIQUE,
    email           text,
    display_name    text,
    roles           text[] NOT NULL DEFAULT '{}',
    is_service      boolean NOT NULL DEFAULT false,
    acts_for        uuid REFERENCES users(id) ON DELETE CASCADE, -- compte de service : propriétaire des données (ADR-010)
    created_at      timestamptz NOT NULL DEFAULT now(),
    last_seen_at    timestamptz
);

CREATE TABLE web_sessions (
    id_hash         bytea PRIMARY KEY,               -- SHA-256 de l'identifiant de session
    user_id         uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    csrf_token      text NOT NULL,
    id_token        text,                            -- pour la déconnexion RP-initiated
    created_at      timestamptz NOT NULL DEFAULT now(),
    last_seen_at    timestamptz NOT NULL DEFAULT now(),
    expires_at      timestamptz NOT NULL,
    user_agent      text,
    ip              text
);
CREATE INDEX web_sessions_user_idx ON web_sessions(user_id);
CREATE INDEX web_sessions_expires_idx ON web_sessions(expires_at);

-- Etat transitoire du flux OIDC (state, nonce, PKCE verifier) : 10 minutes maximum.
CREATE TABLE oidc_login_states (
    state           text PRIMARY KEY,
    nonce           text NOT NULL,
    pkce_verifier   text NOT NULL,
    return_to       text NOT NULL DEFAULT '/',
    created_at      timestamptz NOT NULL DEFAULT now()
);

CREATE TABLE audit_events (
    id              bigserial PRIMARY KEY,
    at              timestamptz NOT NULL DEFAULT now(),
    user_id         uuid REFERENCES users(id) ON DELETE SET NULL,
    action          text NOT NULL,
    target_type     text,
    target_id       text,
    outcome         text NOT NULL DEFAULT 'success',
    ip              text,
    details         jsonb NOT NULL DEFAULT '{}'
);
CREATE INDEX audit_events_at_idx ON audit_events(at DESC);
CREATE INDEX audit_events_user_idx ON audit_events(user_id, at DESC);

-- ---------------------------------------------------------------- médias
CREATE TABLE assets (
    id              uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    owner_id        uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    project_id      uuid,                            -- FK ajoutée après projects
    kind            text NOT NULL CHECK (kind IN ('image','video','audio','subtitle','document','other')),
    name            text NOT NULL,
    storage_key     text NOT NULL UNIQUE,
    mime            text NOT NULL,
    size_bytes      bigint NOT NULL CHECK (size_bytes >= 0),
    sha256          text NOT NULL,
    duration_ms     integer,
    width           integer,
    height          integer,
    source          text NOT NULL CHECK (source IN ('upload','generated','render','import')),
    maturity        text NOT NULL DEFAULT 'real' CHECK (maturity IN ('real','simulated')),
    job_id          uuid,
    retention       text NOT NULL DEFAULT 'keep' CHECK (retention IN ('keep','draft','intermediate')),
    expires_at      timestamptz,
    tags            text[] NOT NULL DEFAULT '{}',
    metadata        jsonb NOT NULL DEFAULT '{}',
    created_at      timestamptz NOT NULL DEFAULT now(),
    deleted_at      timestamptz
);
CREATE INDEX assets_owner_idx ON assets(owner_id, created_at DESC) WHERE deleted_at IS NULL;
CREATE INDEX assets_project_idx ON assets(project_id) WHERE deleted_at IS NULL;
CREATE INDEX assets_expires_idx ON assets(expires_at) WHERE expires_at IS NOT NULL AND deleted_at IS NULL;

-- ---------------------------------------------------------------- marques & projets
CREATE TABLE brands (
    id              uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    owner_id        uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    name            text NOT NULL,
    description     text NOT NULL DEFAULT '',
    tone            text NOT NULL DEFAULT '',
    audience        text NOT NULL DEFAULT '',
    colors          jsonb NOT NULL DEFAULT '[]',
    fonts           jsonb NOT NULL DEFAULT '[]',
    logo_asset_id   uuid REFERENCES assets(id) ON DELETE SET NULL,
    guidelines      text NOT NULL DEFAULT '',
    website         text,
    created_at      timestamptz NOT NULL DEFAULT now(),
    updated_at      timestamptz NOT NULL DEFAULT now(),
    UNIQUE (owner_id, name)
);

CREATE TABLE products (
    id              uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    owner_id        uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    brand_id        uuid REFERENCES brands(id) ON DELETE SET NULL,
    name            text NOT NULL,
    description     text NOT NULL DEFAULT '',
    benefits        text[] NOT NULL DEFAULT '{}',
    price_text      text,
    url             text,
    affiliate_url   text,
    reference_asset_ids uuid[] NOT NULL DEFAULT '{}',
    created_at      timestamptz NOT NULL DEFAULT now(),
    updated_at      timestamptz NOT NULL DEFAULT now()
);

CREATE TABLE projects (
    id              uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    owner_id        uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    brand_id        uuid REFERENCES brands(id) ON DELETE SET NULL,
    name            text NOT NULL,
    description     text NOT NULL DEFAULT '',
    status          text NOT NULL DEFAULT 'active' CHECK (status IN ('active','archived')),
    budget_limit_micros bigint CHECK (budget_limit_micros IS NULL OR budget_limit_micros >= 0),
    created_at      timestamptz NOT NULL DEFAULT now(),
    updated_at      timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX projects_owner_idx ON projects(owner_id, updated_at DESC);
ALTER TABLE assets ADD CONSTRAINT assets_project_fk FOREIGN KEY (project_id) REFERENCES projects(id) ON DELETE SET NULL;

-- Briefs et scripts versionnés (MC-01, MC-02)
CREATE TABLE scripts (
    id              uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    owner_id        uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    project_id      uuid NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
    lineage_id      uuid NOT NULL,                   -- même valeur pour toutes les versions
    version         integer NOT NULL DEFAULT 1,
    title           text NOT NULL,
    brief           jsonb NOT NULL DEFAULT '{}',
    hook            text NOT NULL DEFAULT '',
    body            text NOT NULL DEFAULT '',
    cta             text NOT NULL DEFAULT '',
    scenes          jsonb NOT NULL DEFAULT '[]',
    language        text NOT NULL DEFAULT 'fr',
    platform        text,
    duration_s      integer,
    source          text NOT NULL DEFAULT 'manual' CHECK (source IN ('manual','generated')),
    job_id          uuid,
    created_at      timestamptz NOT NULL DEFAULT now(),
    UNIQUE (lineage_id, version)
);
CREATE INDEX scripts_project_idx ON scripts(project_id, created_at DESC);

-- ---------------------------------------------------------------- personnages et voix
CREATE TABLE voices (
    id              uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    owner_id        uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    name            text NOT NULL,
    provider_id     text NOT NULL,
    provider_voice_id text NOT NULL,
    language        text NOT NULL DEFAULT 'fr',
    gender          text,
    description     text NOT NULL DEFAULT '',
    settings        jsonb NOT NULL DEFAULT '{}',   -- débit, stabilité, émotion…
    is_cloned       boolean NOT NULL DEFAULT false,
    consent_status  text NOT NULL DEFAULT 'not_required' CHECK (consent_status IN ('not_required','pending','granted','revoked')),
    consent_asset_id uuid REFERENCES assets(id) ON DELETE SET NULL,
    sample_asset_id uuid REFERENCES assets(id) ON DELETE SET NULL,
    created_at      timestamptz NOT NULL DEFAULT now(),
    updated_at      timestamptz NOT NULL DEFAULT now(),
    -- SE-11 : pas de voix clonée ni de consentement « accordé » sans justificatif
    CONSTRAINT voices_consent_ck CHECK ((NOT is_cloned AND consent_status <> 'granted') OR consent_asset_id IS NOT NULL)
);

CREATE TABLE actors (
    id              uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    owner_id        uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    name            text NOT NULL,
    description     text NOT NULL DEFAULT '',
    persona         text NOT NULL DEFAULT '',
    traits          jsonb NOT NULL DEFAULT '{}',  -- âge, morphologie, cheveux, yeux, style…
    identity_prompt text NOT NULL DEFAULT '',
    negative_prompt text NOT NULL DEFAULT '',
    seed            bigint,
    default_voice_id uuid REFERENCES voices(id) ON DELETE SET NULL,
    kind            text NOT NULL DEFAULT 'synthetic' CHECK (kind IN ('synthetic','real_person')),
    consent_status  text NOT NULL DEFAULT 'not_required' CHECK (consent_status IN ('not_required','pending','granted','revoked')),
    consent_asset_id uuid REFERENCES assets(id) ON DELETE SET NULL,
    rights_notes    text NOT NULL DEFAULT '',
    version         integer NOT NULL DEFAULT 1,
    created_at      timestamptz NOT NULL DEFAULT now(),
    updated_at      timestamptz NOT NULL DEFAULT now(),
    -- SE-11 : personne réelle ou consentement « accordé » ⇒ justificatif obligatoire
    CONSTRAINT actors_consent_ck CHECK ((kind <> 'real_person' AND consent_status <> 'granted') OR consent_asset_id IS NOT NULL)
);

CREATE TABLE actor_references (
    actor_id        uuid NOT NULL REFERENCES actors(id) ON DELETE CASCADE,
    asset_id        uuid NOT NULL REFERENCES assets(id) ON DELETE CASCADE,
    view            text NOT NULL DEFAULT 'face' CHECK (view IN ('face','profile','three_quarter','full_body','other')),
    is_primary      boolean NOT NULL DEFAULT false,
    created_at      timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (actor_id, asset_id)
);

-- ---------------------------------------------------------------- catalogue IA
CREATE TABLE providers (
    id              text PRIMARY KEY,                 -- ex. mock, runpod, openai, fal
    name            text NOT NULL,
    kind            text NOT NULL CHECK (kind IN ('local','runpod','commercial','mock')),
    enabled         boolean NOT NULL DEFAULT false,
    maturity        text NOT NULL DEFAULT 'simulated' CHECK (maturity IN ('simulated','integrated','validated')),
    validated_at    timestamptz,
    validation_note text,
    config          jsonb NOT NULL DEFAULT '{}',      -- non secret uniquement
    secret_env      text,                             -- nom de la variable d'environnement de la clé
    monthly_cap_micros bigint,
    currency        text NOT NULL DEFAULT 'USD',
    created_at      timestamptz NOT NULL DEFAULT now(),
    updated_at      timestamptz NOT NULL DEFAULT now()
);

CREATE TABLE models (
    id              uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    provider_id     text NOT NULL REFERENCES providers(id) ON DELETE CASCADE,
    slug            text NOT NULL,                    -- identifiant interne stable
    name            text NOT NULL,
    version         text NOT NULL DEFAULT '',
    remote_id       text NOT NULL,                    -- id côté fournisseur / endpoint RunPod
    capabilities    text[] NOT NULL,
    input_formats   text[] NOT NULL DEFAULT '{}',
    output_formats  text[] NOT NULL DEFAULT '{}',
    languages       text[] NOT NULL DEFAULT '{}',
    license         text NOT NULL DEFAULT 'unknown',
    commercial_use  text NOT NULL DEFAULT 'unknown' CHECK (commercial_use IN ('yes','no','restricted','unknown')),
    pricing         jsonb NOT NULL DEFAULT '{}',      -- {unit, price_micros, currency, min_charge_micros}
    pricing_overridden boolean NOT NULL DEFAULT false,
    gpu             jsonb NOT NULL DEFAULT '{}',      -- {type, vram_gb, max_workers, active_workers, idle_timeout_s}
    params          jsonb NOT NULL DEFAULT '{}',      -- paramètres par défaut
    enabled         boolean NOT NULL DEFAULT true,
    trusted         boolean NOT NULL DEFAULT false,   -- autorisé en sélection auto sans échantillons
    availability    text NOT NULL DEFAULT 'unknown' CHECK (availability IN ('available','degraded','unavailable','unknown')),
    avg_latency_ms  integer,
    success_rate    double precision,
    quality_score   double precision,                 -- /100
    quality_samples integer NOT NULL DEFAULT 0,
    total_runs      integer NOT NULL DEFAULT 0,
    failed_runs     integer NOT NULL DEFAULT 0,
    notes           text NOT NULL DEFAULT '',
    created_at      timestamptz NOT NULL DEFAULT now(),
    updated_at      timestamptz NOT NULL DEFAULT now(),
    UNIQUE (provider_id, slug, version)
);
CREATE INDEX models_caps_idx ON models USING gin(capabilities);

CREATE TABLE fx_rates (
    currency        text PRIMARY KEY,
    to_reference    double precision NOT NULL CHECK (to_reference > 0), -- 1 unité = x devise de référence
    updated_at      timestamptz NOT NULL DEFAULT now()
);

-- ---------------------------------------------------------------- jobs
CREATE TABLE jobs (
    id              uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    owner_id        uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    project_id      uuid REFERENCES projects(id) ON DELETE SET NULL,
    parent_id       uuid REFERENCES jobs(id) ON DELETE CASCADE,
    kind            text NOT NULL,
    queue           text NOT NULL DEFAULT 'ai' CHECK (queue IN ('ai','render','system')),
    status          text NOT NULL CHECK (status IN ('awaiting_confirmation','queued','running','waiting_provider','succeeded','failed','canceled')),
    priority        smallint NOT NULL DEFAULT 0,
    input           jsonb NOT NULL DEFAULT '{}',
    constraints     jsonb NOT NULL DEFAULT '{}',
    output          jsonb,
    error           jsonb,
    selection_mode  text NOT NULL DEFAULT 'balanced',
    model_id        uuid REFERENCES models(id) ON DELETE SET NULL,
    candidates      uuid[] NOT NULL DEFAULT '{}',     -- ordre de repli
    provider_job_id text,
    idempotency_key text,
    cost_cap_micros bigint,
    estimated_micros bigint NOT NULL DEFAULT 0,
    currency        text NOT NULL DEFAULT 'EUR',
    progress        smallint NOT NULL DEFAULT 0 CHECK (progress BETWEEN 0 AND 100),
    attempts        integer NOT NULL DEFAULT 0,
    max_attempts    integer NOT NULL DEFAULT 3,
    run_after       timestamptz NOT NULL DEFAULT now(),
    lease_owner     text,
    lease_until     timestamptz,
    heartbeat_at    timestamptz,
    cancel_requested boolean NOT NULL DEFAULT false,
    production_type text,
    created_at      timestamptz NOT NULL DEFAULT now(),
    updated_at      timestamptz NOT NULL DEFAULT now(),
    started_at      timestamptz,
    finished_at     timestamptz
);
CREATE UNIQUE INDEX jobs_idem_idx ON jobs(owner_id, idempotency_key) WHERE idempotency_key IS NOT NULL;
CREATE INDEX jobs_claim_idx ON jobs(queue, priority DESC, run_after) WHERE status = 'queued';
CREATE INDEX jobs_lease_idx ON jobs(lease_until) WHERE status IN ('running','waiting_provider');
CREATE INDEX jobs_owner_idx ON jobs(owner_id, created_at DESC);
CREATE INDEX jobs_parent_idx ON jobs(parent_id);

CREATE TABLE job_attempts (
    id              uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    job_id          uuid NOT NULL REFERENCES jobs(id) ON DELETE CASCADE,
    attempt_no      integer NOT NULL,
    model_id        uuid REFERENCES models(id) ON DELETE SET NULL,
    provider_job_id text,
    status          text NOT NULL,
    worker          text,
    started_at      timestamptz NOT NULL DEFAULT now(),
    finished_at     timestamptz,
    billed_ms       bigint,
    cost_micros     bigint,
    currency        text,
    error           jsonb,
    request         jsonb NOT NULL DEFAULT '{}',      -- prompt, seed, paramètres (traçabilité)
    UNIQUE (job_id, attempt_no)
);

CREATE TABLE job_events (
    id              bigserial PRIMARY KEY,
    job_id          uuid NOT NULL REFERENCES jobs(id) ON DELETE CASCADE,
    owner_id        uuid NOT NULL,
    at              timestamptz NOT NULL DEFAULT now(),
    kind            text NOT NULL,
    data            jsonb NOT NULL DEFAULT '{}'
);
CREATE INDEX job_events_owner_idx ON job_events(owner_id, id);
CREATE INDEX job_events_job_idx ON job_events(job_id, id);

-- Webhooks / callbacks fournisseurs dédupliqués
CREATE TABLE provider_callbacks (
    provider_id     text NOT NULL,
    dedup_key       text NOT NULL,
    received_at     timestamptz NOT NULL DEFAULT now(),
    payload         jsonb NOT NULL,
    PRIMARY KEY (provider_id, dedup_key)
);

-- ---------------------------------------------------------------- finances
CREATE TABLE budgets (
    id              uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    owner_id        uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    scope           text NOT NULL CHECK (scope IN ('monthly','project','job_default','tests')),
    project_id      uuid REFERENCES projects(id) ON DELETE CASCADE,
    limit_micros    bigint NOT NULL CHECK (limit_micros >= 0),
    alert_ratio     double precision NOT NULL DEFAULT 0.7 CHECK (alert_ratio > 0 AND alert_ratio <= 1),
    confirm_threshold_micros bigint,
    currency        text NOT NULL DEFAULT 'EUR',
    created_at      timestamptz NOT NULL DEFAULT now(),
    updated_at      timestamptz NOT NULL DEFAULT now()
);
CREATE UNIQUE INDEX budgets_scope_idx ON budgets(owner_id, scope, COALESCE(project_id, '00000000-0000-0000-0000-000000000000'::uuid));

CREATE TABLE cost_ledger (
    id              uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    owner_id        uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    project_id      uuid REFERENCES projects(id) ON DELETE SET NULL,
    job_id          uuid REFERENCES jobs(id) ON DELETE SET NULL DEFERRABLE INITIALLY DEFERRED, -- réservé avant l'insertion du job (même transaction)
    attempt_id      uuid REFERENCES job_attempts(id) ON DELETE SET NULL,
    provider_id     text,
    model_id        uuid REFERENCES models(id) ON DELETE SET NULL,
    production_type text,
    entry_type      text NOT NULL CHECK (entry_type IN ('reserved','released','actual','pending_confirmation','adjustment')),
    amount_micros   bigint NOT NULL,                  -- en devise d'origine
    currency        text NOT NULL,
    reference_micros bigint NOT NULL,                 -- converti dans la devise de référence
    gpu_ms          bigint,
    is_test         boolean NOT NULL DEFAULT false,
    note            text,
    invoice_ref     text,
    created_at      timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX cost_ledger_owner_idx ON cost_ledger(owner_id, created_at DESC);
CREATE INDEX cost_ledger_job_idx ON cost_ledger(job_id);
CREATE INDEX cost_ledger_project_idx ON cost_ledger(project_id);

-- ---------------------------------------------------------------- montage
CREATE TABLE edits (
    id              uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    owner_id        uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    project_id      uuid NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
    name            text NOT NULL,
    timeline        jsonb NOT NULL,
    version         integer NOT NULL DEFAULT 1,
    created_at      timestamptz NOT NULL DEFAULT now(),
    updated_at      timestamptz NOT NULL DEFAULT now()
);

CREATE TABLE renders (
    id              uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    owner_id        uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    project_id      uuid REFERENCES projects(id) ON DELETE SET NULL,
    edit_id         uuid REFERENCES edits(id) ON DELETE SET NULL,
    job_id          uuid REFERENCES jobs(id) ON DELETE SET NULL,
    format          text NOT NULL,
    timeline        jsonb NOT NULL,                   -- instantané rendu
    output_asset_id uuid REFERENCES assets(id) ON DELETE SET NULL,
    subtitle_asset_id uuid REFERENCES assets(id) ON DELETE SET NULL,
    probe           jsonb,
    approved_at     timestamptz,
    created_at      timestamptz NOT NULL DEFAULT now()
);

-- ---------------------------------------------------------------- benchmarks
CREATE TABLE benchmarks (
    id              uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    owner_id        uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    name            text NOT NULL,
    capability      text NOT NULL,
    grid            text NOT NULL,                    -- avatar_video, voice, image, product
    inputs          jsonb NOT NULL,                   -- jeux d'entrées identiques
    model_ids       uuid[] NOT NULL,
    repetitions     integer NOT NULL DEFAULT 1 CHECK (repetitions BETWEEN 1 AND 10),
    budget_cap_micros bigint NOT NULL,
    status          text NOT NULL DEFAULT 'draft' CHECK (status IN ('draft','running','scoring','completed','canceled','failed')),
    summary         jsonb,
    created_at      timestamptz NOT NULL DEFAULT now(),
    updated_at      timestamptz NOT NULL DEFAULT now()
);

CREATE TABLE benchmark_runs (
    id              uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    benchmark_id    uuid NOT NULL REFERENCES benchmarks(id) ON DELETE CASCADE,
    model_id        uuid NOT NULL REFERENCES models(id) ON DELETE CASCADE,
    input_index     integer NOT NULL,
    repetition      integer NOT NULL,
    blind_label     text NOT NULL,
    job_id          uuid REFERENCES jobs(id) ON DELETE SET NULL,
    output_asset_id uuid REFERENCES assets(id) ON DELETE SET NULL,
    status          text NOT NULL DEFAULT 'pending',
    duration_ms     bigint,
    cost_micros     bigint,
    auto_scores     jsonb,
    human_scores    jsonb,
    blocking_flags  text[] NOT NULL DEFAULT '{}',
    final_score     double precision,
    created_at      timestamptz NOT NULL DEFAULT now(),
    UNIQUE (benchmark_id, model_id, input_index, repetition)
);

-- ---------------------------------------------------------------- publicité & marketing
CREATE TABLE campaigns (
    id              uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    owner_id        uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    brand_id        uuid REFERENCES brands(id) ON DELETE SET NULL,
    project_id      uuid REFERENCES projects(id) ON DELETE SET NULL,
    product_id      uuid REFERENCES products(id) ON DELETE SET NULL,
    name            text NOT NULL,
    objective       text NOT NULL DEFAULT '',
    audience        text NOT NULL DEFAULT '',
    offer           text NOT NULL DEFAULT '',
    platforms       text[] NOT NULL DEFAULT '{}',
    is_affiliate    boolean NOT NULL DEFAULT false,
    starts_on       date,
    ends_on         date,
    status          text NOT NULL DEFAULT 'draft' CHECK (status IN ('draft','active','paused','completed')),
    created_at      timestamptz NOT NULL DEFAULT now(),
    updated_at      timestamptz NOT NULL DEFAULT now()
);

CREATE TABLE ad_variants (
    id              uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    owner_id        uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    campaign_id     uuid NOT NULL REFERENCES campaigns(id) ON DELETE CASCADE,
    label           text NOT NULL,                    -- A, B, C…
    template        text NOT NULL,                    -- ugc, facebook_feed, tiktok, reels, shorts, affiliate
    angle           text NOT NULL DEFAULT '',
    audience        text NOT NULL DEFAULT '',
    hook            text NOT NULL DEFAULT '',
    cta             text NOT NULL DEFAULT '',
    format          text NOT NULL DEFAULT '9:16',
    script_id       uuid REFERENCES scripts(id) ON DELETE SET NULL,
    render_id       uuid REFERENCES renders(id) ON DELETE SET NULL,
    job_id          uuid REFERENCES jobs(id) ON DELETE SET NULL,
    status          text NOT NULL DEFAULT 'draft',
    created_at      timestamptz NOT NULL DEFAULT now()
);

CREATE TABLE calendar_entries (
    id              uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    owner_id        uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    brand_id        uuid REFERENCES brands(id) ON DELETE SET NULL,
    campaign_id     uuid REFERENCES campaigns(id) ON DELETE SET NULL,
    title           text NOT NULL,
    notes           text NOT NULL DEFAULT '',
    platform        text,
    planned_for     timestamptz NOT NULL,
    status          text NOT NULL DEFAULT 'idea' CHECK (status IN ('idea','in_production','ready','published','canceled')),
    created_at      timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX calendar_entries_owner_idx ON calendar_entries(owner_id, planned_for);

CREATE TABLE publications (
    id              uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    owner_id        uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    variant_id      uuid REFERENCES ad_variants(id) ON DELETE SET NULL,
    render_id       uuid REFERENCES renders(id) ON DELETE SET NULL,
    calendar_entry_id uuid REFERENCES calendar_entries(id) ON DELETE SET NULL,
    platform        text NOT NULL,
    caption         text NOT NULL DEFAULT '',
    ai_disclosure   boolean NOT NULL DEFAULT true,
    affiliate_disclosure boolean NOT NULL DEFAULT false,
    rights_checked  boolean NOT NULL DEFAULT false,
    status          text NOT NULL DEFAULT 'draft' CHECK (status IN ('draft','approved','scheduled','publishing','published','failed','exported','canceled')),
    scheduled_at    timestamptz,
    approved_by     uuid REFERENCES users(id) ON DELETE SET NULL,
    approved_at     timestamptz,
    published_at    timestamptz,
    external_id     text,
    external_url    text,
    error           jsonb,
    created_at      timestamptz NOT NULL DEFAULT now(),
    updated_at      timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX publications_sched_idx ON publications(scheduled_at) WHERE status = 'scheduled';

CREATE TABLE performance_metrics (
    id              uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    owner_id        uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    publication_id  uuid REFERENCES publications(id) ON DELETE CASCADE,
    variant_id      uuid REFERENCES ad_variants(id) ON DELETE CASCADE,
    measure_type    text NOT NULL CHECK (measure_type IN ('organic','paid','intrinsic')),
    source          text NOT NULL DEFAULT 'manual',   -- manual, api:<plateforme>
    captured_at     timestamptz NOT NULL DEFAULT now(),
    impressions     bigint,
    views           bigint,
    clicks          bigint,
    conversions     bigint,
    spend_micros    bigint,
    currency        text,
    watch_time_ms   bigint,
    raw             jsonb NOT NULL DEFAULT '{}'
);

-- ---------------------------------------------------------------- réglages
CREATE TABLE settings (
    owner_id        uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    key             text NOT NULL,
    value           jsonb NOT NULL,
    updated_at      timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (owner_id, key)
);
