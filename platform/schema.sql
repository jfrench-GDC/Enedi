-- Enedi platform: News page content, admin role, social feed.
-- Neon project "Enedi Platform" (muddy-mud-27124262, aws-eu-central-1),
-- branch main (br-falling-salad-bge6drs1), database `enedi`.
-- Requires Neon Auth (provides auth.user_id()) and the Data API (roles
-- `anonymous` and `authenticated`). Idempotent for a fresh branch only.

create table if not exists public.platform_admins (
  user_id  text primary key,
  note     text not null default '',
  added_at timestamptz not null default now()
);

-- security definer so RLS policies can consult platform_admins without
-- granting readers access to the whole table; never true for NULL user ids.
-- accounts_store.sql replaces this with the Neon Auth role rule. Both stay
-- as the Postgres guard. Studio and services ask platform/services in Rust.
create or replace function public.is_platform_admin() returns boolean
language sql stable security definer set search_path = public, pg_temp
as $$ select exists (select 1 from public.platform_admins where user_id = auth.user_id()) $$;

create or replace function public.touch_updated_at() returns trigger
language plpgsql as $$ begin new.updated_at = now(); return new; end $$;

create or replace function public.stamp_published_at() returns trigger
language plpgsql as $$ begin if new.published and new.published_at is null then new.published_at = now(); end if; return new; end $$;

create table if not exists public.news_posts (
  id           uuid primary key default gen_random_uuid(),
  kind         text not null default 'news' check (kind in ('news', 'update', 'event', 'release')),
  title        text not null check (length(title) between 1 and 200),
  summary      text not null default '',
  body         text not null default '',
  image_url    text not null default '',
  link_url     text not null default '',
  pinned       boolean not null default false,
  published    boolean not null default false,
  published_at timestamptz,
  author_id    text default auth.user_id(),
  created_at   timestamptz not null default now(),
  updated_at   timestamptz not null default now()
);

create table if not exists public.shop_releases (
  id          uuid primary key default gen_random_uuid(),
  item_kind   text not null check (item_kind in ('scenario', 'ruleset', 'asset')),
  item_id     text not null default '',
  title       text not null check (length(title) between 1 and 200),
  blurb       text not null default '',
  price_label text not null default '',
  image_url   text not null default '',
  published   boolean not null default false,
  released_at timestamptz not null default now(),
  created_at  timestamptz not null default now(),
  updated_at  timestamptz not null default now()
);

create table if not exists public.featured_scenarios (
  id          uuid primary key default gen_random_uuid(),
  scenario_id text not null default '',
  title       text not null check (length(title) between 1 and 200),
  blurb       text not null default '',
  ruleset     text not null default '',
  image_url   text not null default '',
  rank        integer not null default 0,
  published   boolean not null default false,
  created_at  timestamptz not null default now(),
  updated_at  timestamptz not null default now()
);

create table if not exists public.social_accounts (
  platform       text primary key check (platform in ('x', 'bluesky', 'discord', 'youtube', 'instagram', 'tiktok')),
  handle         text not null default '',
  profile_url    text not null default '',
  source_id      text not null default '',
  enabled        boolean not null default false,
  last_synced_at timestamptz,
  last_error     text not null default '',
  updated_at     timestamptz not null default now()
);

create table if not exists public.social_posts (
  id          uuid primary key default gen_random_uuid(),
  platform    text not null check (platform in ('x', 'bluesky', 'discord', 'youtube', 'instagram', 'tiktok')),
  external_id text not null,
  author      text not null default '',
  text        text not null default '',
  url         text not null default '',
  media_url   text not null default '',
  posted_at   timestamptz not null default now(),
  published   boolean not null default true,
  manual      boolean not null default false,
  created_at  timestamptz not null default now(),
  updated_at  timestamptz not null default now(),
  unique (platform, external_id)
);

-- Rotating third-party tokens (Instagram, TikTok) written by the socialsync
-- function. Owner-only: no grants and no policies for the Data API roles.
create table if not exists public.platform_secrets (
  key        text primary key,
  value      text not null,
  updated_at timestamptz not null default now()
);

insert into public.social_accounts (platform) values
  ('x'), ('bluesky'), ('discord'), ('youtube'), ('instagram'), ('tiktok')
on conflict do nothing;

create index if not exists news_posts_published_pinned_published_at_idx on public.news_posts (published, pinned desc, published_at desc);
create index if not exists shop_releases_published_released_at_idx on public.shop_releases (published, released_at desc);
create index if not exists featured_scenarios_published_rank_idx on public.featured_scenarios (published, rank);
create index if not exists social_posts_published_posted_at_idx on public.social_posts (published, posted_at desc);

create trigger news_posts_touch before update on public.news_posts for each row execute function public.touch_updated_at();
create trigger shop_releases_touch before update on public.shop_releases for each row execute function public.touch_updated_at();
create trigger featured_touch before update on public.featured_scenarios for each row execute function public.touch_updated_at();
create trigger social_accounts_touch before update on public.social_accounts for each row execute function public.touch_updated_at();
create trigger social_posts_touch before update on public.social_posts for each row execute function public.touch_updated_at();
create trigger news_posts_stamp before insert or update on public.news_posts for each row execute function public.stamp_published_at();

alter table public.platform_admins    enable row level security;
alter table public.news_posts         enable row level security;
alter table public.shop_releases      enable row level security;
alter table public.featured_scenarios enable row level security;
alter table public.social_accounts    enable row level security;
alter table public.social_posts       enable row level security;
alter table public.platform_secrets   enable row level security;
revoke all on public.platform_secrets from anonymous, authenticated;

grant usage on schema public to anonymous, authenticated;
grant execute on function public.is_platform_admin() to anonymous, authenticated;
grant select on public.news_posts, public.shop_releases, public.featured_scenarios, public.social_accounts, public.social_posts to anonymous, authenticated;
grant insert, update, delete on public.news_posts, public.shop_releases, public.featured_scenarios, public.social_accounts, public.social_posts to authenticated;
grant select on public.platform_admins to authenticated;

create policy admins_see_self on public.platform_admins for select to authenticated using (user_id = auth.user_id());

create policy read_published on public.news_posts         for select to anonymous, authenticated using (published or public.is_platform_admin());
create policy read_published on public.shop_releases      for select to anonymous, authenticated using (published or public.is_platform_admin());
create policy read_published on public.featured_scenarios for select to anonymous, authenticated using (published or public.is_platform_admin());
create policy read_published on public.social_posts       for select to anonymous, authenticated using (published or public.is_platform_admin());
create policy read_enabled   on public.social_accounts    for select to anonymous, authenticated using (enabled or public.is_platform_admin());

create policy admin_writes on public.news_posts         for all to authenticated using (public.is_platform_admin()) with check (public.is_platform_admin());
create policy admin_writes on public.shop_releases      for all to authenticated using (public.is_platform_admin()) with check (public.is_platform_admin());
create policy admin_writes on public.featured_scenarios for all to authenticated using (public.is_platform_admin()) with check (public.is_platform_admin());
create policy admin_writes on public.social_accounts    for all to authenticated using (public.is_platform_admin()) with check (public.is_platform_admin());
create policy admin_writes on public.social_posts       for all to authenticated using (public.is_platform_admin()) with check (public.is_platform_admin());

-- socialsync function role. The function's injected DATABASE_URL targets
-- neondb/neondb_owner, which this project doesn't have, so the function runs
-- as this role (created read_write via the Neon API, then narrowed here) with
-- its connection string set as the function's DATABASE_URL secret.
revoke insert, update, delete on public.news_posts, public.shop_releases, public.featured_scenarios, public.platform_admins from socialsync;
grant select, insert, update on public.platform_secrets to socialsync;
create policy sync_reads        on public.social_accounts  for select to socialsync using (true);
create policy sync_status       on public.social_accounts  for update to socialsync using (true) with check (true);
create policy sync_posts        on public.social_posts     for all    to socialsync using (true) with check (true);
create policy sync_tokens       on public.platform_secrets for all    to socialsync using (true) with check (true);
create policy sync_admin_lookup on public.platform_admins  for select to socialsync using (true);

-- Granting admin: run as the database owner with the user's Neon Auth id
-- (shown in Studio > Account once signed in).
--   insert into public.platform_admins (user_id, note) values ('<user id>', 'Justin');
