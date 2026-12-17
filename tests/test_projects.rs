mod common;

use common::{graphql_response, setup_mock_server};
use linear_mg::cli::resolve;
use linear_mg::output::PrettyPrint;
use serde_json::{Value, json};
use wiremock::matchers::{body_string_contains, method, path};
use wiremock::{Mock, ResponseTemplate};

fn teams_json(keys: &[&str], has_next: bool) -> Value {
    let nodes: Vec<Value> = keys
        .iter()
        .map(|k| json!({ "id": format!("team-{k}"), "name": k, "key": k }))
        .collect();
    json!({
        "nodes": nodes,
        "pageInfo": {
            "hasNextPage": has_next,
            "hasPreviousPage": false,
            "endCursor": null,
            "startCursor": null
        }
    })
}

fn project_node(id: &str, name: &str, slug: &str, status: &str) -> Value {
    json!({
        "id": id,
        "name": name,
        "slugId": slug,
        "description": "",
        "icon": null,
        "color": "#000000",
        "priority": 0,
        "priorityLabel": "No priority",
        "progress": 0.0,
        "startDate": null,
        "targetDate": null,
        "startedAt": null,
        "completedAt": null,
        "canceledAt": null,
        "createdAt": "2024-06-01T00:00:00.000Z",
        "updatedAt": "2024-06-01T00:00:00.000Z",
        "archivedAt": null,
        "trashed": false,
        "url": "https://linear.app/test/project/x",
        "content": null,
        "lead": null,
        "creator": null,
        "status": { "id": "st-1", "name": status, "color": "#abcabc" },
        "teams": teams_json(&["ENG"], false)
    })
}

fn projects_list_response(nodes: Vec<Value>) -> String {
    graphql_response(json!({
        "projects": {
            "nodes": nodes,
            "pageInfo": {
                "hasNextPage": false,
                "hasPreviousPage": false,
                "endCursor": null,
                "startCursor": null
            }
        }
    }))
}

#[tokio::test]
async fn test_list_projects_with_status_filter() {
    let (server, client) = setup_mock_server().await;

    // The mock only matches if the outgoing GraphQL body actually carries the
    // status filter, so this verifies the filter is wired into the request.
    Mock::given(method("POST"))
        .and(path("/graphql"))
        .and(body_string_contains("eqIgnoreCase"))
        .and(body_string_contains("In Progress"))
        .respond_with(
            ResponseTemplate::new(200).set_body_string(projects_list_response(vec![project_node(
                "proj-1",
                "Mobile App",
                "mobile-app",
                "In Progress",
            )])),
        )
        .mount(&server)
        .await;

    let filter = json!({ "status": { "name": { "eqIgnoreCase": "In Progress" } } });
    let result = client
        .list_projects(50, None, false, "updatedAt", Some(filter))
        .await
        .unwrap();

    assert_eq!(result.nodes.len(), 1);
    assert_eq!(result.nodes[0].name, "Mobile App");
    assert_eq!(result.nodes[0].status.name, "In Progress");
}

#[tokio::test]
async fn test_list_projects_includes_teams() {
    let (server, client) = setup_mock_server().await;
    let mut shared = project_node("proj-1", "Mobile App", "mobile-app", "Planned");
    shared["teams"] = teams_json(&["ENG", "OPS"], false);
    let mut many = project_node("proj-2", "Everyone", "everyone", "Planned");
    many["teams"] = teams_json(&["ENG"], true);

    // Only matches when the query actually selects the projects' teams.
    Mock::given(method("POST"))
        .and(path("/graphql"))
        .and(body_string_contains("teams(first: 10)"))
        .respond_with(
            ResponseTemplate::new(200).set_body_string(projects_list_response(vec![shared, many])),
        )
        .mount(&server)
        .await;

    let result = client
        .list_projects(50, None, false, "updatedAt", None)
        .await
        .unwrap();

    let teams = &result.nodes[0].teams.nodes;
    assert_eq!(teams.len(), 2);
    assert_eq!(teams[0].id, "team-ENG");
    assert_eq!(teams[1].key, "OPS");
    assert_eq!(result.nodes[0].pretty_row()[1], "ENG,OPS");
    assert!(result.nodes[0].pretty().contains("Teams:     ENG,OPS"));

    // A project with more teams than were fetched says so.
    assert!(result.nodes[1].teams.page_info.has_next_page);
    assert_eq!(result.nodes[1].pretty_row()[1], "ENG,…");
    let json = serde_json::to_value(&result.nodes[1]).unwrap();
    assert_eq!(json["teams"]["pageInfo"]["hasNextPage"], true);
}

#[tokio::test]
async fn test_resolve_project_by_name_and_slug() {
    let (server, client) = setup_mock_server().await;
    Mock::given(method("POST"))
        .and(path("/graphql"))
        .respond_with(
            ResponseTemplate::new(200).set_body_string(projects_list_response(vec![
                project_node("proj-1", "Mobile App", "mobile-app", "In Progress"),
                project_node("proj-2", "Web App", "web-app", "Planned"),
            ])),
        )
        .mount(&server)
        .await;

    // By name (case-insensitive)
    let by_name = resolve::resolve_project(&client, "web app").await.unwrap();
    assert_eq!(by_name, "proj-2");

    // By slug
    let by_slug = resolve::resolve_project(&client, "mobile-app")
        .await
        .unwrap();
    assert_eq!(by_slug, "proj-1");
}

#[tokio::test]
async fn test_resolve_project_duplicate_name_is_ambiguous() {
    let (server, client) = setup_mock_server().await;
    Mock::given(method("POST"))
        .and(path("/graphql"))
        .respond_with(
            ResponseTemplate::new(200).set_body_string(projects_list_response(vec![
                project_node("proj-1", "Platform", "platform-a", "In Progress"),
                project_node("proj-2", "Platform", "platform-b", "Planned"),
            ])),
        )
        .mount(&server)
        .await;

    let err = resolve::resolve_project(&client, "Platform")
        .await
        .unwrap_err();
    match err {
        linear_mg::error::CliError::InvalidInput(msg) => {
            assert!(
                msg.contains("platform-a") && msg.contains("platform-b"),
                "{msg}"
            );
        }
        other => panic!("expected InvalidInput, got {other:?}"),
    }

    // A slug still resolves unambiguously.
    let by_slug = resolve::resolve_project(&client, "platform-b")
        .await
        .unwrap();
    assert_eq!(by_slug, "proj-2");
}

#[tokio::test]
async fn test_resolve_project_not_found() {
    let (server, client) = setup_mock_server().await;
    Mock::given(method("POST"))
        .and(path("/graphql"))
        .respond_with(
            ResponseTemplate::new(200).set_body_string(projects_list_response(vec![project_node(
                "proj-1",
                "Mobile App",
                "mobile-app",
                "In Progress",
            )])),
        )
        .mount(&server)
        .await;

    let err = resolve::resolve_project(&client, "Nonexistent")
        .await
        .unwrap_err();
    // Unknown project maps to not-found (exit code 4).
    assert_eq!(err.exit_code(), 4);
}

#[tokio::test]
async fn test_resolve_project_uuid_passthrough() {
    let (_server, client) = setup_mock_server().await;
    let uuid = "abcdef12-3456-7890-abcd-ef1234567890";
    let resolved = resolve::resolve_project(&client, uuid).await.unwrap();
    assert_eq!(resolved, uuid);
}
