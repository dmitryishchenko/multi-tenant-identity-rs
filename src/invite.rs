//! Team invite tokens — deeplink-based onboarding.

use anyhow::Result;
use rand::RngCore;
use serde::{Deserialize, Serialize};

use crate::{now_unix, IdentityStore, Role};

#[derive(Debug, Clone, Serialize, Deserialize, sqlx::FromRow)]
pub struct Invite {
    pub token: String,
    pub team_id: i64,
    pub role: String,
    pub created_by: i64,
    pub created_at: i64,
    pub expires_at: i64,
    pub used_by: Option<i64>,
    pub used_at: Option<i64>,
}

#[derive(Debug, thiserror::Error)]
pub enum RedeemError {
    #[error("invite token unknown")]
    NotFound,
    #[error("invite already used")]
    AlreadyUsed,
    #[error("invite expired")]
    Expired,
    #[error("user already a member of this team")]
    AlreadyMember,
    #[error("db: {0}")]
    Db(#[from] sqlx::Error),
    #[error("{0}")]
    Other(String),
}

const TOKEN_BYTES: usize = 16;

fn fresh_token() -> String {
    let mut buf = [0u8; TOKEN_BYTES];
    rand::rngs::OsRng.fill_bytes(&mut buf);
    let mut s = String::with_capacity(TOKEN_BYTES * 2);
    for b in buf {
        s.push_str(&format!("{:02x}", b));
    }
    s
}

impl IdentityStore {
    pub async fn create_invite(
        &self,
        team_id: i64,
        role: Role,
        created_by: i64,
        ttl_secs: i64,
    ) -> Result<String> {
        let token = fresh_token();
        let now = now_unix();
        sqlx::query(
            "INSERT INTO team_invites (token, team_id, role, created_by, created_at, expires_at) \
             VALUES ($1, $2, $3, $4, $5, $6)",
        )
        .bind(&token)
        .bind(team_id)
        .bind(role.as_str())
        .bind(created_by)
        .bind(now)
        .bind(now + ttl_secs)
        .execute(self.pool())
        .await?;
        Ok(token)
    }

    pub async fn redeem_invite(
        &self,
        token: &str,
        telegram_id: i64,
    ) -> std::result::Result<(i64, Role), RedeemError> {
        let mut tx = self.pool().begin().await?;

        let row: Option<(i64, String, Option<i64>, i64, i64)> = sqlx::query_as(
            "SELECT team_id, role, used_by, expires_at, created_by FROM team_invites \
             WHERE token = $1",
        )
        .bind(token)
        .fetch_optional(&mut *tx)
        .await?;

        let (team_id, role_str, used_by, expires_at, created_by) =
            row.ok_or(RedeemError::NotFound)?;
        if used_by.is_some() {
            return Err(RedeemError::AlreadyUsed);
        }
        if expires_at < now_unix() {
            return Err(RedeemError::Expired);
        }
        let role = Role::parse(&role_str)
            .ok_or_else(|| RedeemError::Other(format!("invalid role in DB: {role_str}")))?;

        let user_id: i64 = sqlx::query_scalar(
            "INSERT INTO users (telegram_id, telegram_handle, created_at) \
             VALUES ($1, NULL, $2) \
             ON CONFLICT (telegram_id) DO UPDATE SET telegram_id = users.telegram_id \
             RETURNING id",
        )
        .bind(telegram_id)
        .bind(now_unix())
        .fetch_one(&mut *tx)
        .await?;

        let existing: Option<String> = sqlx::query_scalar(
            "SELECT role FROM team_memberships WHERE team_id = $1 AND user_id = $2",
        )
        .bind(team_id)
        .bind(user_id)
        .fetch_optional(&mut *tx)
        .await?;

        if existing.is_some() {
            sqlx::query(
                "UPDATE team_invites SET used_by = $1, used_at = $2 WHERE token = $3",
            )
            .bind(telegram_id)
            .bind(now_unix())
            .bind(token)
            .execute(&mut *tx)
            .await?;
            tx.commit().await?;
            return Err(RedeemError::AlreadyMember);
        }

        sqlx::query(
            "INSERT INTO team_memberships (team_id, user_id, role, added_at, added_by) \
             VALUES ($1, $2, $3, $4, $5)",
        )
        .bind(team_id)
        .bind(user_id)
        .bind(role.as_str())
        .bind(now_unix())
        .bind(created_by)
        .execute(&mut *tx)
        .await?;

        sqlx::query(
            "UPDATE team_invites SET used_by = $1, used_at = $2 WHERE token = $3",
        )
        .bind(telegram_id)
        .bind(now_unix())
        .bind(token)
        .execute(&mut *tx)
        .await?;

        tx.commit().await?;
        Ok((team_id, role))
    }

    pub async fn list_active_invites(&self, team_id: i64) -> Result<Vec<Invite>> {
        let now = now_unix();
        let rows = sqlx::query_as::<_, Invite>(
            "SELECT token, team_id, role, created_by, created_at, expires_at, used_by, used_at \
             FROM team_invites \
             WHERE team_id = $1 AND used_by IS NULL AND expires_at > $2 \
             ORDER BY created_at DESC",
        )
        .bind(team_id)
        .bind(now)
        .fetch_all(self.pool())
        .await?;
        Ok(rows)
    }

    pub async fn revoke_invite(&self, token: &str) -> Result<bool> {
        let res = sqlx::query("DELETE FROM team_invites WHERE token = $1")
            .bind(token)
            .execute(self.pool())
            .await?;
        Ok(res.rows_affected() > 0)
    }

    pub async fn invite_team_id(&self, token: &str) -> Result<Option<i64>> {
        let id: Option<i64> = sqlx::query_scalar(
            "SELECT team_id FROM team_invites WHERE token = $1",
        )
        .bind(token)
        .fetch_optional(self.pool())
        .await?;
        Ok(id)
    }
}
