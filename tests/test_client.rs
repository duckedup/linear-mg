mod common;

use common::{graphql_error_response, graphql_response, setup_mock_server};
use linear_mg::client::LinearClient;
use linear_mg::client::paginator::{PaginationParams, paginate};
use linear_mg::error::CliError;
use linear_mg::graphql::common::Connection;
use serde_json::{Value, json};
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, Request, Respond, ResponseTemplate};

async fn mount_error(server: &MockServer, body: String) {
    Mock::given(method("POST"))
        .and(path("/graphql"))
        .respond_with(ResponseTemplate::new(200).set_body_string(body))
        .mount(server)
        .await;
}

#[tokio::test]
async fn test_missing_entity_is_not_found() {
    let (server, client) = setup_mock_server().await;
    mount_error(&server, graphql_error_response("Entity not found: Issue")).await;

    let err = client.get_issue("ENG-999").await.unwrap_err();
    assert!(matches!(&err, CliError::NotFound(e) if e == "Issue"));
    assert_eq!(err.exit_code(), 4);
    assert_eq!(err.to_json()["error"]["type"], "not_found");
    assert_eq!(err.to_json()["error"]["message"], "Not found: Issue");
}

#[tokio::test]
async fn test_other_graphql_errors_are_unchanged() {
    let (server, client) = setup_mock_server().await;
    mount_error(&server, graphql_error_response("Something broke")).await;

    let err = client.get_issue("ENG-1").await.unwrap_err();
    assert_eq!(err.exit_code(), 6);
    assert_eq!(err.to_json()["error"]["type"], "graphql_error");
}

#[test]
fn test_mixed_errors_are_not_reported_as_not_found() {
    // A second, unrelated failure must not be hidden behind "not found".
    let err = CliError::from_graphql_messages(vec![
        "Entity not found: Issue".into(),
        "Something broke".into(),
    ]);
    assert!(matches!(err, CliError::GraphQlErrors(m) if m.len() == 2));
}

/// Serves `total` numbered items, honouring `first` and `after` like Linear: the
/// cursor of a page is the position after its last item.
struct NumberedItems {
    total: u64,
}

impl Respond for NumberedItems {
    fn respond(&self, request: &Request) -> ResponseTemplate {
        let body: Value = request.body_json().unwrap();
        let first = body["variables"]["first"].as_u64().unwrap();
        let start: u64 = body["variables"]["after"]
            .as_str()
            .map_or(0, |c| c.parse().unwrap());
        let end = (start + first).min(self.total);
        ResponseTemplate::new(200).set_body_string(graphql_response(json!({
            "nodes": (start..end).collect::<Vec<_>>(),
            "pageInfo": {
                "hasNextPage": end < self.total,
                "hasPreviousPage": start > 0,
                "endCursor": end.to_string(),
                "startCursor": start.to_string(),
            }
        })))
    }
}

/// Paginate over 1000 numbered items; returns the items, end cursor and the
/// page sizes requested.
async fn run_pagination(params: PaginationParams) -> (Vec<u64>, Option<String>, Vec<u64>) {
    let (server, client) = setup_mock_server().await;
    Mock::given(method("POST"))
        .and(path("/graphql"))
        .respond_with(NumberedItems { total: 1000 })
        .mount(&server)
        .await;

    let result = paginate(&client, &params, |c: &LinearClient, first, after| {
        Box::pin(async move {
            c.query::<Connection<u64>>("items", Some(json!({ "first": first, "after": after })))
                .await
        })
    })
    .await
    .unwrap();

    let sizes = server
        .received_requests()
        .await
        .unwrap()
        .iter()
        .map(|r| {
            r.body_json::<Value>().unwrap()["variables"]["first"]
                .as_u64()
                .unwrap()
        })
        .collect();
    (result.nodes, result.page_info.end_cursor, sizes)
}

#[tokio::test]
async fn test_limit_above_page_size_returns_resumable_cursor() {
    let (first, cursor, sizes) = run_pagination(PaginationParams {
        limit: Some(300),
        after: None,
        all: false,
        page_size: 250,
    })
    .await;
    assert_eq!(first, (0..300).collect::<Vec<_>>());
    assert_eq!(sizes, vec![250, 50]);

    // Resuming from the returned cursor continues at the very next item.
    let (next, _, _) = run_pagination(PaginationParams {
        limit: Some(5),
        after: cursor,
        all: false,
        page_size: 5,
    })
    .await;
    assert_eq!(next, vec![300, 301, 302, 303, 304]);
}

#[tokio::test]
async fn test_all_fetches_every_item_in_full_pages() {
    let (items, _, sizes) = run_pagination(PaginationParams {
        limit: Some(50),
        after: None,
        all: true,
        page_size: 250,
    })
    .await;
    assert_eq!(items, (0..1000).collect::<Vec<_>>());
    assert_eq!(sizes, vec![250; 4]);
}
