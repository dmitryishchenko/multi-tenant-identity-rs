use anyhow::Result;
use serde::{Deserialize, Serialize};

use crate::{now_unix, IdentityStore};

#[derive(Debug, Clone, Serialize, Deserialize, sqlx::FromRow)]
pub struct Team {
    pub id: i64,
    pub slug: String,
    pub name: String,
    pub created_at: i64,
    pub created_by: Option<i64>,
}

impl IdentityStore {
    pub async fn create_team(
        &self,
        slug: &str,
        name: &str,
        created_by: Option<i64>,
    ) -> Result<i64> {
        let now = now_unix();
        let id = sqlx::query_scalar::<_, i64>(
            "INSERT INTO teams (slug, name, created_at, created_by) \
             VALUES ($1, $2, $3, $4) RETURNING id",
        )
        .bind(slug)
        .bind(name)
        .bind(now)
        .bind(created_by)
        .fetch_one(self.pool())
        .await?;
        Ok(id)
    }

    pub async fn get_team_by_id(&self, id: i64) -> Result<Option<Team>> {
        let row = sqlx::query_as::<_, Team>(
            "SELECT id, slug, name, created_at, created_by FROM teams WHERE id = $1",
        )
        .bind(id)
        .fetch_optional(self.pool())
        .await?;
        Ok(row)
    }

    pub async fn get_team_by_slug(&self, slug: &str) -> Result<Option<Team>> {
        let row = sqlx::query_as::<_, Team>(
            "SELECT id, slug, name, created_at, created_by FROM teams WHERE slug = $1",
        )
        .bind(slug)
        .fetch_optional(self.pool())
        .await?;
        Ok(row)
    }

    pub async fn list_teams(&self) -> Result<Vec<Team>> {
        let rows = sqlx::query_as::<_, Team>(
            "SELECT id, slug, name, created_at, created_by FROM teams ORDER BY id",
        )
        .fetch_all(self.pool())
        .await?;
        Ok(rows)
    }

    pub async fn teams_empty(&self) -> Result<bool> {
        let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM teams")
            .fetch_one(self.pool())
            .await?;
        Ok(count == 0)
    }
}
