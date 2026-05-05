//! Integration tests against a real Postgres.
//!
//! Run with:
//!     createdb identity_test
//!     IDENTITY_TEST_URL=postgres:///identity_test cargo test
//!
//! Tests truncate all tables before each run, so order is independent.
//! When `IDENTITY_TEST_URL` is unset, every test is skipped — `cargo test`
//! stays green on machines without a Postgres handy.

use multi_tenant_identity::{IdentityStore, RedeemError, Role};

async fn fresh_store() -> Option<IdentityStore> {
    let url = std::env::var("IDENTITY_TEST_URL").ok()?;
    let store = IdentityStore::connect(&url).await.expect("connect test DB");
    sqlx::query(
        "TRUNCATE TABLE team_invites, team_memberships, users, teams RESTART IDENTITY CASCADE",
    )
    .execute(store.pool_ref())
    .await
    .expect("truncate");
    Some(store)
}

macro_rules! pg_test {
    ($name:ident, |$store:ident| $body:block) => {
        #[tokio::test]
        async fn $name() {
            let Some($store) = fresh_store().await else {
                eprintln!("skipping {} — IDENTITY_TEST_URL not set", stringify!($name));
                return;
            };
            $body
        }
    };
}

pg_test!(create_team_returns_id, |store| {
    let id = store.create_team("acme", "Acme Inc.", None).await.unwrap();
    assert!(id > 0);

    let team = store.get_team_by_slug("acme").await.unwrap().unwrap();
    assert_eq!(team.name, "Acme Inc.");
    assert_eq!(team.id, id);
});

pg_test!(upsert_user_idempotent, |store| {
    let a = store.upsert_user(42, Some("alice")).await.unwrap();
    let b = store.upsert_user(42, Some("alice")).await.unwrap();
    assert_eq!(a, b);

    // Updating handle on second call.
    let c = store.upsert_user(42, Some("alice2")).await.unwrap();
    assert_eq!(a, c);
    let user = store.get_user_by_tg(42).await.unwrap().unwrap();
    assert_eq!(user.telegram_handle.as_deref(), Some("alice2"));
});

pg_test!(set_member_idempotent_and_role_change, |store| {
    let team_id = store.create_team("acme", "Acme", None).await.unwrap();
    let user_id = store.upsert_user(42, None).await.unwrap();

    store
        .set_member(team_id, user_id, Role::User, None)
        .await
        .unwrap();
    assert_eq!(store.member_role(team_id, 42).await.unwrap(), Some(Role::User));

    // Promote — same primary key, ON CONFLICT updates role.
    store
        .set_member(team_id, user_id, Role::Admin, None)
        .await
        .unwrap();
    assert_eq!(store.member_role(team_id, 42).await.unwrap(), Some(Role::Admin));
});

pg_test!(teams_for_tg_lists_memberships, |store| {
    let t1 = store.create_team("one", "One", None).await.unwrap();
    let t2 = store.create_team("two", "Two", None).await.unwrap();
    let u = store.upsert_user(7, Some("user")).await.unwrap();

    store.set_member(t1, u, Role::Admin, None).await.unwrap();
    store.set_member(t2, u, Role::User, None).await.unwrap();

    let mut rows = store.teams_for_tg(7).await.unwrap();
    rows.sort_by_key(|(id, _)| *id);
    assert_eq!(rows, vec![(t1, Role::Admin), (t2, Role::User)]);
});

pg_test!(invite_redeem_happy_path, |store| {
    let team_id = store.create_team("acme", "Acme", None).await.unwrap();
    let admin = store.upsert_user(1, Some("admin")).await.unwrap();

    let token = store
        .create_invite(team_id, Role::User, admin, 3600)
        .await
        .unwrap();

    let (joined_team, role) = store.redeem_invite(&token, 99).await.unwrap();
    assert_eq!(joined_team, team_id);
    assert_eq!(role, Role::User);
    assert_eq!(store.member_role(team_id, 99).await.unwrap(), Some(Role::User));

    // second redeem fails
    match store.redeem_invite(&token, 100).await {
        Err(RedeemError::AlreadyUsed) => {}
        other => panic!("expected AlreadyUsed, got {:?}", other),
    }
});

pg_test!(invite_expired, |store| {
    let team_id = store.create_team("acme", "Acme", None).await.unwrap();
    let admin = store.upsert_user(1, None).await.unwrap();

    let token = store
        .create_invite(team_id, Role::User, admin, -10) // already expired
        .await
        .unwrap();

    match store.redeem_invite(&token, 42).await {
        Err(RedeemError::Expired) => {}
        other => panic!("expected Expired, got {:?}", other),
    }
});

pg_test!(invite_unknown_token, |store| {
    match store.redeem_invite("deadbeef", 42).await {
        Err(RedeemError::NotFound) => {}
        other => panic!("expected NotFound, got {:?}", other),
    }
});

pg_test!(remove_member_returns_bool, |store| {
    let team_id = store.create_team("acme", "Acme", None).await.unwrap();
    let user_id = store.upsert_user(7, None).await.unwrap();

    assert!(!store.remove_member(team_id, user_id).await.unwrap());
    store
        .set_member(team_id, user_id, Role::User, None)
        .await
        .unwrap();
    assert!(store.remove_member(team_id, user_id).await.unwrap());
    assert!(store.member_role(team_id, 7).await.unwrap().is_none());
});

pg_test!(get_user_by_handle_case_insensitive, |store| {
    store.upsert_user(7, Some("Alice")).await.unwrap();
    let by_lower = store.get_user_by_handle("alice").await.unwrap();
    let by_upper = store.get_user_by_handle("ALICE").await.unwrap();
    let by_at = store.get_user_by_handle("@alice").await.unwrap();
    assert!(by_lower.is_some() && by_upper.is_some() && by_at.is_some());
});
