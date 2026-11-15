//! End-to-end API tests for the M1 acceptance criteria:
//! - tasks move through their lifecycle via the API
//! - the audit log replays the full history
//! - tampering with an event breaks chain verification

mod common;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use tower::ServiceExt;

async fn setup() -> (axum::Router, overmind_server::AppState) {
    // A data directory of its own: the setup code is written there at boot,
    // and `claimed` reads it the way the person at the machine would.
    let data_dir =
        std::env::temp_dir().join(format!("overmind-api-{}", uuid::Uuid::now_v7().simple()));
    let state = overmind_server::init_with(
        "sqlite::memory:",
        overmind_server::Config {
            data_dir: data_dir.clone(),
            ..overmind_server::Config::default()
        },
    )
    .await
    .expect("init in-memory db");
    (
        common::claimed(overmind_server::app(state.clone()), &data_dir).await,
        state,
    )
}

async fn send(
    app: &axum::Router,
    method: &str,
    uri: &str,
    body: Option<Value>,
) -> (StatusCode, Value) {
    let builder = Request::builder().method(method).uri(uri);
    let request = match body {
        Some(v) => builder
            .header("content-type", "application/json")
            .body(Body::from(v.to_string())),
        None => builder.body(Body::empty()),
    }
    .expect("build request");
    let response = app.clone().oneshot(request).await.expect("router responds");
    let status = response.status();
    let bytes = response
        .into_body()
        .collect()
        .await
        .expect("read body")
        .to_bytes();
    let value = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).expect("body is JSON")
    };
    (status, value)
}

#[tokio::test]
async fn full_lifecycle_with_audit_trail() {
    let (app, _state) = setup().await;

    // Company
    let (status, company) = send(
        &app,
        "POST",
        "/api/companies",
        Some(json!({ "name": "Acme" })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let company_id = company["id"].as_str().expect("company id").to_string();

    // Both catalogs are seeded. Since ADR-0021 they are two axes: the
    // archetype is the *function*, the domain is the *field* it works in — so
    // a security reviewer is `reviewer × security`, not a row of its own.
    let (status, catalog) = send(&app, "GET", "/api/archetypes", None).await;
    assert_eq!(status, StatusCode::OK);
    let slugs: Vec<&str> = catalog["archetypes"]
        .as_array()
        .expect("archetypes array")
        .iter()
        .map(|a| a["slug"].as_str().expect("slug"))
        .collect();
    assert!(slugs.contains(&"reviewer"), "catalog: {slugs:?}");

    let (status, catalog) = send(&app, "GET", "/api/domains", None).await;
    assert_eq!(status, StatusCode::OK);
    let domains: Vec<&str> = catalog["domains"]
        .as_array()
        .expect("domains array")
        .iter()
        .map(|d| d["slug"].as_str().expect("slug"))
        .collect();
    assert!(domains.contains(&"security"), "domains: {domains:?}");
    assert!(domains.contains(&"media-av"), "domains: {domains:?}");

    // Hire an agent: archetype defaults + structured override (ADR-0005)
    let (status, agent) = send(
        &app,
        "POST",
        &format!("/api/companies/{company_id}/agents"),
        Some(json!({
            "name": "Sentinel",
            "archetype": "reviewer",
            "domain": "security",
            "traits": { "focus_areas": ["auth", "secrets-handling"] },
            "custom_brief": "Pay special attention to the audit log code."
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "hire failed: {agent}");
    let agent_id = agent["id"].as_str().expect("agent id").to_string();
    // Overridden field takes the patch, untouched fields keep archetype defaults
    assert_eq!(
        agent["traits"]["focus_areas"],
        json!(["auth", "secrets-handling"])
    );
    assert_eq!(agent["traits"]["autonomy"], "propose_only");
    assert_eq!(agent["traits"]["review_strictness"], "strict");

    // Unknown archetype is a 404, not a silent default
    let (status, _) = send(
        &app,
        "POST",
        &format!("/api/companies/{company_id}/agents"),
        Some(json!({ "name": "X", "archetype": "does-not-exist" })),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    // Project -> goal -> task cascade
    let (status, project) = send(
        &app,
        "POST",
        &format!("/api/companies/{company_id}/projects"),
        Some(json!({ "title": "Ship M1" })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let project_id = project["id"].as_str().expect("project id").to_string();

    let (status, goal) = send(
        &app,
        "POST",
        &format!("/api/projects/{project_id}/goals"),
        Some(json!({ "title": "Audit log shipped" })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let goal_id = goal["id"].as_str().expect("goal id").to_string();

    let (status, task) = send(
        &app,
        "POST",
        &format!("/api/companies/{company_id}/tasks"),
        Some(json!({ "title": "Implement hash chain", "goal_id": goal_id, "priority": "high" })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    assert_eq!(task["status"], "backlog");
    assert_eq!(task["priority"], "high");
    let task_id = task["id"].as_str().expect("task id").to_string();

    // Lifecycle: backlog -> todo -> in_progress (assign) -> in_review -> done
    let (status, _) = send(
        &app,
        "POST",
        &format!("/api/tasks/{task_id}/transition"),
        Some(json!({ "to": "todo" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let (status, t) = send(
        &app,
        "POST",
        &format!("/api/tasks/{task_id}/transition"),
        Some(json!({ "to": "in_progress", "agent_id": agent_id })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "transition failed: {t}");
    assert_eq!(t["assignee_agent_id"], json!(agent_id));

    // Invalid transition is rejected with 400 (done requires review first)
    let (status, err) = send(
        &app,
        "POST",
        &format!("/api/tasks/{task_id}/transition"),
        Some(json!({ "to": "done" })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(
        err["error"]
            .as_str()
            .expect("error msg")
            .contains("invalid transition"),
        "unexpected error: {err}"
    );

    for to in ["in_review", "done"] {
        let (status, _) = send(
            &app,
            "POST",
            &format!("/api/tasks/{task_id}/transition"),
            Some(json!({ "to": to })),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "transition to {to} failed");
    }

    // Terminal status: no way out
    let (status, _) = send(
        &app,
        "POST",
        &format!("/api/tasks/{task_id}/transition"),
        Some(json!({ "to": "in_progress" })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    // The audit log replays the full history, in order
    let (status, events) = send(
        &app,
        "GET",
        &format!("/api/audit/events?company_id={company_id}"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let kinds: Vec<&str> = events["events"]
        .as_array()
        .expect("events array")
        .iter()
        .map(|e| e["kind"].as_str().expect("kind"))
        .collect();
    assert_eq!(
        kinds,
        vec![
            "company.created",
            // The founding CEO (M15): a company is never empty.
            "agent.hired",
            "agent.hired",
            "project.created",
            "goal.created",
            "task.created",
            "task.transitioned",
            "task.transitioned",
            "task.transitioned",
            "task.transitioned",
        ]
    );

    // Chain verifies end to end
    let (status, report) = send(&app, "GET", "/api/audit/verify", None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(report["valid"], json!(true), "report: {report}");
    // Twelve: the claim that opens the instance (ADR-0045) and the initial
    // account connection (ADR-0051) are both on the chain now that every
    // suite claims and connects one.
    assert_eq!(report["events_checked"], json!(12));
}

#[tokio::test]
async fn blocked_path_roundtrip() {
    let (app, _state) = setup().await;

    let (_, company) = send(
        &app,
        "POST",
        "/api/companies",
        Some(json!({ "name": "Blockers" })),
    )
    .await;
    let company_id = company["id"].as_str().expect("company id").to_string();
    let (_, task) = send(
        &app,
        "POST",
        &format!("/api/companies/{company_id}/tasks"),
        Some(json!({ "title": "Waits on upstream" })),
    )
    .await;
    let task_id = task["id"].as_str().expect("task id").to_string();

    // backlog -> todo -> blocked -> in_progress
    for to in ["todo", "blocked", "in_progress"] {
        let (status, body) = send(
            &app,
            "POST",
            &format!("/api/tasks/{task_id}/transition"),
            Some(json!({ "to": to })),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "to {to}: {body}");
    }

    // blocked is not reachable from review-less terminal attempts
    let (status, _) = send(
        &app,
        "POST",
        &format!("/api/tasks/{task_id}/transition"),
        Some(json!({ "to": "done" })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn tampering_with_an_event_breaks_the_chain() {
    let (app, state) = setup().await;

    let (_, company) = send(
        &app,
        "POST",
        "/api/companies",
        Some(json!({ "name": "Tamperproof Inc" })),
    )
    .await;
    let company_id = company["id"].as_str().expect("company id").to_string();
    let (_, _) = send(
        &app,
        "POST",
        &format!("/api/companies/{company_id}/projects"),
        Some(json!({ "title": "Real project" })),
    )
    .await;

    // Sane before tampering
    let (_, report) = send(&app, "GET", "/api/audit/verify", None).await;
    assert_eq!(report["valid"], json!(true));

    // The append-only triggers block mutation through the SQL surface...
    let blocked = sqlx::query("UPDATE audit_events SET payload = '{}' WHERE seq = 1")
        .execute(&state.pool)
        .await;
    assert!(blocked.is_err(), "append-only trigger should block UPDATE");

    // ...so simulate an attacker with raw file access: drop the trigger, rewrite history.
    sqlx::query("DROP TRIGGER audit_events_no_update")
        .execute(&state.pool)
        .await
        .expect("drop trigger");
    sqlx::query("UPDATE audit_events SET payload = '{\"name\":\"Innocent Co\"}' WHERE seq = 1")
        .execute(&state.pool)
        .await
        .expect("tamper with event");

    // The hash chain catches it, pointing at the exact event
    let (status, report) = send(&app, "GET", "/api/audit/verify", None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(report["valid"], json!(false));
    assert_eq!(report["first_invalid_seq"], json!(1));
}

/// Deleting a company takes every row it owns -- tasks, agents, projects,
/// the lot -- and returns 404 for whoever asks again. The audit chain is
/// deliberately NOT thinned: history that a company existed, worked and was
/// deleted is exactly what an audit log is for, and the deletion itself is
/// the chain's newest event.
#[tokio::test]
async fn deleting_a_company_takes_its_rows_and_leaves_the_audit_chain_whole() {
    let (app, state) = setup().await;

    let (_, company) = send(
        &app,
        "POST",
        "/api/companies",
        Some(json!({ "name": "Ephemeral" })),
    )
    .await;
    let company_id = company["id"].as_str().expect("company id").to_string();

    // Give it a life worth deleting: project -> goal -> task.
    let (_, project) = send(
        &app,
        "POST",
        &format!("/api/companies/{company_id}/projects"),
        Some(json!({ "title": "Short lived" })),
    )
    .await;
    let project_id = project["id"].as_str().expect("project id").to_string();
    let (_, goal) = send(
        &app,
        "POST",
        &format!("/api/projects/{project_id}/goals"),
        Some(json!({ "title": "Be deleted cleanly" })),
    )
    .await;
    let goal_id = goal["id"].as_str().expect("goal id").to_string();
    let (status, _) = send(
        &app,
        "POST",
        &format!("/api/companies/{company_id}/tasks"),
        Some(json!({ "title": "Leave no orphans", "goal_id": goal_id })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);

    let (status, body) = send(
        &app,
        "DELETE",
        &format!("/api/companies/{company_id}"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "delete failed: {body}");

    // The list no longer names it, and the rows are truly gone.
    let (_, v) = send(&app, "GET", "/api/companies", None).await;
    assert_eq!(v["companies"].as_array().map(Vec::len), Some(0), "{v}");
    for table in ["companies", "tasks", "projects", "agents", "conversations"] {
        let (n,): (i64,) = sqlx::query_as(&format!(
            "SELECT COUNT(*) FROM {table} WHERE {} = ?",
            if table == "companies" {
                "id"
            } else {
                "company_id"
            }
        ))
        .bind(&company_id)
        .fetch_one(&state.pool)
        .await
        .expect("count");
        assert_eq!(n, 0, "{table} still holds rows for the deleted company");
    }

    // The audit chain still verifies, and its newest company event says why.
    let (status, report) = send(&app, "GET", "/api/audit/verify", None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(report["valid"], json!(true), "report: {report}");
    let (_, v) = send(
        &app,
        "GET",
        &format!("/api/audit/events?company_id={company_id}"),
        None,
    )
    .await;
    let kinds: Vec<&str> = v["events"]
        .as_array()
        .expect("events")
        .iter()
        .map(|e| e["kind"].as_str().expect("kind"))
        .collect();
    assert!(
        kinds.contains(&"company.deleted"),
        "the deletion is an audit event: {kinds:?}"
    );

    // Asking again finds nothing: the verb is not idempotent theater.
    let (status, _) = send(
        &app,
        "DELETE",
        &format!("/api/companies/{company_id}"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

/// A session still queued or running is an agent mid-thought: deleting the
/// company under it would leave the runner writing into a void. The door
/// holds with 409 until the work settles.
#[tokio::test]
async fn a_live_session_holds_the_door_against_deletion() {
    let (app, state) = setup().await;

    let (_, company) = send(
        &app,
        "POST",
        "/api/companies",
        Some(json!({ "name": "Busy" })),
    )
    .await;
    let company_id = company["id"].as_str().expect("company id").to_string();
    let (_, agent) = send(
        &app,
        "POST",
        &format!("/api/companies/{company_id}/agents"),
        Some(json!({ "name": "Worker", "archetype": "reviewer" })),
    )
    .await;
    let agent_id = agent["id"].as_str().expect("agent id").to_string();
    let (_, task) = send(
        &app,
        "POST",
        &format!("/api/companies/{company_id}/tasks"),
        Some(json!({ "title": "In flight" })),
    )
    .await;
    let task_id = task["id"].as_str().expect("task id").to_string();

    sqlx::query(
        "INSERT INTO agent_task_sessions
             (id, task_id, agent_id, status, branch, workspace_path, created_at)
         VALUES ('sess-live', ?, ?, 'running', 'work', '/tmp/nowhere', '2026-08-22T00:00:00Z')",
    )
    .bind(&task_id)
    .bind(&agent_id)
    .execute(&state.pool)
    .await
    .expect("insert running session");

    let (status, _) = send(
        &app,
        "DELETE",
        &format!("/api/companies/{company_id}"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);

    // Once the session settles, the same request goes through.
    sqlx::query("UPDATE agent_task_sessions SET status = 'completed' WHERE id = 'sess-live'")
        .execute(&state.pool)
        .await
        .expect("settle session");
    let (status, _) = send(
        &app,
        "DELETE",
        &format!("/api/companies/{company_id}"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
}

/// The company's corner of the data dir goes with it: the ROADMAP names the
/// wound -- cleaning up used to mean surgery on the volume.
#[tokio::test]
async fn deleting_a_company_sweeps_its_directory() {
    let data_dir =
        std::env::temp_dir().join(format!("overmind-del-{}", uuid::Uuid::now_v7().simple()));
    let state = overmind_server::init_with(
        "sqlite::memory:",
        overmind_server::Config {
            data_dir: data_dir.clone(),
            ..overmind_server::Config::default()
        },
    )
    .await
    .expect("init");
    let app = common::claimed(overmind_server::app(state), &data_dir).await;

    let (_, company) = send(
        &app,
        "POST",
        "/api/companies",
        Some(json!({ "name": "Dusty" })),
    )
    .await;
    let company_id = company["id"].as_str().expect("company id").to_string();

    // Whether or not a brain was provisioned, the corner may hold files.
    let corner = data_dir.join("companies").join(&company_id);
    std::fs::create_dir_all(corner.join("brain")).expect("lay a corner");

    let (status, _) = send(
        &app,
        "DELETE",
        &format!("/api/companies/{company_id}"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(
        !corner.exists(),
        "the company's directory should be swept: {corner:?}"
    );
}

/// An approval's durable summary is written in the company's language (M23,
/// carried): the inbox words notifications from kind+params, but the stored
/// summary is what the approvals list shows, and an Italian company used to
/// read "Start ..." there.
#[tokio::test]
async fn an_approvals_summary_speaks_the_companys_language() {
    let (app, _state) = setup().await;
    let (_, company) = send(
        &app,
        "POST",
        "/api/companies",
        Some(json!({ "name": "Rossi Vini", "language": "it" })),
    )
    .await;
    let company_id = company["id"].as_str().expect("company id").to_string();
    let ceo = company["ceo"]["id"].as_str().expect("ceo id").to_string();
    let (s, _) = send(
        &app,
        "POST",
        &format!("/api/agents/{ceo}/approval-gate"),
        Some(json!({ "requires_approval": true })),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let (_, task) = send(
        &app,
        "POST",
        &format!("/api/companies/{company_id}/tasks"),
        Some(json!({ "title": "Listino 2027", "execution_kind": "knowledge" })),
    )
    .await;
    let task_id = task["id"].as_str().expect("task id").to_string();
    send(
        &app,
        "POST",
        &format!("/api/tasks/{task_id}/transition"),
        Some(json!({ "to": "todo" })),
    )
    .await;
    let (s, v) = send(
        &app,
        "POST",
        &format!("/api/tasks/{task_id}/start"),
        Some(json!({ "agent_id": ceo })),
    )
    .await;
    assert_eq!(s, StatusCode::ACCEPTED, "{v}");

    let (_, v) = send(
        &app,
        "GET",
        &format!("/api/companies/{company_id}/approvals"),
        None,
    )
    .await;
    assert_eq!(
        v["approvals"][0]["summary"],
        json!("Avvia «Listino 2027»"),
        "{v}"
    );
}

/// The models endpoint lists models with their provider family.
#[tokio::test]
async fn models_endpoint_returns_models_with_provider_and_known_ids() {
    let (app, _) = setup().await;
    let (status, body) = send(&app, "GET", "/api/models", None).await;
    assert_eq!(status, StatusCode::OK);
    let models = body["models"].as_array().expect("models array");
    assert!(!models.is_empty(), "catalog must not be empty");

    let mut seen_providers = std::collections::HashSet::new();
    for m in models {
        let id = m["id"].as_str().expect("id string");
        let display_name = m["display_name"].as_str().expect("display_name string");
        let provider = m["provider"].as_str().expect("provider string");
        let vision = m["vision"].as_bool().expect("vision bool");

        assert!(!id.is_empty());
        assert!(!display_name.is_empty());
        assert!(vision, "all catalog models currently support vision");
        seen_providers.insert(provider.to_string());
    }

    assert!(
        seen_providers.contains("anthropic"),
        "anthropic models must be listed"
    );
    assert!(
        seen_providers.contains("openai"),
        "openai models must be listed"
    );
    assert!(
        seen_providers.contains("google"),
        "google models must be listed"
    );
}

/// Clearing a conversation deletes its messages and summaries and emits an audit event.
#[tokio::test]
async fn clearing_a_conversation_deletes_its_messages_and_emits_audit() {
    let (app, state) = setup().await;
    let (_, company) = send(
        &app,
        "POST",
        "/api/companies",
        Some(json!({ "name": "ClearingCo" })),
    )
    .await;
    let company_id = company["id"].as_str().expect("company id").to_string();
    let ceo = company["ceo"]["id"].as_str().expect("ceo id").to_string();

    // Post a message in the thread
    let (status, _) = send(
        &app,
        "POST",
        &format!("/api/companies/{company_id}/agents/{ceo}/conversation/messages"),
        Some(json!({ "content": "Ciao Rune, questa è una prova da cancellare" })),
    )
    .await;
    assert_eq!(status, StatusCode::ACCEPTED);

    // Verify conversation has messages
    let (_, convo) = send(
        &app,
        "GET",
        &format!("/api/companies/{company_id}/agents/{ceo}/conversation"),
        None,
    )
    .await;
    assert_eq!(
        convo["messages"].as_array().expect("messages array").len(),
        1
    );

    // Delete the messages
    let (status, res) = send(
        &app,
        "DELETE",
        &format!("/api/companies/{company_id}/agents/{ceo}/conversation/messages"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{res}");
    assert_eq!(res["cleared"], json!(true));
    assert_eq!(res["messages_deleted"], json!(1));

    // Verify conversation is now empty
    let (_, convo_after) = send(
        &app,
        "GET",
        &format!("/api/companies/{company_id}/agents/{ceo}/conversation"),
        None,
    )
    .await;
    assert_eq!(
        convo_after["messages"]
            .as_array()
            .expect("messages array")
            .len(),
        0
    );

    // Verify audit event was appended
    let audit_rows: Vec<(String, String)> = sqlx::query_as(
        "SELECT kind, payload FROM audit_events WHERE company_id = ? AND kind = 'conversation.cleared'",
    )
    .bind(&company_id)
    .fetch_all(&state.pool)
    .await
    .expect("query audit");
    assert_eq!(audit_rows.len(), 1);
    let payload: Value = serde_json::from_str(&audit_rows[0].1).expect("parse payload");
    assert_eq!(payload["agent_id"], json!(ceo));
    assert_eq!(payload["messages_deleted"], json!(1));
}
