mod common;

use clap::Parser;
use common::{graphql_response, setup_mock_server};
use linear_mg::cli::{Cli, Commands};
use linear_mg::graphql::comments::CommentThreads;
use linear_mg::graphql::common::{ListResponse, PageInfoResponse};
use linear_mg::output::{OutputFormat, PrettyPrint};
use wiremock::matchers::{body_string_contains, method, path};
use wiremock::{Mock, ResponseTemplate};

#[tokio::test]
async fn test_list_comments() {
    let (server, client) = setup_mock_server().await;
    let fixture = std::fs::read_to_string("tests/fixtures/comments_list.json").unwrap();

    Mock::given(method("POST"))
        .and(path("/graphql"))
        .respond_with(ResponseTemplate::new(200).set_body_string(fixture))
        .mount(&server)
        .await;

    let result = client
        .list_comments(50, None, false, "createdAt", None)
        .await
        .unwrap();

    assert_eq!(result.nodes.len(), 1);
    assert_eq!(result.nodes[0].id, "comment-1");
    assert_eq!(result.nodes[0].body, "This looks good to me");
    assert!(result.nodes[0].user.is_some());
    assert!(result.nodes[0].issue.is_some());
    assert!(!result.page_info.has_next_page);

    // The nested reply is surfaced under the root's children and identifies its
    // parent (issue #8).
    let children = &result.nodes[0].children.nodes;
    assert_eq!(children.len(), 1);
    assert_eq!(children[0].id, "reply-1");
    assert_eq!(
        children[0].parent.as_ref().map(|p| p.id.as_str()),
        Some("comment-1")
    );
}

#[tokio::test]
async fn test_list_comments_pretty_shows_nested_replies() {
    let (server, client) = setup_mock_server().await;
    let fixture = std::fs::read_to_string("tests/fixtures/comments_list.json").unwrap();

    Mock::given(method("POST"))
        .and(path("/graphql"))
        .respond_with(ResponseTemplate::new(200).set_body_string(fixture))
        .mount(&server)
        .await;

    let conn = client
        .list_comments(50, None, false, "createdAt", None)
        .await
        .unwrap();
    let threads = CommentThreads(ListResponse {
        page_info: PageInfoResponse {
            has_next_page: conn.page_info.has_next_page,
            end_cursor: conn.page_info.end_cursor.clone(),
        },
        nodes: conn.nodes,
    });

    let rendered = threads.pretty();
    // Root comment header plus the reply nested beneath it with a ↳ marker.
    assert!(rendered.contains("Comment on ENG-1"));
    assert!(rendered.contains("This looks good to me"));
    assert!(rendered.contains("Replies (1):"));
    assert!(rendered.contains("↳ Reviewer"));
    assert!(rendered.contains("1 threads (2 comments)"));
}

#[tokio::test]
async fn test_list_comments_indicates_more_replies() {
    let (server, client) = setup_mock_server().await;

    // A root comment whose child connection reports hasNextPage: true — i.e. more
    // replies exist than were pulled inline.
    let response = graphql_response(serde_json::json!({
        "comments": {
            "nodes": [{
                "id": "root-1",
                "body": "Kicking off the thread",
                "createdAt": "2024-06-01T00:00:00.000Z",
                "updatedAt": "2024-06-01T00:00:00.000Z",
                "editedAt": null, "archivedAt": null, "resolvedAt": null,
                "url": "https://linear.app/test/issue/ENG-1#root-1",
                "user": {"id": "u1", "name": "Alice", "displayName": "Alice", "email": "a@x.com"},
                "issue": {"id": "issue-1", "identifier": "ENG-1", "title": "Fix bug"},
                "parent": null,
                "children": {
                    "nodes": [{
                        "id": "r1",
                        "body": "First reply",
                        "createdAt": "2024-06-01T01:00:00.000Z",
                        "updatedAt": "2024-06-01T01:00:00.000Z",
                        "editedAt": null, "archivedAt": null, "resolvedAt": null,
                        "url": "https://linear.app/test/issue/ENG-1#r1",
                        "user": {"id": "u2", "name": "Bob", "displayName": "Bob", "email": "b@x.com"},
                        "issue": {"id": "issue-1", "identifier": "ENG-1", "title": "Fix bug"},
                        "parent": {"id": "root-1", "body": "Kicking off the thread"}
                    }],
                    "pageInfo": {"hasNextPage": true, "hasPreviousPage": false, "endCursor": "c1", "startCursor": "c0"}
                }
            }],
            "pageInfo": {"hasNextPage": false, "hasPreviousPage": false, "endCursor": "end", "startCursor": "start"}
        }
    }));

    Mock::given(method("POST"))
        .and(path("/graphql"))
        .respond_with(ResponseTemplate::new(200).set_body_string(response))
        .mount(&server)
        .await;

    let conn = client
        .list_comments(50, None, false, "createdAt", None)
        .await
        .unwrap();

    // The child connection's pageInfo is preserved for programmatic consumers.
    assert!(conn.nodes[0].children.has_more());

    let threads = CommentThreads(ListResponse {
        page_info: PageInfoResponse {
            has_next_page: conn.page_info.has_next_page,
            end_cursor: conn.page_info.end_cursor.clone(),
        },
        nodes: conn.nodes,
    });
    let rendered = threads.pretty();
    // The rendered thread points at the command to page through the rest.
    assert!(rendered.contains("more replies"));
    assert!(rendered.contains("comments list --parent root-1"));
}

#[tokio::test]
async fn test_get_comment() {
    let (server, client) = setup_mock_server().await;

    let response = graphql_response(serde_json::json!({
        "comment": {
            "id": "comment-1",
            "body": "This looks good to me",
            "createdAt": "2024-06-01T00:00:00.000Z",
            "updatedAt": "2024-06-01T00:00:00.000Z",
            "editedAt": null,
            "archivedAt": null,
            "resolvedAt": null,
            "url": "https://linear.app/test/issue/ENG-1#comment-1",
            "user": {
                "id": "user-123",
                "name": "Test User",
                "displayName": "Test User",
                "email": "test@example.com"
            },
            "issue": {
                "id": "issue-1",
                "identifier": "ENG-1",
                "title": "Fix bug in login"
            },
            "parent": null
        }
    }));

    Mock::given(method("POST"))
        .and(path("/graphql"))
        .respond_with(ResponseTemplate::new(200).set_body_string(response))
        .mount(&server)
        .await;

    let comment = client.get_comment("comment-1").await.unwrap();

    assert_eq!(comment.id, "comment-1");
    assert_eq!(comment.body, "This looks good to me");
    assert_eq!(comment.url, "https://linear.app/test/issue/ENG-1#comment-1");
}

#[tokio::test]
async fn test_create_comment() {
    let (server, client) = setup_mock_server().await;

    let response = graphql_response(serde_json::json!({
        "commentCreate": {
            "success": true,
            "comment": {
                "id": "comment-2",
                "body": "New comment",
                "createdAt": "2024-06-02T00:00:00.000Z",
                "updatedAt": "2024-06-02T00:00:00.000Z",
                "editedAt": null,
                "archivedAt": null,
                "resolvedAt": null,
                "url": "https://linear.app/test/issue/ENG-1#comment-2",
                "user": {
                    "id": "user-123",
                    "name": "Test User",
                    "displayName": "Test User",
                    "email": "test@example.com"
                },
                "issue": {
                    "id": "issue-1",
                    "identifier": "ENG-1",
                    "title": "Fix bug in login"
                },
                "parent": null
            }
        }
    }));

    Mock::given(method("POST"))
        .and(path("/graphql"))
        .respond_with(ResponseTemplate::new(200).set_body_string(response))
        .mount(&server)
        .await;

    let input = serde_json::json!({ "issueId": "issue-1", "body": "New comment" });
    let payload = client.create_comment(input).await.unwrap();

    assert!(payload.success);
    assert!(payload.comment.is_some());
    assert_eq!(payload.comment.unwrap().body, "New comment");
}

#[tokio::test]
async fn test_update_comment() {
    let (server, client) = setup_mock_server().await;

    let response = graphql_response(serde_json::json!({
        "commentUpdate": {
            "success": true,
            "comment": {
                "id": "comment-1",
                "body": "Updated body",
                "createdAt": "2024-06-01T00:00:00.000Z",
                "updatedAt": "2024-06-02T00:00:00.000Z",
                "editedAt": "2024-06-02T00:00:00.000Z",
                "archivedAt": null,
                "resolvedAt": null,
                "url": "https://linear.app/test/issue/ENG-1#comment-1",
                "user": {
                    "id": "user-123",
                    "name": "Test User",
                    "displayName": "Test User",
                    "email": "test@example.com"
                },
                "issue": {
                    "id": "issue-1",
                    "identifier": "ENG-1",
                    "title": "Fix bug in login"
                },
                "parent": null
            }
        }
    }));

    Mock::given(method("POST"))
        .and(path("/graphql"))
        .respond_with(ResponseTemplate::new(200).set_body_string(response))
        .mount(&server)
        .await;

    let input = serde_json::json!({ "body": "Updated body" });
    let payload = client.update_comment("comment-1", input).await.unwrap();

    assert!(payload.success);
    assert_eq!(payload.comment.unwrap().body, "Updated body");
}

#[tokio::test]
async fn test_delete_comment() {
    let (server, client) = setup_mock_server().await;

    let response = graphql_response(serde_json::json!({
        "commentDelete": {
            "success": true
        }
    }));

    Mock::given(method("POST"))
        .and(path("/graphql"))
        .respond_with(ResponseTemplate::new(200).set_body_string(response))
        .mount(&server)
        .await;

    let payload = client.delete_comment("comment-1").await.unwrap();

    assert!(payload.success);
}

/// The comments_list.json fixture with `fields` set on its only root comment.
fn comments_list_with(fields: serde_json::Value) -> serde_json::Value {
    let fixture = std::fs::read_to_string("tests/fixtures/comments_list.json").unwrap();
    let mut response: serde_json::Value = serde_json::from_str(&fixture).unwrap();
    for (k, v) in fields.as_object().unwrap() {
        response["data"]["comments"]["nodes"][0][k] = v.clone();
    }
    response
}

#[tokio::test]
async fn test_list_comments_includes_reactions() {
    let (server, client) = setup_mock_server().await;
    let bob = serde_json::json!({
        "id": "u2", "name": "Bob", "displayName": "bob", "email": "bob@example.com"
    });
    let pat = serde_json::json!({
        "id": "ext-1", "name": "Pat Lee", "displayName": "pat", "email": null
    });
    let reaction = |id: &str, emoji: &str, user: &serde_json::Value, ext: &serde_json::Value| {
        serde_json::json!({
            "id": id, "emoji": emoji, "createdAt": "2024-06-02T00:00:00.000Z",
            "user": user, "externalUser": ext
        })
    };
    let null = serde_json::Value::Null;
    let response = comments_list_with(serde_json::json!({
        "reactions": [
            reaction("re-1", "+1", &bob, &null),
            reaction("re-2", "tada", &bob, &null),
            reaction("re-3", "+1", &null, &pat),
        ]
    }));

    // Only matches when the query actually selects reactions.
    Mock::given(method("POST"))
        .and(path("/graphql"))
        .and(body_string_contains("reactions { id emoji createdAt"))
        .respond_with(ResponseTemplate::new(200).set_body_json(response))
        .mount(&server)
        .await;

    let conn = client
        .list_comments(50, None, false, "createdAt", None)
        .await
        .unwrap();
    let comment = &conn.nodes[0];
    assert_eq!(comment.reactions.len(), 3);
    assert_eq!(comment.reactions[0].emoji, "+1");
    assert_eq!(
        comment.reactions[0].user.as_ref().unwrap().display_name,
        "bob"
    );
    assert_eq!(
        comment.reactions[2]
            .external_user
            .as_ref()
            .unwrap()
            .display_name,
        "pat"
    );
    // Reactions reach the JSON output, and replies without any are unaffected.
    let json = serde_json::to_value(comment).unwrap();
    assert_eq!(json["reactions"][1]["emoji"], "tada");
    assert_eq!(
        json["children"]["nodes"][0]["reactions"],
        serde_json::json!([])
    );

    assert!(comment.pretty().contains("Reactions: [+1 x2, tada x1]"));
}

#[tokio::test]
async fn test_comment_by_bot_or_external_user() {
    let bot = serde_json::json!({
        "id": null, "name": "Slack", "type": "slack", "subType": null, "userDisplayName": null
    });
    let external = serde_json::json!({
        "id": "ext-1", "name": "Pat Lee", "displayName": "pat", "email": null
    });
    for (fields, expected) in [
        (
            serde_json::json!({ "user": null, "botActor": bot }),
            "Author:   Slack (bot)",
        ),
        (
            serde_json::json!({ "user": null, "botActor": bot, "externalUser": external }),
            "Author:   pat (external)",
        ),
        (serde_json::json!({ "user": null }), "Author:   unknown"),
    ] {
        let (server, client) = setup_mock_server().await;
        Mock::given(method("POST"))
            .and(path("/graphql"))
            .and(body_string_contains("botActor"))
            .and(body_string_contains("externalUser"))
            .respond_with(ResponseTemplate::new(200).set_body_json(comments_list_with(fields)))
            .mount(&server)
            .await;

        let conn = client
            .list_comments(50, None, false, "createdAt", None)
            .await
            .unwrap();
        let rendered = conn.nodes[0].pretty();
        assert!(rendered.contains(expected), "{rendered}");
    }
}

#[tokio::test]
async fn test_comments_list_stays_within_complexity_limit() {
    // Linear rejects more threads or inline replies per request than this, so a
    // larger --limit has to be split into pages.
    for (limit, pages) in [("50", 1), ("120", 3), ("250", 5)] {
        let (server, client) = setup_mock_server().await;
        let full_page = |request: &wiremock::Request| {
            let body: serde_json::Value = request.body_json().unwrap();
            let first = body["variables"]["first"].as_u64().unwrap();
            assert!(first <= 50, "requested {first} threads at once");
            assert!(
                body["query"]
                    .as_str()
                    .unwrap()
                    .contains("children(first: 10)")
            );
            let mut response = comments_list_with(serde_json::json!({}));
            let node = response["data"]["comments"]["nodes"][0].clone();
            response["data"]["comments"]["nodes"] = vec![node; first as usize].into();
            response["data"]["comments"]["pageInfo"]["hasNextPage"] = true.into();
            ResponseTemplate::new(200).set_body_json(response)
        };
        Mock::given(method("POST"))
            .respond_with(full_page)
            .expect(pages)
            .mount(&server)
            .await;

        let cli = Cli::parse_from(["linear-mg", "comments", "list", "--limit", limit]);
        let Commands::Comments(cmd) = cli.command else {
            panic!("expected comments command");
        };
        cmd.run(&client, &OutputFormat::Json).await.unwrap();
        server.verify().await;
    }
}
