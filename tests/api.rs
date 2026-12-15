use axum::{
    body::Body,
    http::{header, Request, StatusCode},
    Router,
};
use base64::{engine::general_purpose::STANDARD, Engine};
use herald::{api, AppState, Config};
use http_body_util::BodyExt;
use serde_json::{json, Value};
use tower::ServiceExt;

const ADMIN: (&str, &str) = ("admin", "adminpass");

enum Auth<'a> {
    None,
    Basic(&'a str, &'a str),
    Token(&'a str),
}

struct TestApp {
    router: Router,
    state: AppState,
}

impl TestApp {
    async fn new() -> Self {
        Self::with(Config::default()).await
    }

    async fn with(mut config: Config) -> Self {
        config.database = ":memory:".into();
        config.admin_password = Some(ADMIN.1.into());
        let state = AppState::new(config).await.expect("state");
        Self { router: api::router(state.clone()), state }
    }

    async fn raw(
        &self,
        method: &str,
        uri: &str,
        auth: Auth<'_>,
        content_type: Option<&str>,
        body: Vec<u8>,
    ) -> (StatusCode, Value) {
        let mut req = Request::builder().method(method).uri(uri);
        match auth {
            Auth::None => {}
            Auth::Basic(u, p) => {
                req = req.header(header::AUTHORIZATION, format!("Basic {}", STANDARD.encode(format!("{u}:{p}"))));
            }
            Auth::Token(t) => req = req.header("X-Herald-Key", t),
        }
        if let Some(ct) = content_type {
            req = req.header(header::CONTENT_TYPE, ct);
        }
        let res = self.router.clone().oneshot(req.body(Body::from(body)).unwrap()).await.unwrap();
        let status = res.status();
        let bytes = res.into_body().collect().await.unwrap().to_bytes();
        let value = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
        (status, value)
    }

    async fn call(&self, method: &str, uri: &str, auth: Auth<'_>, body: Option<Value>) -> (StatusCode, Value) {
        match body {
            Some(b) => self.raw(method, uri, auth, Some("application/json"), b.to_string().into_bytes()).await,
            None => self.raw(method, uri, auth, None, Vec::new()).await,
        }
    }

    async fn create_app(&self, name: &str) -> (i64, String) {
        let (s, v) =
            self.call("POST", "/application", Auth::Basic(ADMIN.0, ADMIN.1), Some(json!({ "name": name }))).await;
        assert_eq!(s, StatusCode::CREATED, "{v}");
        (v["id"].as_i64().unwrap(), v["token"].as_str().unwrap().to_owned())
    }

    async fn create_client(&self) -> String {
        let (s, v) = self.call("POST", "/client", Auth::Basic(ADMIN.0, ADMIN.1), Some(json!({ "name": "test" }))).await;
        assert_eq!(s, StatusCode::CREATED, "{v}");
        v["token"].as_str().unwrap().to_owned()
    }

    async fn send(&self, token: &str, body: Value) -> Value {
        let (s, v) = self.call("POST", "/message", Auth::Token(token), Some(body)).await;
        assert_eq!(s, StatusCode::OK, "{v}");
        v
    }
}

#[tokio::test]
async fn health_and_version_are_public() {
    let app = TestApp::new().await;
    let (s, v) = app.call("GET", "/health", Auth::None, None).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(v["health"], "green");
    let (s, v) = app.call("GET", "/version", Auth::None, None).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(v["name"], "herald");
}

#[tokio::test]
async fn protected_endpoints_require_auth() {
    let app = TestApp::new().await;
    let (s, v) = app.call("GET", "/message", Auth::None, None).await;
    assert_eq!(s, StatusCode::UNAUTHORIZED);
    assert_eq!(v["error_code"], 401);
    let (s, _) = app.call("GET", "/message", Auth::Basic("admin", "wrong"), None).await;
    assert_eq!(s, StatusCode::UNAUTHORIZED);
    let (s, _) = app.call("GET", "/message", Auth::Token("cli_doesnotexist"), None).await;
    assert_eq!(s, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn publish_and_read_messages() {
    let app = TestApp::new().await;
    let (app_id, app_token) = app.create_app("backups").await;
    let client = app.create_client().await;

    let msg = app.send(&app_token, json!({ "message": "done", "extras": { "url": "https://example.com" } })).await;
    assert_eq!(msg["title"], "backups", "title defaults to the application name");
    assert_eq!(msg["priority"], 5, "priority defaults to the application's default");
    assert_eq!(msg["app_id"], app_id);
    assert_eq!(msg["extras"]["url"], "https://example.com");

    let (s, v) = app.call("GET", "/message", Auth::Token(&client), None).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(v["messages"].as_array().unwrap().len(), 1);
    assert_eq!(v["messages"][0]["message"], "done");

    // Tokens are scoped: an app token cannot read, a client token cannot publish.
    let (s, _) = app.call("GET", "/message", Auth::Token(&app_token), None).await;
    assert_eq!(s, StatusCode::UNAUTHORIZED);
    let (s, _) = app.call("POST", "/message", Auth::Token(&client), Some(json!({ "message": "x" }))).await;
    assert_eq!(s, StatusCode::UNAUTHORIZED);

    // Tokens are never listed again after creation.
    let (_, apps) = app.call("GET", "/application", Auth::Token(&client), None).await;
    assert!(apps[0].get("token").is_none());
    assert!(apps[0]["last_used"].is_string());
}

#[tokio::test]
async fn publish_accepts_plain_text_form_and_headers() {
    let app = TestApp::new().await;
    let (_, token) = app.create_app("ci").await;

    let (s, v) = app
        .raw(
            "POST",
            "/message?title=Build&priority=8",
            Auth::Token(&token),
            Some("text/plain"),
            b"build #42 failed".to_vec(),
        )
        .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(
        (v["title"].as_str(), v["priority"].as_i64(), v["message"].as_str()),
        (Some("Build"), Some(8), Some("build #42 failed"))
    );

    let form = b"title=Deploy&message=v1.2+is+live&priority=3".to_vec();
    let (s, v) =
        app.raw("POST", "/message", Auth::Token(&token), Some("application/x-www-form-urlencoded"), form).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(
        (v["title"].as_str(), v["message"].as_str(), v["priority"].as_i64()),
        (Some("Deploy"), Some("v1.2 is live"), Some(3))
    );

    // `curl -d "some text"` sends form encoding without fields: the body becomes the message.
    let (s, v) = app
        .raw(
            "POST",
            "/message",
            Auth::Token(&token),
            Some("application/x-www-form-urlencoded"),
            b"disk almost full".to_vec(),
        )
        .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(v["message"], "disk almost full");

    let (s, _) = app.call("POST", "/message", Auth::Token(&token), Some(json!({ "message": "  " }))).await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    let (s, _) =
        app.call("POST", "/message", Auth::Token(&token), Some(json!({ "message": "x", "priority": 11 }))).await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    let (s, _) =
        app.call("POST", "/message", Auth::Token(&token), Some(json!({ "message": "x", "extras": [1] }))).await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn pagination_search_and_priority_filter() {
    let app = TestApp::new().await;
    let (app_id, token) = app.create_app("svc").await;
    let (_, other) = app.create_app("other").await;
    let client = app.create_client().await;
    for i in 1..=5 {
        app.send(&token, json!({ "message": format!("event {i}"), "priority": i })).await;
    }
    app.send(&other, json!({ "message": "Disk 100% FULL" })).await;

    let (_, page1) = app.call("GET", "/message?limit=2", Auth::Token(&client), None).await;
    let ids: Vec<i64> = page1["messages"].as_array().unwrap().iter().map(|m| m["id"].as_i64().unwrap()).collect();
    assert_eq!(ids, vec![6, 5]);
    let next = page1["paging"]["next"].as_i64().unwrap();
    let (_, page2) = app.call("GET", &format!("/message?limit=2&since={next}"), Auth::Token(&client), None).await;
    assert_eq!(page2["messages"][0]["id"], 4);

    let (_, last) = app.call("GET", "/message?limit=10", Auth::Token(&client), None).await;
    assert!(last["paging"]["next"].is_null());

    let (_, found) = app.call("GET", "/message?q=disk%20100%25", Auth::Token(&client), None).await;
    assert_eq!(found["messages"].as_array().unwrap().len(), 1, "search is case-insensitive and escapes %");

    let (_, high) =
        app.call("GET", &format!("/application/{app_id}/message?min_priority=4"), Auth::Token(&client), None).await;
    assert_eq!(high["messages"].as_array().unwrap().len(), 2);
}

#[tokio::test]
async fn delete_messages() {
    let app = TestApp::new().await;
    let (app_id, token) = app.create_app("a").await;
    let client = app.create_client().await;
    let m = app.send(&token, json!({ "message": "one" })).await;
    app.send(&token, json!({ "message": "two" })).await;

    let (s, _) = app.call("DELETE", &format!("/message/{}", m["id"]), Auth::Token(&client), None).await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    let (s, _) = app.call("DELETE", &format!("/message/{}", m["id"]), Auth::Token(&client), None).await;
    assert_eq!(s, StatusCode::NOT_FOUND);

    let (s, _) = app.call("DELETE", &format!("/application/{app_id}/message"), Auth::Token(&client), None).await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    let (_, v) = app.call("GET", "/message", Auth::Token(&client), None).await;
    assert!(v["messages"].as_array().unwrap().is_empty());
}

#[tokio::test]
async fn rotating_a_token_invalidates_the_old_one() {
    let app = TestApp::new().await;
    let (id, old) = app.create_app("a").await;
    let (s, v) = app.call("POST", &format!("/application/{id}/token"), Auth::Basic(ADMIN.0, ADMIN.1), None).await;
    assert_eq!(s, StatusCode::OK);
    let new = v["token"].as_str().unwrap();
    assert_ne!(new, old);
    let (s, _) = app.call("POST", "/message", Auth::Token(&old), Some(json!({ "message": "x" }))).await;
    assert_eq!(s, StatusCode::UNAUTHORIZED);
    app.send(new, json!({ "message": "x" })).await;
}

#[tokio::test]
async fn rate_limit_rejects_bursts() {
    let app = TestApp::with(Config { rate_limit_per_minute: 2, ..Config::default() }).await;
    let (_, token) = app.create_app("noisy").await;
    app.send(&token, json!({ "message": "1" })).await;
    app.send(&token, json!({ "message": "2" })).await;
    let (s, v) = app.call("POST", "/message", Auth::Token(&token), Some(json!({ "message": "3" }))).await;
    assert_eq!(s, StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(v["error_code"], 429);
}

#[tokio::test]
async fn users_are_isolated_and_admin_only_endpoints_are_protected() {
    let app = TestApp::new().await;
    let (app_id, _) = app.create_app("private").await;
    let (s, _) = app
        .call("POST", "/user", Auth::Basic(ADMIN.0, ADMIN.1), Some(json!({ "name": "bob", "password": "bobpassword" })))
        .await;
    assert_eq!(s, StatusCode::CREATED);

    let bob = Auth::Basic("bob", "bobpassword");
    let (s, _) = app.call("GET", &format!("/application/{app_id}"), bob, None).await;
    assert_eq!(s, StatusCode::NOT_FOUND, "other users' applications are invisible");
    let (s, _) = app.call("GET", "/user", Auth::Basic("bob", "bobpassword"), None).await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    let (s, _) = app
        .call(
            "POST",
            "/user",
            Auth::Basic("bob", "bobpassword"),
            Some(json!({ "name": "eve", "password": "evepassword" })),
        )
        .await;
    assert_eq!(s, StatusCode::FORBIDDEN);

    // Duplicate names are a conflict; short passwords are rejected.
    let (s, _) = app
        .call(
            "POST",
            "/user",
            Auth::Basic(ADMIN.0, ADMIN.1),
            Some(json!({ "name": "bob", "password": "another-pass" })),
        )
        .await;
    assert_eq!(s, StatusCode::CONFLICT);
    let (s, _) = app
        .call("POST", "/user", Auth::Basic(ADMIN.0, ADMIN.1), Some(json!({ "name": "x", "password": "short" })))
        .await;
    assert_eq!(s, StatusCode::BAD_REQUEST);

    // The last admin is protected.
    let (s, _) = app.call("PUT", "/user/1", Auth::Basic(ADMIN.0, ADMIN.1), Some(json!({ "admin": false }))).await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    let (s, _) = app.call("DELETE", "/user/1", Auth::Basic(ADMIN.0, ADMIN.1), None).await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn registration_can_be_enabled() {
    let closed = TestApp::new().await;
    let body = json!({ "name": "new", "password": "newpassword" });
    let (s, _) = closed.call("POST", "/user", Auth::None, Some(body.clone())).await;
    assert_eq!(s, StatusCode::UNAUTHORIZED);

    let open = TestApp::with(Config { registration: true, ..Config::default() }).await;
    let (s, v) = open.call("POST", "/user", Auth::None, Some(body)).await;
    assert_eq!(s, StatusCode::CREATED);
    assert_eq!(v["admin"], false);
    let (s, _) = open
        .call("POST", "/user", Auth::None, Some(json!({ "name": "sneaky", "password": "password123", "admin": true })))
        .await;
    assert_eq!(s, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn change_password() {
    let app = TestApp::new().await;
    let (s, _) = app
        .call(
            "POST",
            "/current/user/password",
            Auth::Basic(ADMIN.0, ADMIN.1),
            Some(json!({ "password": "brand-new-pass" })),
        )
        .await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    let (s, _) = app.call("GET", "/current/user", Auth::Basic(ADMIN.0, ADMIN.1), None).await;
    assert_eq!(s, StatusCode::UNAUTHORIZED);
    let (s, v) = app.call("GET", "/current/user", Auth::Basic(ADMIN.0, "brand-new-pass"), None).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(v["admin"], true);
}

#[tokio::test]
async fn retention_keeps_newest_messages_per_app() {
    let app = TestApp::with(Config { max_messages_per_app: 2, ..Config::default() }).await;
    let (_, a) = app.create_app("a").await;
    let (_, b) = app.create_app("b").await;
    for i in 0..4 {
        app.send(&a, json!({ "message": format!("a{i}") })).await;
    }
    app.send(&b, json!({ "message": "b0" })).await;
    let deleted = herald::retention::prune(&app.state).await.unwrap();
    assert_eq!(deleted, 2);
    let client = app.create_client().await;
    let (_, v) = app.call("GET", "/message", Auth::Token(&client), None).await;
    let texts: Vec<&str> = v["messages"].as_array().unwrap().iter().map(|m| m["message"].as_str().unwrap()).collect();
    assert_eq!(texts, vec!["b0", "a3", "a2"]);
}

#[tokio::test]
async fn metrics_are_exposed() {
    let app = TestApp::new().await;
    let (_, token) = app.create_app("m").await;
    app.send(&token, json!({ "message": "x" })).await;
    let req = Request::get("/metrics").body(Body::empty()).unwrap();
    let res = app.router.clone().oneshot(req).await.unwrap();
    let text = String::from_utf8(res.into_body().collect().await.unwrap().to_bytes().to_vec()).unwrap();
    assert!(text.contains("herald_messages_published_total 1"), "{text}");
}
