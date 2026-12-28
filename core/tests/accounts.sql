-- What Neon Auth gives a database, for tests on a plain Postgres.
do $$ declare name text; begin
  foreach name in array array['anonymous', 'authenticated', 'socialsync', 'shopsvc'] loop
    if not exists (select 1 from pg_roles where rolname = name) then
      execute format('create role %I', name);
    end if;
  end loop;
end $$;
create schema if not exists auth;
create function auth.user_id() returns text language sql stable as $$ select null::text $$;
create schema neon_auth;
create table neon_auth."user" (
  id uuid primary key default gen_random_uuid(), name text, email text unique,
  "emailVerified" boolean not null default false, role text, banned boolean,
  "banReason" text, "banExpires" timestamptz, "createdAt" timestamptz not null default now());
create table neon_auth.session (
  "userId" uuid, "updatedAt" timestamptz, "expiresAt" timestamptz);
