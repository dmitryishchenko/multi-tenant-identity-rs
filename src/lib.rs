//! Multi-tenant identity primitives in Rust + Postgres.
//!
//! Owns four tables: `teams`, `users`, `team_memberships`, `team_invites`.
//! External identity is `telegram_id` (works equally well for any external
//! auth provider — swap the column type or add columns as needed).
//!
//! Connection: standard Postgres URL, e.g. `postgres:///identity?host=/var/run/postgresql`
//! for peer auth on a Unix socket, or `postgres://user:pass@host/db` over TCP.
//!
//! Migrations: embedded via `sqlx::migrate!`, run on `IdentityStore::connect`.
//! Concurrent runners are safe — sqlx takes a Postgres advisory lock on the
//! migrator id before applying.
//!
//! # Quick start
//!
//! ```no_run
//! use multi_tenant_identity::{IdentityStore, Role};
//!
//! # async fn run() -> anyhow::Result<()> {
//! let store = IdentityStore::connect("postgres://localhost/identity").await?;
//!
//! let team_id = store.create_team("acme", "Acme Inc.", None).await?;
//! let user_id = store.upsert_user(12345, Some("alice")).await?;
//! store.set_member(team_id, user_id, Role::Admin, None).await?;
//!
//! let teams = store.teams_for_tg(12345).await?;
//! assert_eq!(teams.len(), 1);
//! # Ok(()) }
//! ```

use anyhow::{Context, Result};
use sqlx::postgres::{PgConnectOptions, PgPoolOptions};
use sqlx::PgPool;
use std::str::FromStr;

pub mod team;
pub mod user;
pub mod membership;
pub mod invite;

pub use team::Team;
pub use user::User;
pub use membership::Role;
pub use invite::{Invite, RedeemError};

#[derive(Clone)]
pub struct IdentityStore {
    pool: PgPool,
}

impl IdentityStore {
    /// Connect to Postgres, run migrations, return a ready-to-use store.
    pub async fn connect(url: &str) -> Result<Self> {
        let opts = PgConnectOptions::from_str(url)
            .with_context(|| format!("parse identity DB url: {url}"))?;

        let pool = PgPoolOptions::new()
            .max_connections(8)
            .connect_with(opts)
            .await
            .with_context(|| format!("connect to identity DB: {url}"))?;

        sqlx::migrate!("./migrations")
            .run(&pool)
            .await
            .context("run identity migrations")?;

        tracing::info!("multi-tenant-identity connected");
        Ok(Self { pool })
    }

    pub(crate) fn pool(&self) -> &PgPool {
        &self.pool
    }

    /// Raw pool access for ad-hoc queries.
    pub fn pool_ref(&self) -> &PgPool {
        &self.pool
    }
}

pub(crate) fn now_unix() -> i64 {
    chrono::Utc::now().timestamp()
}
