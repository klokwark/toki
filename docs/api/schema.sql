-- Euphonia website database (PostgreSQL 15+). Covers everything in openapi.yaml: accounts,
-- songs, player maps, scores + ghosts, social, playlists, reports, releases, and the new
-- competitive side (seasons, weekly challenges, medals, XP, Marathon events).
-- Load: psql "$DATABASE_URL" -f schema.sql && psql "$DATABASE_URL" -f seed.sql

create extension if not exists pgcrypto;   -- gen_random_uuid()
create extension if not exists citext;     -- case-insensitive usernames / e-mails

create type difficulty    as enum ('easy', 'normal', 'hard', 'expert', 'ultra');
create type grade         as enum ('SS', 'S', 'A', 'B', 'C', 'D', 'F');
create type song_kind     as enum ('official', 'player');
create type review_status as enum ('pending', 'approved', 'rejected', 'hidden');
create type medal         as enum ('clear', 'a', 's', 'fc', 'ap');
create type division      as enum ('bronze', 'silver', 'gold', 'platinum', 'diamond', 'toki');
create type event_state   as enum ('upcoming', 'live', 'ended');
create type user_role     as enum ('player', 'moderator', 'admin');

-- ------------------------------------------------------------------ accounts
create table users (
  id            uuid primary key default gen_random_uuid(),
  username      citext not null unique check (username ~ '^[A-Za-z0-9_.-]{3,20}$'),
  email         citext unique,
  password_hash text,                          -- argon2id; null for Steam-only accounts
  steam_id      bigint unique,
  display_name  text check (char_length(display_name) <= 32),
  bio           text check (char_length(bio) <= 280),
  image         text,                          -- path or URL of the avatar
  country       char(2),
  friend_code   text unique default upper(substr(md5(random()::text), 1, 8)),
  role          user_role not null default 'player',
  title         text,                          -- equipped title id
  favorite_song uuid,                          -- fk added below
  xp            bigint not null default 0,
  level         int    not null default 1,
  banned_at     timestamptz,
  created_at    timestamptz not null default now()
);

create table sessions (                        -- game bearer tokens + website sessions
  token_hash  bytea primary key,               -- sha256(token); the token itself is never stored
  user_id     uuid not null references users(id) on delete cascade,
  client      text not null,                   -- 'game' | 'web'
  user_agent  text,
  created_at  timestamptz not null default now(),
  last_seen   timestamptz not null default now(),
  revoked_at  timestamptz
);
create index on sessions (user_id);

-- ------------------------------------------------------------------ songs
create table songs (
  id            uuid primary key default gen_random_uuid(),
  slug          text not null unique,
  kind          song_kind not null,
  title         text not null,
  artist        text not null,
  bpm           numeric(6,2),
  duration_ms   int,
  cover_url     text,
  genre         text not null default '',
  moods         text[] not null default '{}',
  credit        text,                          -- "Nasko - Definite, licensed under CC BY 3.0"
  source_url    text,
  license       text,                          -- 'CC-BY-3.0', 'CC-BY-4.0', 'owned', ...
  showcase      boolean not null default false, -- hand-made world
  charter_id    uuid references users(id),
  package_url   text,                          -- .toki
  folder        text,                          -- plain folder under /api/downloads/songs/
  in_manifest   boolean not null default true, -- false = kept on the server, not offered
  status        review_status not null default 'approved',
  review_note   text not null default '',
  rights_confirmed boolean not null default false,
  submitted_at  timestamptz,
  plays         bigint not null default 0,
  created_at    timestamptz not null default now()
);
create index on songs (kind, status);
create index songs_search on songs using gin (to_tsvector('simple', title || ' ' || artist));
alter table users add foreign key (favorite_song) references songs(id) on delete set null;

create table charts (                          -- one per song + difficulty
  song_id     uuid not null references songs(id) on delete cascade,
  difficulty  difficulty not null,
  note_count  int not null,
  max_score   int not null,                    -- best possible score without mods
  chart_hash  text not null,                   -- sha256 of the chart file (ghosts tie to it)
  level       numeric(4,1),                    -- star rating shown on the website
  primary key (song_id, difficulty)
);

create table song_files (
  song_id uuid not null references songs(id) on delete cascade,
  name    text not null,
  size    bigint not null,
  sha256  text,
  primary key (song_id, name)
);

-- ------------------------------------------------------------------ scores and ghosts
create table runs (                            -- every uploaded run
  id          uuid primary key,                -- the game's runId (idempotent uploads)
  user_id     uuid not null references users(id) on delete cascade,
  song_id     uuid not null references songs(id) on delete cascade,
  difficulty  difficulty not null,
  score       int not null,
  accuracy    numeric(5,2) not null,
  max_combo   int not null,
  perfect     int not null,
  great       int not null,
  good        int not null,
  miss        int not null,
  failed      boolean not null,
  grade       grade not null,
  full_combo  boolean generated always as (miss = 0 and not failed) stored,
  all_perfect boolean generated always as (great = 0 and good = 0 and miss = 0 and not failed) stored,
  mods        text[] not null default '{}',
  season_id   text,
  challenge_id text,
  game_version text,
  platform    text,
  flagged     boolean not null default false,
  created_at  timestamptz not null default now()
);
create index on runs (user_id, created_at desc);
create index on runs (song_id, difficulty, score desc);

create table bests (                           -- best non-failed run per user + board
  user_id     uuid not null references users(id) on delete cascade,
  song_id     uuid not null references songs(id) on delete cascade,
  difficulty  difficulty not null,
  run_id      uuid not null references runs(id) on delete cascade,
  score       int not null,
  accuracy    numeric(5,2) not null,
  grade       grade not null,
  full_combo  boolean not null,
  max_combo   int not null,
  mods        text[] not null default '{}',
  at          timestamptz not null,
  primary key (user_id, song_id, difficulty)
);
create index bests_board on bests (song_id, difficulty, score desc, at);

create table ghosts (                          -- one per best (replaced with the best)
  user_id     uuid not null,
  song_id     uuid not null,
  difficulty  difficulty not null,
  run_id      uuid not null references runs(id) on delete cascade,
  chart_hash  text not null,
  storage_key text not null,                   -- ghosts/<songId>/<difficulty>/<userId>.json.gz
  size        int not null,
  created_at  timestamptz not null default now(),
  primary key (user_id, song_id, difficulty),
  foreign key (user_id, song_id, difficulty) references bests on delete cascade
);

-- per-song boards and the global rankings are views (materialize them when it gets big)
create view leaderboard as
  select b.*, rank() over (partition by song_id, difficulty order by score desc, at) as rank
  from bests b join users u on u.id = b.user_id
  where u.banned_at is null;

create materialized view rankings as
  select u.id as user_id,
         rank() over (order by sum(b.score) desc) as rank,
         sum(b.score)::bigint                    as total_score,
         count(*) filter (where b.grade in ('S','SS')) as s_ranks,
         count(*) filter (where b.full_combo)          as full_combos,
         count(distinct b.song_id)                     as songs_played,
         round(avg(b.accuracy), 2)                     as avg_accuracy
  from bests b join users u on u.id = b.user_id
  where u.banned_at is null
  group by u.id;
create unique index on rankings (user_id);
-- refresh materialized view concurrently rankings;  (cron, every few minutes)

-- ------------------------------------------------------------------ social
create table friendships (
  id          uuid primary key default gen_random_uuid(),
  requester   uuid not null references users(id) on delete cascade,
  addressee   uuid not null references users(id) on delete cascade,
  accepted_at timestamptz,
  created_at  timestamptz not null default now(),
  check (requester <> addressee)
);
create unique index friendship_pair on friendships (least(requester, addressee), greatest(requester, addressee));

-- ------------------------------------------------------------------ playlists
create table playlists (
  id          uuid primary key default gen_random_uuid(),
  owner_id    uuid references users(id) on delete cascade,  -- null for featured/genre lists
  kind        text not null check (kind in ('favorites', 'user', 'featured', 'genre')),
  title       text not null check (char_length(title) <= 60),
  description text not null default '',
  is_public   boolean not null default false,
  created_at  timestamptz not null default now(),
  updated_at  timestamptz not null default now()
);
create unique index one_favorites on playlists (owner_id) where kind = 'favorites';

create table playlist_songs (
  playlist_id uuid not null references playlists(id) on delete cascade,
  song_id     uuid not null references songs(id) on delete cascade,
  position    int not null,
  added_at    timestamptz not null default now(),
  primary key (playlist_id, song_id)
);

create table playlist_follows (
  playlist_id uuid not null references playlists(id) on delete cascade,
  user_id     uuid not null references users(id) on delete cascade,
  created_at  timestamptz not null default now(),
  primary key (playlist_id, user_id)
);

-- ------------------------------------------------------------------ competitive
create table seasons (
  id         text primary key,                 -- 's1'
  number     int not null unique,
  name       text not null,
  starts_at  timestamptz not null,
  ends_at    timestamptz not null,
  rewards    jsonb not null default '[]'
);

create table season_pool (                     -- the ranked song pool of a season
  season_id  text not null references seasons(id) on delete cascade,
  song_id    uuid not null references songs(id) on delete cascade,
  difficulty difficulty not null,
  primary key (season_id, song_id, difficulty)
);

create table season_standings (                -- recomputed after every ranked run
  season_id   text not null references seasons(id) on delete cascade,
  user_id     uuid not null references users(id) on delete cascade,
  rating      numeric(8,2) not null default 0, -- top 20 performances, weighted 0.95^i
  peak_rating numeric(8,2) not null default 0,
  division    division not null default 'bronze',
  played      int not null default 0,
  primary key (season_id, user_id)
);
create index on season_standings (season_id, rating desc);

create table challenges (                      -- weekly: one song + difficulty + mods
  id         text primary key,                 -- '2026-w49'
  song_id    uuid not null references songs(id),
  difficulty difficulty not null,
  mods       text[] not null default '{}',
  starts_at  timestamptz not null,
  ends_at    timestamptz not null
);

-- ------------------------------------------------------------------ progress
create table medals (
  user_id    uuid not null references users(id) on delete cascade,
  song_id    uuid not null references songs(id) on delete cascade,
  difficulty difficulty not null,
  medal      medal not null,
  run_id     uuid references runs(id) on delete set null,
  earned_at  timestamptz not null default now(),
  primary key (user_id, song_id, difficulty, medal)
);

create table xp_log (                          -- why XP was given (results screen breakdown)
  id        bigserial primary key,
  user_id   uuid not null references users(id) on delete cascade,
  run_id    uuid references runs(id) on delete set null,
  amount    int not null,
  reason    text not null,                     -- 'notes', 'first_clear', 'new_best', 'medal:fc', ...
  at        timestamptz not null default now()
);

create table unlocks (
  user_id   uuid not null references users(id) on delete cascade,
  item      text not null,                     -- 'paddle.neon', 'ball.comet', 'title.drop_survivor'
  at        timestamptz not null default now(),
  primary key (user_id, item)
);

-- ------------------------------------------------------------------ events (Marathon)
create table events (
  id            text primary key,              -- 'marathon-1'
  kind          text not null check (kind in ('marathon', 'challenge')),
  title         text not null,
  description   text not null default '',
  genre         text,
  mood          text,
  starts_at     timestamptz not null,
  ends_at       timestamptz not null,
  duration_s    int not null,
  attempts      int not null default 3,
  winners       int not null default 5,
  package_url   text,                          -- the event's .toki (set list baked in)
  cover         text
);

create table event_segments (
  event_id    text not null references events(id) on delete cascade,
  index       int not null,
  song_id     uuid references songs(id),
  title       text not null,
  artist      text not null,
  license     text not null,
  start_s     numeric(7,2) not null,
  length_s    numeric(6,2) not null,
  difficulty  numeric(3,2) not null,           -- 1.0 → 3.0 over the set
  transition  text not null default 'cut',
  primary key (event_id, index)
);

create table event_attempts (
  id            uuid primary key default gen_random_uuid(),
  event_id      text not null references events(id) on delete cascade,
  user_id       uuid not null references users(id) on delete cascade,
  started_at    timestamptz not null default now(),
  finished_at   timestamptz,
  score         int,
  accuracy      numeric(5,2),
  max_combo     int,
  pause_penalty int not null default 0,
  voided        boolean not null default false, -- a pause over 10 minutes
  segments      jsonb,
  ghost_key     text
);
create index on event_attempts (event_id, score desc) where finished_at is not null and not voided;

-- ------------------------------------------------------------------ moderation, releases
create table reports (
  id          uuid primary key default gen_random_uuid(),
  kind        text not null check (kind in ('bug', 'content')),
  reporter_id uuid references users(id) on delete set null,
  target_type text,                            -- song | user | playlist
  target      text,
  reason      text,
  summary     text,
  details     text,
  game_version text,
  platform    text,
  os          text,
  log         text,
  status      text not null default 'open',    -- open | handled | dismissed
  created_at  timestamptz not null default now()
);

create table releases (
  version      text primary key,               -- '0.4.4'
  codename     text,                           -- 'Aioli' for 1.0
  channel      text not null default 'stable', -- stable | beta
  notes        text not null default '',
  published_at timestamptz not null default now()
);

create table release_assets (
  version  text not null references releases(version) on delete cascade,
  platform text not null,                      -- macos | windows | linux | android
  url      text not null,
  name     text not null,
  size     bigint not null,
  sha256   text not null,
  primary key (version, platform)
);
