mod common;

use clap::Parser;
use common::{graphql_response, setup_mock_server};
use linear_mg::cli::{Cli, Commands};
use linear_mg::output::{OutputFormat, PrettyPrint};
use wiremock::matchers::{body_string_contains, method, path};
use wiremock::{Mock, ResponseTemplate};

#[tokio::test]
async fn test_list_issues() {
    let (server, client) = setup_mock_server().await;
    let fixture = std::fs::read_to_string("tests/fixtures/issues_list.json").unwrap();

    Mock::given(method("POST"))
        .and(path("/graphql"))
        .respond_with(ResponseTemplate::new(200).set_body_string(fixture))
        .mount(&server)
        .await;

    let result = client
        .list_issues(50, None, None, false, "createdAt")
        .await
        .unwrap();

    assert_eq!(result.nodes.len(), 1);
    assert_eq!(result.nodes[0].identifier, "ENG-1");
    assert_eq!(result.nodes[0].title, "Fix bug in login");
    assert!(!result.page_info.has_next_page);
}

#[tokio::test]
async fn test_get_issue() {
    let (server, client) = setup_mock_server().await;

    let response = serde_json::json!({
        "data": {
            "issue": {
                "id": "issue-1",
                "identifier": "ENG-1",
                "title": "Fix bug in login",
                "description": "Login page crashes",
                "priority": 1.0,
                "priorityLabel": "Urgent",
                "estimate": null,
                "dueDate": null,
                "createdAt": "2024-06-01T00:00:00.000Z",
                "updatedAt": "2024-06-15T00:00:00.000Z",
                "completedAt": null,
                "canceledAt": null,
                "archivedAt": null,
                "startedAt": null,
                "branchName": "fix/eng-1",
                "number": 1.0,
                "url": "https://linear.app/test/issue/ENG-1",
                "trashed": false,
                "state": { "id": "s1", "name": "Todo", "type": "unstarted", "color": "#ccc" },
                "assignee": null,
                "creator": null,
                "team": { "id": "t1", "name": "Engineering", "key": "ENG" },
                "project": null,
                "cycle": null,
                "parent": null,
                "labels": { "nodes": [] }
            }
        }
    });

    Mock::given(method("POST"))
        .and(path("/graphql"))
        .respond_with(ResponseTemplate::new(200).set_body_json(&response))
        .mount(&server)
        .await;

    let issue = client.get_issue("issue-1").await.unwrap();
    assert_eq!(issue.identifier, "ENG-1");
    assert_eq!(issue.title, "Fix bug in login");
    // Relations default to empty when the response omits them.
    assert!(issue.relations.nodes.is_empty());
    assert!(issue.inverse_relations.nodes.is_empty());
    // Milestone is optional and defaults to None when omitted.
    assert!(issue.project_milestone.is_none());
}

#[tokio::test]
async fn test_update_issue_links_milestone() {
    let (server, client) = setup_mock_server().await;

    let response = serde_json::json!({
        "data": {
            "issueUpdate": {
                "success": true,
                "issue": {
                    "id": "issue-1",
                    "identifier": "ENG-1",
                    "title": "Fix bug in login",
                    "description": null,
                    "priority": 1.0,
                    "priorityLabel": "Urgent",
                    "estimate": null,
                    "dueDate": null,
                    "createdAt": "2024-06-01T00:00:00.000Z",
                    "updatedAt": "2024-06-15T00:00:00.000Z",
                    "completedAt": null,
                    "canceledAt": null,
                    "archivedAt": null,
                    "startedAt": null,
                    "branchName": "fix/eng-1",
                    "number": 1.0,
                    "url": "https://linear.app/test/issue/ENG-1",
                    "trashed": false,
                    "state": { "id": "s1", "name": "Todo", "type": "unstarted", "color": "#ccc" },
                    "assignee": null,
                    "creator": null,
                    "team": { "id": "t1", "name": "Engineering", "key": "ENG" },
                    "project": { "id": "proj-1", "name": "Mobile App", "slugId": "mobile-app" },
                    "projectMilestone": { "id": "ms-1", "name": "Beta", "targetDate": "2024-09-30" },
                    "cycle": null,
                    "parent": null,
                    "labels": { "nodes": [] }
                }
            }
        }
    });

    // Only matches when the mutation input carries projectMilestoneId, so this
    // verifies the link is sent to the API and the milestone is read back.
    Mock::given(method("POST"))
        .and(path("/graphql"))
        .and(wiremock::matchers::body_string_contains(
            "projectMilestoneId",
        ))
        .and(wiremock::matchers::body_string_contains("ms-1"))
        .respond_with(ResponseTemplate::new(200).set_body_json(&response))
        .mount(&server)
        .await;

    let payload = client
        .update_issue(
            "issue-1",
            serde_json::json!({ "projectMilestoneId": "ms-1" }),
        )
        .await
        .unwrap();
    assert!(payload.success);
    let ms = payload.issue.unwrap().project_milestone.unwrap();
    assert_eq!(ms.id, "ms-1");
    assert_eq!(ms.name, "Beta");
    assert_eq!(ms.target_date.as_deref(), Some("2024-09-30"));
}

fn relation_json(id: &str, ty: &str, source: &str, target: &str) -> serde_json::Value {
    serde_json::json!({
        "id": id,
        "type": ty,
        "createdAt": "2024-06-01T00:00:00.000Z",
        "updatedAt": "2024-06-01T00:00:00.000Z",
        "issue": { "id": "u-source", "identifier": source, "title": "Source issue" },
        "relatedIssue": { "id": "u-target", "identifier": target, "title": "Target issue" }
    })
}

/// The issues_list.json fixture with `fields` set on its only issue.
fn issues_list_with(fields: serde_json::Value) -> serde_json::Value {
    let fixture = std::fs::read_to_string("tests/fixtures/issues_list.json").unwrap();
    let mut response: serde_json::Value = serde_json::from_str(&fixture).unwrap();
    for (k, v) in fields.as_object().unwrap() {
        response["data"]["issues"]["nodes"][0][k] = v.clone();
    }
    response
}

#[tokio::test]
async fn test_list_issues_includes_relations() {
    let (server, client) = setup_mock_server().await;
    let page_info = |has_next: bool| {
        serde_json::json!({
            "hasNextPage": has_next, "hasPreviousPage": false, "endCursor": null, "startCursor": null
        })
    };
    let response = issues_list_with(serde_json::json!({
        "relations": {
            "nodes": [relation_json("rel-1", "blocks", "ENG-1", "ENG-2")],
            "pageInfo": page_info(true)
        },
        "inverseRelations": {
            "nodes": [relation_json("rel-2", "blocks", "ENG-3", "ENG-1")],
            "pageInfo": page_info(false)
        }
    }));

    // Only matches when the list query actually selects both directions.
    Mock::given(method("POST"))
        .and(path("/graphql"))
        .and(body_string_contains(" relations(first: 50)"))
        .and(body_string_contains("inverseRelations(first: 50)"))
        .respond_with(ResponseTemplate::new(200).set_body_json(&response))
        .mount(&server)
        .await;

    let result = client
        .list_issues(50, None, None, false, "createdAt")
        .await
        .unwrap();
    let issue = &result.nodes[0];
    assert_eq!(issue.relations.nodes[0].related_issue.identifier, "ENG-2");
    assert_eq!(issue.inverse_relations.nodes[0].issue.identifier, "ENG-3");

    // Truncated relations are flagged in the JSON output.
    let json = serde_json::to_value(issue).unwrap();
    assert_eq!(json["relations"]["pageInfo"]["hasNextPage"], true);
    assert_eq!(json["inverseRelations"]["pageInfo"]["hasNextPage"], false);
}

#[tokio::test]
async fn test_issue_created_by_bot_or_external_user() {
    let bot = serde_json::json!({
        "id": null, "name": "Jira", "type": "import", "subType": null, "userDisplayName": null
    });
    let external = serde_json::json!({
        "id": "ext-1", "name": "Pat Lee", "displayName": "pat", "email": null
    });
    let cases = [
        (
            serde_json::json!({ "creator": null, "botActor": bot }),
            "Creator:   Jira (bot)",
        ),
        // The person is more useful than the integration that relayed them.
        (
            serde_json::json!({ "creator": null, "botActor": bot, "externalUserCreator": external }),
            "Creator:   pat (external)",
        ),
        (serde_json::json!({}), "Creator:   Other User"),
    ];
    for (fields, expected) in cases {
        let (server, client) = setup_mock_server().await;
        Mock::given(method("POST"))
            .and(path("/graphql"))
            .and(body_string_contains("botActor"))
            .and(body_string_contains("externalUserCreator"))
            .respond_with(ResponseTemplate::new(200).set_body_json(issues_list_with(fields)))
            .mount(&server)
            .await;

        let result = client
            .list_issues(50, None, None, false, "createdAt")
            .await
            .unwrap();
        let rendered = result.nodes[0].pretty();
        assert!(rendered.contains(expected), "{rendered}");
    }
}

#[tokio::test]
async fn test_list_issues_updated_since_filter() {
    for (args, value) in [
        (vec!["--updated-since", "2024-06-01"], "2024-06-01"),
        (vec!["--updated-since=-P7D"], "-P7D"),
    ] {
        let (server, client) = setup_mock_server().await;
        let filter = format!(r#""filter":{{"updatedAt":{{"gte":"{value}"}}}}"#);
        Mock::given(method("POST"))
            .and(path("/graphql"))
            .and(body_string_contains(filter))
            .respond_with(
                ResponseTemplate::new(200).set_body_json(issues_list_with(serde_json::json!({}))),
            )
            .expect(1)
            .mount(&server)
            .await;

        let cli = Cli::parse_from(["linear-mg", "issues", "list"].into_iter().chain(args));
        let Commands::Issues(cmd) = cli.command else {
            panic!("expected issues command");
        };
        cmd.run(&client, &OutputFormat::Json).await.unwrap();
        server.verify().await;
    }
}

#[tokio::test]
async fn test_list_issue_relations() {
    let (server, client) = setup_mock_server().await;

    let response = graphql_response(serde_json::json!({
        "issue": {
            "relations": { "nodes": [relation_json("rel-1", "blocks", "ENG-1", "ENG-2")] },
            "inverseRelations": { "nodes": [relation_json("rel-2", "blocks", "ENG-3", "ENG-1")] }
        }
    }));

    Mock::given(method("POST"))
        .and(path("/graphql"))
        .respond_with(ResponseTemplate::new(200).set_body_string(response))
        .mount(&server)
        .await;

    let (relations, inverse) = client.list_issue_relations("ENG-1").await.unwrap();

    assert_eq!(relations.len(), 1);
    assert_eq!(relations[0].id, "rel-1");
    assert_eq!(relations[0].relation_type, "blocks");
    assert_eq!(relations[0].related_issue.identifier, "ENG-2");

    assert_eq!(inverse.len(), 1);
    assert_eq!(inverse[0].id, "rel-2");
    assert_eq!(inverse[0].issue.identifier, "ENG-3");
}

#[tokio::test]
async fn test_create_issue_relation() {
    let (server, client) = setup_mock_server().await;

    let response = graphql_response(serde_json::json!({
        "issueRelationCreate": {
            "success": true,
            "issueRelation": relation_json("rel-1", "blocks", "ENG-1", "ENG-2")
        }
    }));

    Mock::given(method("POST"))
        .and(path("/graphql"))
        .respond_with(ResponseTemplate::new(200).set_body_string(response))
        .mount(&server)
        .await;

    let input = serde_json::json!({
        "issueId": "ENG-1", "relatedIssueId": "ENG-2", "type": "blocks"
    });
    let payload = client.create_issue_relation(input).await.unwrap();

    assert!(payload.success);
    let rel = payload.issue_relation.unwrap();
    assert_eq!(rel.relation_type, "blocks");
    assert_eq!(rel.issue.identifier, "ENG-1");
    assert_eq!(rel.related_issue.identifier, "ENG-2");
}

#[tokio::test]
async fn test_delete_issue_relation() {
    let (server, client) = setup_mock_server().await;

    let response = graphql_response(serde_json::json!({
        "issueRelationDelete": { "success": true }
    }));

    Mock::given(method("POST"))
        .and(path("/graphql"))
        .respond_with(ResponseTemplate::new(200).set_body_string(response))
        .mount(&server)
        .await;

    let payload = client.delete_issue_relation("rel-1").await.unwrap();
    assert!(payload.success);
}
