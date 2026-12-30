-- Enedi platform: accounts admin and community store review.
-- Applies on top of schema.sql (same project, branch and database).
--
-- Admins are Neon Auth users whose Better Auth role includes `admin`
-- (Studio > Users > Make admin, or the Neon Console). Banned admins lose it.
--
-- `platform/services` (`accounts::is_admin_user`) owns this decision for
-- Studio and the shop/socialsync adapters. The functions below stay as the
-- Postgres row-level security guard. They apply the same rule.

create or replace function public.is_admin_user(uid text) returns boolean
language sql stable security definer set search_path = ''
as $$ select exists (
  select 1 from neon_auth."user" u
  where u.id::text = uid
    and 'admin' = any(string_to_array(replace(coalesce(u.role, ''), ' ', ''), ','))
    and not coalesce(u.banned, false)
) $$;

create or replace function public.is_platform_admin() returns boolean
language sql stable security definer set search_path = ''
as $$ select public.is_admin_user(auth.user_id()) $$;

-- Facts only. Callers pass role, banned, and email_verified to Rust.
create or replace function public.account_facts(uid text) returns jsonb
language sql stable security definer set search_path = ''
as $$
  select jsonb_build_object(
    'role', coalesce(u.role, 'user'),
    'banned', coalesce(u.banned, false),
    'email_verified', coalesce(u."emailVerified", false)
  )
  from neon_auth."user" u where u.id::text = uid
$$;

revoke all on function public.is_admin_user(text) from public, anonymous, authenticated;
revoke all on function public.account_facts(text) from public, anonymous, authenticated;
grant execute on function public.is_admin_user(text) to socialsync;
grant execute on function public.account_facts(text) to socialsync;

-- Store ---------------------------------------------------------------------

-- One row per uploaded version. Sellers read their own rows; every write goes
-- through the `shop` function (role shopsvc), which hashes the package and
-- runs the automatic checks before a row can be pending.
create table if not exists public.shop_submissions (
  id             uuid primary key default gen_random_uuid(),
  owner_id       text not null,
  owner_name     text not null default '',
  kind           text not null check (kind in ('scenario', 'ruleset')),
  item_id        text not null check (length(item_id) between 1 and 200),
  title          text not null check (length(title) between 1 and 200),
  summary        text not null default '' check (length(summary) <= 4000),
  credits        jsonb not null default '{}',
  declarations   jsonb not null default '{}',
  version        integer not null default 1,
  status         text not null default 'draft' check (status in
                   ('draft', 'pending', 'changes_requested', 'approved', 'rejected', 'withdrawn', 'removed', 'superseded')),
  risk           text not null default '' check (risk in ('', 'low', 'medium', 'high')),
  package_key    text not null default '',
  package_sha256 text not null default '',
  package_bytes  bigint not null default 0,
  cover_key      text not null default '',
  files          jsonb not null default '[]',
  review_note    text not null default '',
  reviewed_by    text,
  reviewed_at    timestamptz,
  submitted_at   timestamptz,
  approved_at    timestamptz,
  created_at     timestamptz not null default now(),
  updated_at     timestamptz not null default now()
);

-- Automatic check results: admin-only (sellers see the review note instead).
create table if not exists public.shop_checks (
  submission_id uuid primary key references public.shop_submissions (id) on delete cascade,
  flags         jsonb not null default '[]',
  duplicates    jsonb not null default '[]',
  ai            jsonb not null default '{}',
  seller        jsonb not null default '{}',
  fingerprint   jsonb not null default '{}',
  ran_at        timestamptz not null default now()
);

-- Audit trail of review actions and seller events.
create table if not exists public.shop_events (
  id            bigint generated always as identity primary key,
  submission_id uuid not null references public.shop_submissions (id) on delete cascade,
  actor_id      text not null default '',
  action        text not null,
  note          text not null default '',
  at            timestamptz not null default now()
);

create table if not exists public.shop_reports (
  id            uuid primary key default gen_random_uuid(),
  submission_id uuid not null references public.shop_submissions (id) on delete cascade,
  reporter_id   text not null default auth.user_id(),
  reason        text not null check (reason in ('copyright', 'stolen', 'ai_slop', 'offensive', 'broken', 'other')),
  details       text not null default '' check (length(details) <= 2000),
  status        text not null default 'open' check (status in ('open', 'resolved', 'dismissed')),
  resolution    text not null default '',
  resolved_by   text,
  resolved_at   timestamptz,
  created_at    timestamptz not null default now(),
  unique (submission_id, reporter_id)
);

-- Fingerprints of the built-in catalog (scenarios, rulesets, art) so uploads
-- that copy shipped content are caught. Loaded by platform/functions/shop.
create table if not exists public.catalog_fingerprints (
  item_key    text primary key,
  title       text not null default '',
  fingerprint jsonb not null default '{}',
  updated_at  timestamptz not null default now()
);

-- What the seller plans to ask, in the smallest unit of their own currency (pence, whole yen).
-- Nothing is charged: 0 means free. Studio converts it to the buyer's currency for display.
alter table public.shop_submissions add column if not exists price_minor integer not null default 0
  check (price_minor between 0 and 1000000000);
alter table public.shop_submissions add column if not exists price_currency text not null default 'USD'
  check (price_currency ~ '^[A-Z]{3}$');

create index if not exists shop_submissions_status_idx on public.shop_submissions (status, submitted_at);
create index if not exists shop_submissions_owner_idx on public.shop_submissions (owner_id, kind, item_id);
create index if not exists shop_submissions_package_sha_idx on public.shop_submissions (package_sha256);
create index if not exists shop_reports_status_idx on public.shop_reports (status, created_at);

drop trigger if exists shop_submissions_touch on public.shop_submissions;
create trigger shop_submissions_touch before update on public.shop_submissions for each row execute function public.touch_updated_at();

alter table public.shop_submissions     enable row level security;
alter table public.shop_checks          enable row level security;
alter table public.shop_events          enable row level security;
alter table public.shop_reports         enable row level security;
alter table public.catalog_fingerprints enable row level security;

revoke all on public.shop_submissions, public.shop_checks, public.shop_events, public.shop_reports, public.catalog_fingerprints from anonymous, authenticated;
grant select on public.shop_submissions, public.shop_checks, public.shop_events to authenticated;
grant select, insert on public.shop_reports to authenticated;
grant update (status, resolution, resolved_by, resolved_at) on public.shop_reports to authenticated;

drop policy if exists sellers_and_admins_read on public.shop_submissions;
create policy sellers_and_admins_read on public.shop_submissions for select to authenticated
  using (owner_id = auth.user_id() or public.is_platform_admin());
drop policy if exists admins_read on public.shop_checks;
create policy admins_read on public.shop_checks for select to authenticated using (public.is_platform_admin());
drop policy if exists sellers_and_admins_read on public.shop_events;
drop policy if exists admins_read on public.shop_events;
create policy admins_read on public.shop_events for select to authenticated using (public.is_platform_admin());

-- Players report approved listings once each; only admins see or resolve reports.
drop policy if exists players_report on public.shop_reports;
create policy players_report on public.shop_reports for insert to authenticated
  with check (auth.user_id() is not null and reporter_id = auth.user_id() and status = 'open'
    and exists (select 1 from public.shop_submissions s where s.id = submission_id and s.status = 'approved'));
drop policy if exists admins_read on public.shop_reports;
create policy admins_read on public.shop_reports for select to authenticated
  using (public.is_platform_admin() or reporter_id = auth.user_id());
drop policy if exists admins_resolve on public.shop_reports;
create policy admins_resolve on public.shop_reports for update to authenticated
  using (public.is_platform_admin()) with check (public.is_platform_admin());

-- Listings an admin edits -----------------------------------------------------

-- Pictures an admin chose for a listing. Shown to everyone, like the listing.
create table if not exists public.shop_pictures (
  id         uuid primary key default gen_random_uuid(),
  data       text not null check (length(data) between 1 and 1400000),
  created_by text not null default '',
  created_at timestamptz not null default now()
);

-- How the Shop shows the scenarios and rule sets that come with the app. An item
-- with no row is shown the way the app describes it, and so is each null column.
-- The app applies this to the Shop only: a hidden item still opens and plays.
create table if not exists public.shop_catalog (
  kind           text not null check (kind in ('scenario', 'ruleset')),
  item_id        text not null check (length(item_id) between 1 and 200),
  hidden         boolean not null default false,
  title          text check (length(title) between 1 and 200),
  summary        text check (length(summary) <= 4000),
  credits        jsonb check (jsonb_typeof(credits) = 'object' and length(credits::text) <= 4000),
  price_minor    integer check (price_minor between 0 and 1000000000),
  price_currency text check (price_currency ~ '^[A-Z]{3}$'),
  picture_id     uuid references public.shop_pictures (id),
  updated_at     timestamptz not null default now(),
  primary key (kind, item_id)
);

-- Who changed which listing, and what it said before and after. Admin-only.
create table if not exists public.shop_edits (
  id            bigint generated always as identity primary key,
  kind          text not null,
  item_id       text not null,
  submission_id uuid references public.shop_submissions (id) on delete set null,
  actor_id      text not null,
  before        jsonb not null default '{}',
  after         jsonb not null default '{}',
  at            timestamptz not null default now()
);

alter table public.shop_pictures enable row level security;
alter table public.shop_catalog  enable row level security;
alter table public.shop_edits    enable row level security;
revoke all on public.shop_pictures, public.shop_catalog, public.shop_edits from anonymous, authenticated, shopsvc, socialsync;
grant select (id, data) on public.shop_pictures to anonymous, authenticated;
grant select on public.shop_catalog to anonymous, authenticated;
grant select on public.shop_edits to authenticated;
drop policy if exists everyone_reads on public.shop_pictures;
create policy everyone_reads on public.shop_pictures for select to anonymous, authenticated using (true);
drop policy if exists everyone_reads on public.shop_catalog;
create policy everyone_reads on public.shop_catalog for select to anonymous, authenticated using (true);
drop policy if exists admins_read on public.shop_edits;
create policy admins_read on public.shop_edits for select to authenticated using (public.is_platform_admin());

-- Nobody holds a write grant on the three tables above. These functions are the
-- only way in, and each one checks the account itself.
create or replace function public.admin_add_picture(data text) returns uuid
language plpgsql security definer set search_path = ''
as $$
declare made uuid;
begin
  if not public.is_platform_admin() then
    raise exception 'admins only' using errcode = '42501';
  end if;
  insert into public.shop_pictures (data, created_by) values (admin_add_picture.data, auth.user_id())
  returning id into made;
  return made;
end $$;

create or replace function public.admin_hide_catalog(item_kind text, item text, hide boolean) returns void
language plpgsql security definer set search_path = ''
as $$
declare was boolean;
begin
  if not public.is_platform_admin() then
    raise exception 'admins only' using errcode = '42501';
  end if;
  select c.hidden into was from public.shop_catalog c where c.kind = item_kind and c.item_id = item for update;
  insert into public.shop_catalog as c (kind, item_id, hidden) values (item_kind, item, hide)
  on conflict (kind, item_id) do update set hidden = excluded.hidden, updated_at = now();
  insert into public.shop_edits (kind, item_id, actor_id, before, after)
  values (item_kind, item, auth.user_id(),
          jsonb_build_object('hidden', coalesce(was, false)), jsonb_build_object('hidden', hide));
end $$;

-- A null puts that part back to what the app itself says.
create or replace function public.admin_edit_catalog(
  item_kind text, item text, new_title text, new_summary text, new_credits jsonb,
  new_price_minor integer, new_price_currency text, new_picture uuid) returns void
language plpgsql security definer set search_path = ''
as $$
declare was jsonb; now_is jsonb;
begin
  if not public.is_platform_admin() then
    raise exception 'admins only' using errcode = '42501';
  end if;
  select to_jsonb(c) into was from public.shop_catalog c where c.kind = item_kind and c.item_id = item for update;
  insert into public.shop_catalog as c
    (kind, item_id, title, summary, credits, price_minor, price_currency, picture_id)
  values (item_kind, item, new_title, new_summary, new_credits, new_price_minor, new_price_currency, new_picture)
  on conflict (kind, item_id) do update set
    title = excluded.title, summary = excluded.summary, credits = excluded.credits,
    price_minor = excluded.price_minor, price_currency = excluded.price_currency,
    picture_id = excluded.picture_id, updated_at = now()
  returning to_jsonb(c) into now_is;
  insert into public.shop_edits (kind, item_id, actor_id, before, after)
  values (item_kind, item, auth.user_id(), coalesce(was, '{}'), now_is);
end $$;

-- What a seller's approved listing says. The package they sent stays as it is.
create or replace function public.admin_edit_listing(
  submission uuid, new_title text, new_summary text, new_credits jsonb,
  new_price_minor integer, new_price_currency text, new_picture uuid) returns void
language plpgsql security definer set search_path = ''
as $$
declare
  was public.shop_submissions;
  parts constant text[] := array['title', 'summary', 'credits', 'price_minor', 'price_currency', 'picture_id'];
  before jsonb; after jsonb; changed text;
begin
  if not public.is_platform_admin() then
    raise exception 'admins only' using errcode = '42501';
  end if;
  select * into was from public.shop_submissions s where s.id = submission and s.status = 'approved' for update;
  if not found then
    raise exception 'That listing is not in the Shop.' using errcode = 'P0002';
  end if;
  if jsonb_typeof(new_credits) is distinct from 'object' or length(new_credits::text) > 4000 then
    raise exception 'Those credits cannot be stored.' using errcode = '22023';
  end if;
  update public.shop_submissions s set
    title = new_title, summary = new_summary, credits = new_credits,
    price_minor = new_price_minor, price_currency = new_price_currency, picture_id = new_picture
  where s.id = submission;
  select jsonb_object_agg(b.key, b.value), jsonb_object_agg(b.key, a.value)
    into before, after
  from jsonb_each(to_jsonb(was)) b
  join jsonb_each((select to_jsonb(s) from public.shop_submissions s where s.id = submission)) a on a.key = b.key
  where b.key = any(parts) and a.value is distinct from b.value;
  if after is null then
    return;
  end if;
  select string_agg(part, ', ' order by place) into changed
  from unnest(array['title', 'summary', 'credits', 'price', 'picture']) with ordinality as parts_of(part, place)
  where exists (select 1 from jsonb_object_keys(after) k where split_part(k, '_', 1) = part);
  insert into public.shop_edits (kind, item_id, submission_id, actor_id, before, after)
  values (was.kind, was.item_id, submission, auth.user_id(), before, after);
  insert into public.shop_events (submission_id, actor_id, action, note)
  values (submission, auth.user_id(), 'edited', changed);
end $$;

revoke all on function public.admin_add_picture(text),
  public.admin_hide_catalog(text, text, boolean),
  public.admin_edit_catalog(text, text, text, text, jsonb, integer, text, uuid),
  public.admin_edit_listing(uuid, text, text, jsonb, integer, text, uuid) from public, anonymous;
grant execute on function public.admin_add_picture(text),
  public.admin_hide_catalog(text, text, boolean),
  public.admin_edit_catalog(text, text, text, text, jsonb, integer, text, uuid),
  public.admin_edit_listing(uuid, text, text, jsonb, integer, text, uuid) to authenticated;

alter table public.shop_submissions add column if not exists picture_id uuid references public.shop_pictures (id);

-- What everyone sees in Shop > Community: the newest approved version of each item.
-- listing_key names one seller's item across versions without exposing their id.
drop view if exists public.shop_listings;
create view public.shop_listings with (security_barrier) as
select distinct on (s.owner_id, s.kind, s.item_id)
  s.id, s.kind, s.item_id, s.title, s.summary, s.credits, s.version,
  s.owner_name, s.package_bytes, s.package_sha256, (s.cover_key <> '') as has_cover, s.approved_at,
  md5(s.owner_id || '/' || s.kind || '/' || s.item_id) as listing_key,
  s.price_minor, s.price_currency, s.picture_id
from public.shop_submissions s
where s.status = 'approved'
order by s.owner_id, s.kind, s.item_id, s.version desc;
grant select on public.shop_listings to anonymous, authenticated;

-- shop function role: created read_write via the Neon API, narrowed here.
revoke insert, update, delete on public.news_posts, public.shop_releases, public.featured_scenarios,
  public.social_accounts, public.social_posts from shopsvc;
-- Roles replaced this table, and the live store no longer has it.
do $$ begin
  if to_regclass('public.platform_admins') is not null then
    revoke insert, update, delete on public.platform_admins from shopsvc;
  end if;
end $$;
revoke all on public.platform_secrets from shopsvc;
drop policy if exists shop_service on public.shop_submissions;
create policy shop_service on public.shop_submissions for all to shopsvc using (true) with check (true);
drop policy if exists shop_service on public.shop_checks;
create policy shop_service on public.shop_checks for all to shopsvc using (true) with check (true);
drop policy if exists shop_service on public.shop_events;
create policy shop_service on public.shop_events for all to shopsvc using (true) with check (true);
drop policy if exists shop_service on public.shop_reports;
create policy shop_service on public.shop_reports for all to shopsvc using (true) with check (true);
drop policy if exists shop_service on public.catalog_fingerprints;
create policy shop_service on public.catalog_fingerprints for all to shopsvc using (true) with check (true);

-- The shop function learns about a seller (name, age, verification, track
-- record) without reading neon_auth directly.
create or replace function public.seller_profile(uid text) returns jsonb
language sql stable security definer set search_path = ''
as $$
  select jsonb_build_object(
    'name', u.name,
    'email_verified', u."emailVerified",
    'created_at', u."createdAt",
    'banned', coalesce(u.banned, false),
    'role', coalesce(u.role, 'user'),
    'admin', public.is_admin_user(uid),
    'approved', (select count(*) from public.shop_submissions s where s.owner_id = uid and s.status in ('approved', 'superseded')),
    'rejected', (select count(*) from public.shop_submissions s where s.owner_id = uid and s.status in ('rejected', 'removed')),
    'reports', (select count(*) from public.shop_reports r join public.shop_submissions s on s.id = r.submission_id
                where s.owner_id = uid and r.status <> 'dismissed'))
  from neon_auth."user" u where u.id::text = uid
$$;
revoke all on function public.seller_profile(text) from public, anonymous, authenticated;
grant execute on function public.seller_profile(text) to shopsvc;
grant execute on function public.is_admin_user(text) to shopsvc;
grant execute on function public.account_facts(text) to shopsvc;

-- Users admin ---------------------------------------------------------------

create or replace function public.admin_stats() returns jsonb
language plpgsql stable security definer set search_path = ''
as $$
begin
  if not public.is_platform_admin() then
    raise exception 'admins only' using errcode = '42501';
  end if;
  return jsonb_build_object(
    'users',        (select count(*) from neon_auth."user"),
    'verified',     (select count(*) from neon_auth."user" where "emailVerified"),
    'admins',       (select count(*) from neon_auth."user" u where public.is_admin_user(u.id::text)),
    'banned',       (select count(*) from neon_auth."user" where coalesce(banned, false)),
    'new_this_week',(select count(*) from neon_auth."user" where "createdAt" > now() - interval '7 days'),
    'active_today', (select count(distinct "userId") from neon_auth.session where "updatedAt" > now() - interval '24 hours'),
    'pending_reviews', (select count(*) from public.shop_submissions where status = 'pending'),
    'open_reports', (select count(*) from public.shop_reports where status = 'open'));
end $$;

create or replace function public.admin_users(search text default '', lim integer default 50, off integer default 0)
returns table (
  id text, name text, email text, email_verified boolean, role text,
  banned boolean, ban_reason text, ban_expires timestamptz,
  created_at timestamptz, last_active timestamptz, sessions bigint,
  submissions bigint, total bigint)
language plpgsql stable security definer set search_path = ''
as $$
begin
  if not public.is_platform_admin() then
    raise exception 'admins only' using errcode = '42501';
  end if;
  return query
  with matched as (
    select u.* from neon_auth."user" u
    where coalesce(search, '') = ''
       or u.email ilike '%' || search || '%'
       or u.name ilike '%' || search || '%'
  )
  select m.id::text, m.name, m.email, m."emailVerified", coalesce(m.role, 'user'),
         coalesce(m.banned, false), m."banReason", m."banExpires",
         m."createdAt",
         (select max(s."updatedAt") from neon_auth.session s where s."userId" = m.id),
         (select count(*) from neon_auth.session s where s."userId" = m.id and s."expiresAt" > now()),
         (select count(*) from public.shop_submissions x where x.owner_id = m.id::text and x.status <> 'draft'),
         count(*) over ()
  from matched m
  order by m."createdAt" desc
  limit greatest(1, least(coalesce(lim, 50), 200)) offset greatest(0, coalesce(off, 0));
end $$;

revoke all on function public.admin_stats() from public, anonymous;
revoke all on function public.admin_users(text, integer, integer) from public, anonymous;
grant execute on function public.admin_stats() to authenticated;
grant execute on function public.admin_users(text, integer, integer) to authenticated;
