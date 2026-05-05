use anyhow::Result;
use serde::{Deserialize, Serialize};

use crate::{now_unix, IdentityStore};

#[derive(Debug, Clone, Serialize, Deserialize, sqlx::FromRow)]
pub struct User {
    pub id: i64,
    pub telegram_id: i64,
    pub telegram_handle: Option<String>,
    pub created_at: i64,
}

impl IdentityStore {
    pub async fn upsert_user(&self, telegram_id: i64, handle: Option<&str>) -> Result<i64> {
        let now = now_unix();
        let id = sqlx::query_scalar::<_, i64>(
            "INSERT INTO users (telegram_id, telegram_handle, created_at) \
             VALUES ($1, $2, $3) \
             ON CONFLICT (telegram_id) DO UPDATE SET \
                 telegram_handle = COALESCE(EXCLUDED.telegram_handle, users.telegram_handle) \
             RETURNING id",
        )
        .bind(telegram_id)
        .bind(handle)
        .bind(now)
        .fetch_one(self.pool())
        .await?;
        Ok(id)
    }

    pub async fn get_user_by_tg(&self, telegram_id: i64) -> Result<Option<User>> {
        let row = sqlx::query_as::<_, User>(
            "SELECT id, telegram_id, telegram_handle, created_at \
             FROM users WHERE telegram_id = $1",
        )
        .bind(telegram_id)
        .fetch_optional(self.pool())
        .await?;
        Ok(row)
    }

    pub async fn get_user_by_handle(&self, handle: &str) -> Result<Option<User>> {
        let h = handle.trim_start_matches('@').to_lowercase();
        let row = sqlx::query_as::<_, User>(
            "SELECT id, telegram_id, telegram_handle, created_at \
             FROM users WHERE LOWER(telegram_handle) = $1",
        )
        .bind(&h)
        .fetch_optional(self.pool())
        .await?;
        Ok(row)
    }
}
