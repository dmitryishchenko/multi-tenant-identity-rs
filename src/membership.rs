use anyhow::Result;
use serde::{Deserialize, Serialize};

use crate::{now_unix, IdentityStore};

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    Admin,
    User,
}

impl Role {
    pub fn as_str(&self) -> &'static str {
        match self {
            Role::Admin => "admin",
            Role::User => "user",
        }
    }

    pub fn parse(s: &str) -> Option<Role> {
        match s {
            "admin" => Some(Role::Admin),
            "user" => Some(Role::User),
            _ => None,
        }
    }
}

impl IdentityStore {
    pub async fn set_member(
        &self,
        team_id: i64,
        user_id: i64,
        role: Role,
        added_by: Option<i64>,
    ) -> Result<()> {
        let now = now_unix();
        sqlx::query(
            "INSERT INTO team_memberships (team_id, user_id, role, added_at, added_by) \
             VALUES ($1, $2, $3, $4, $5) \
             ON CONFLICT (team_id, user_id) DO UPDATE SET role = EXCLUDED.role",
        )
        .bind(team_id)
        .bind(user_id)
        .bind(role.as_str())
        .bind(now)
        .bind(added_by)
        .execute(self.pool())
        .await?;
        Ok(())
    }

    pub async fn remove_member(&self, team_id: i64, user_id: i64) -> Result<bool> {
        let res = sqlx::query(
            "DELETE FROM team_memberships WHERE team_id = $1 AND user_id = $2",
        )
        .bind(team_id)
        .bind(user_id)
        .execute(self.pool())
        .await?;
        Ok(res.rows_affected() > 0)
    }

    pub async fn member_role(&self, team_id: i64, telegram_id: i64) -> Result<Option<Role>> {
        let row: Option<String> = sqlx::query_scalar(
            "SELECT tm.role FROM team_memberships tm \
             JOIN users u ON u.id = tm.user_id \
             WHERE tm.team_id = $1 AND u.telegram_id = $2",
        )
        .bind(team_id)
        .bind(telegram_id)
        .fetch_optional(self.pool())
        .await?;
        Ok(row.and_then(|r| Role::parse(&r)))
    }

    pub async fn teams_for_tg(&self, telegram_id: i64) -> Result<Vec<(i64, Role)>> {
        let rows: Vec<(i64, String)> = sqlx::query_as(
            "SELECT tm.team_id, tm.role FROM team_memberships tm \
             JOIN users u ON u.id = tm.user_id \
             WHERE u.telegram_id = $1",
        )
        .bind(telegram_id)
        .fetch_all(self.pool())
        .await?;
        Ok(rows
            .into_iter()
            .filter_map(|(t, r)| Role::parse(&r).map(|r| (t, r)))
            .collect())
    }

    pub async fn team_tg_ids(&self, team_id: i64, role: Role) -> Result<Vec<i64>> {
        let rows: Vec<i64> = sqlx::query_scalar(
            "SELECT u.telegram_id FROM team_memberships tm \
             JOIN users u ON u.id = tm.user_id \
             WHERE tm.team_id = $1 AND tm.role = $2",
        )
        .bind(team_id)
        .bind(role.as_str())
        .fetch_all(self.pool())
        .await?;
        Ok(rows)
    }

    pub async fn all_team_members_tg(&self, team_id: i64) -> Result<Vec<(i64, Role)>> {
        let rows: Vec<(i64, String)> = sqlx::query_as(
            "SELECT u.telegram_id, tm.role FROM team_memberships tm \
             JOIN users u ON u.id = tm.user_id \
             WHERE tm.team_id = $1",
        )
        .bind(team_id)
        .fetch_all(self.pool())
        .await?;
        Ok(rows
            .into_iter()
            .filter_map(|(t, r)| Role::parse(&r).map(|r| (t, r)))
            .collect())
    }
}
