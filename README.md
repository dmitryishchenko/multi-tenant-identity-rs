# multi-tenant-identity

Multi-tenant identity primitives in Rust + Postgres.

Four tables, four CRUD modules: **teams**, **users**, **team_memberships**,
**team_invites**. External identity is keyed on `telegram_id` (works equally
well for any external auth provider — swap the column type or extend the
schema).

Designed to be the **shared identity layer** between several services that
need to agree on "who is this user, and which team(s) do they belong to."

## Why

Most services start with a single auth model bolted into one app. Adding
a second consumer (admin panel, internal tool, second bot) means duplicating
the user/team table or building an HTTP shim.

This crate is the alternative: a small, opinionated identity schema you put
in its own Postgres database and depend on as a library from every service
that needs identity. No HTTP hop, no synchronization, no eventual consistency.

## Connection

```rust
use multi_tenant_identity::IdentityStore;

let store = IdentityStore::connect("postgres://localhost/identity").await?;
```

The store runs embedded migrations on connect. Concurrent runners are safe —
sqlx takes a Postgres advisory lock on the migrator id before applying.

For Unix-socket peer auth (no password):

```
postgres:///identity?host=/var/run/postgresql
```

## Schema

```
teams ─────┐
   ▲       │
   │       ▼
team_invites    team_memberships → users
                                    ▲
                                    │
                              external auth
                              (telegram_id)
```

All timestamps are `BIGINT` unix seconds. Roles are `'admin' | 'user'`
(extend the `CHECK` constraint and `Role` enum together to add tiers).

See [`migrations/001_init.sql`](migrations/001_init.sql) for the full schema.

## API

```rust
use multi_tenant_identity::{IdentityStore, Role, RedeemError};

// Teams
let team_id = store.create_team("acme", "Acme Inc.", None).await?;
let team    = store.get_team_by_slug("acme").await?;
let teams   = store.list_teams().await?;

// Users (external identity = telegram_id)
let user_id = store.upsert_user(12345, Some("alice")).await?;
let user    = store.get_user_by_tg(12345).await?;

// Memberships
store.set_member(team_id, user_id, Role::Admin, None).await?;
let role        = store.member_role(team_id, 12345).await?;        // Option<Role>
let teams       = store.teams_for_tg(12345).await?;                // Vec<(team_id, Role)>
let admins      = store.team_tg_ids(team_id, Role::Admin).await?;
let everyone    = store.all_team_members_tg(team_id).await?;

// Invites
let token = store.create_invite(team_id, Role::User, created_by_user_id, 3600).await?;
match store.redeem_invite(&token, telegram_id).await {
    Ok((team_id, role))             => { /* user joined */ }
    Err(RedeemError::Expired)       => { /* show "expired" */ }
    Err(RedeemError::AlreadyUsed)   => { /* show "already used" */ }
    Err(RedeemError::AlreadyMember) => { /* idempotent — already in team */ }
    Err(RedeemError::NotFound)      => { /* bad token */ }
    Err(e)                          => { /* propagate */ }
}
```

## Design notes

- **Two layers of id.** Internal `users.id` (`BIGINT`) is the foreign key
  everywhere inside the schema. External `telegram_id` is the auth identity
  the rest of your stack passes around. Lookups by `telegram_id` are
  indexed and `O(1)`.
- **Idempotent writes.** `upsert_user` and `set_member` use `ON CONFLICT
  DO UPDATE` — calling them twice with the same args is a no-op.
- **Cascade delete.** Removing a team cascades to its memberships and
  invites. Removing a user cascades to their memberships. Invites point
  at users only via `created_by`/`used_by` (ints), not FK — so deleting
  the inviter doesn't void outstanding invites.
- **Migrator advisory lock.** `sqlx::migrate!` takes a Postgres advisory
  lock keyed on the migrator id, so booting N service replicas at once
  doesn't race the migration.
- **No HTTP layer.** This is a library, not a service. Every consumer
  links it directly. If you want a service boundary later, wrap this
  crate in your own gRPC/HTTP layer — the API is small enough.

## Add a new role

Two places, one commit:

```sql
-- in a new migration:
ALTER TABLE team_memberships
  DROP CONSTRAINT team_memberships_role_check,
  ADD  CONSTRAINT team_memberships_role_check CHECK (role IN ('admin','user','viewer'));
```

```rust
// in src/membership.rs:
pub enum Role { Admin, User, Viewer }

impl Role {
    pub fn as_str(&self) -> &'static str {
        match self { Role::Admin => "admin", Role::User => "user", Role::Viewer => "viewer" }
    }
    pub fn parse(s: &str) -> Option<Role> {
        match s {
            "admin" => Some(Role::Admin),
            "user" => Some(Role::User),
            "viewer" => Some(Role::Viewer),
            _ => None,
        }
    }
}
```

## Tests

Tests are integration tests against a real Postgres. They expect a writable
database at `IDENTITY_TEST_URL`:

```bash
createdb identity_test
IDENTITY_TEST_URL=postgres:///identity_test cargo test
```

Each test truncates all four tables and resets identity sequences before
running, so they are order-independent. When `IDENTITY_TEST_URL` is unset,
every test is skipped — `cargo test` stays green on machines without a
Postgres handy.

## Build

```bash
cargo build --release
```

Requires Rust 1.75+ (uses `let-else`, etc.).

## License

MIT.
