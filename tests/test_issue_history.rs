mod common;

use clap::Parser;
use common::{graphql_response, setup_mock_server};
use linear_mg::cli::{Cli, Commands};
use linear_mg::graphql::history::IssueHistoryList;
use linear_mg::output::{OutputFormat, PrettyPrint};
use serde_json::{Value, json};
use wiremock::matchers::{body_string_contains, method, path};
use wiremock::{Mock, ResponseTemplate};

fn user(name: &str) -> Value {
    json!({ "id": format!("user-{name}"), "name": name, "displayName": name, "email": format!("{name}@example.com") })
}

fn state(name: &str) -> Value {
    json!({ "id": format!("state-{name}"), "name": name, "type": "started", "color": "#ccc" })
}

/// A history entry with every from/to field null, overridden by `changes`.
fn entry(id: &str, changes: Value) -> Value {
    let mut entry = json!({
        "id": id,
        "createdAt": "2024-06-01T12:30:00.000Z",
        "actor": user("alice"),
        "botActor": null,
        "fromState": null,
        "toState": null,
        "fromAssignee": null,
        "toAssignee": null
    });
    for (k, v) in changes.as_object().unwrap() {
        entry[k] = v.clone();
    }
    entry
}

fn history_page(nodes: Vec<Value>, next: Option<&str>) -> String {
    graphql_response(json!({
        "issue": {
            "history": {
                "nodes": nodes,
                "pageInfo": {
                    "hasNextPage": next.is_some(),
                    "hasPreviousPage": false,
                    "endCursor": next,
                    "startCursor": null
                }
            }
        }
    }))
}

#[tokio::test]
async fn test_history_reports_who_changed_what_and_when() {
    let (server, client) = setup_mock_server().await;
    let nodes = vec![
        entry(
            "h3",
            json!({
                "actor": null,
                "botActor": { "id": null, "name": "GitHub", "type": "github", "subType": null, "userDisplayName": null },
                "fromState": state("In Review"),
                "toState": state("Done")
            }),
        ),
        entry("h2", json!({ "fromAssignee": user("bob") })),
        entry(
            "h1",
            json!({ "fromAssignee": user("alice"), "toAssignee": user("bob") }),
        ),
        entry("h0", json!({})),
    ];
    Mock::given(method("POST"))
        .and(path("/graphql"))
        .and(body_string_contains("fromState"))
        .and(body_string_contains("toAssignee"))
        .respond_with(ResponseTemplate::new(200).set_body_string(history_page(nodes, None)))
        .mount(&server)
        .await;

    let mut history = client
        .list_issue_history("ENG-1", 250, None)
        .await
        .unwrap()
        .nodes;

    // A status change made by an integration has a bot actor and no user.
    assert!(history[0].changes_state() && !history[0].changes_assignee());
    assert!(history[0].actor.is_none());
    assert_eq!(history[0].from_state.as_ref().unwrap().name, "In Review");
    assert_eq!(history[0].to_state.as_ref().unwrap().name, "Done");
    // Unassigning only sets `fromAssignee`, and still counts as a change.
    assert!(history[1].changes_assignee());
    // Other kinds of change (title, labels, ...) are neither.
    assert!(!history[3].changes_state() && !history[3].changes_assignee());

    history.pop();
    let rendered = IssueHistoryList { nodes: history }.pretty();
    assert!(
        rendered.contains("2024-06-01 12:30  GitHub (bot)"),
        "{rendered}"
    );
    assert!(rendered.contains("State: In Review → Done"), "{rendered}");
    assert!(
        rendered.contains("Assignee: bob → unassigned"),
        "{rendered}"
    );
    assert!(rendered.contains("Assignee: alice → bob"), "{rendered}");
    assert!(rendered.contains("3 changes"), "{rendered}");
}

#[tokio::test]
async fn test_history_command_reads_every_page() {
    let (server, client) = setup_mock_server().await;
    // The first page holds nothing relevant, so stopping there would wrongly
    // report no changes.
    Mock::given(method("POST"))
        .and(body_string_contains("\"after\":null"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_string(history_page(vec![entry("h2", json!({}))], Some("page-2"))),
        )
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(body_string_contains("\"after\":\"page-2\""))
        .respond_with(ResponseTemplate::new(200).set_body_string(history_page(
            vec![entry("h1", json!({ "toState": state("Done") }))],
            None,
        )))
        .expect(1)
        .mount(&server)
        .await;

    let cli = Cli::parse_from(["linear-mg", "issues", "history", "ENG-1"]);
    let Commands::Issues(cmd) = cli.command else {
        panic!("expected issues command");
    };
    cmd.run(&client, &OutputFormat::Json).await.unwrap();
    server.verify().await;
}

#[test]
fn test_empty_history_pretty() {
    let rendered = IssueHistoryList { nodes: vec![] }.pretty();
    assert_eq!(rendered, "No status or assignee changes.");
}
