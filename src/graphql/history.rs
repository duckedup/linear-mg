use serde::{Deserialize, Serialize};

use crate::client::LinearClient;
use crate::error::CliError;
use crate::graphql::common::{BOT_ACTOR_FIELDS, BotActor, Connection};
use crate::graphql::issues::{UserSlim, WorkflowStateSlim};

// -- Response types --

/// One entry in an issue's history. Linear groups changes made together, so a
/// single entry can carry both a status and an assignee change.
#[derive(Deserialize, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct IssueHistoryEntry {
    pub id: String,
    /// When the change was made.
    pub created_at: String,
    /// The user who made the change; null for automations and integrations.
    pub actor: Option<UserSlim>,
    /// The automation or integration that made the change, if any.
    pub bot_actor: Option<BotActor>,
    pub from_state: Option<WorkflowStateSlim>,
    pub to_state: Option<WorkflowStateSlim>,
    pub from_assignee: Option<UserSlim>,
    pub to_assignee: Option<UserSlim>,
}

impl IssueHistoryEntry {
    pub fn changes_state(&self) -> bool {
        self.from_state.is_some() || self.to_state.is_some()
    }

    /// True for unassignment too, where only `from_assignee` is set.
    pub fn changes_assignee(&self) -> bool {
        self.from_assignee.is_some() || self.to_assignee.is_some()
    }
}

/// The status and assignee changes of a single issue, ready for output.
#[derive(Serialize)]
pub struct IssueHistoryList {
    pub nodes: Vec<IssueHistoryEntry>,
}

// -- Queries --

#[derive(Deserialize)]
pub struct IssueHistoryQuery {
    pub issue: IssueHistoryNode,
}

#[derive(Deserialize)]
pub struct IssueHistoryNode {
    pub history: Connection<IssueHistoryEntry>,
}

impl LinearClient {
    /// Fetch one page of an issue's history, newest first. Entries for other
    /// kinds of change (title, labels, ...) are included with every from/to
    /// field null, since the API can't filter history by kind.
    pub async fn list_issue_history(
        &self,
        issue: &str,
        first: u32,
        after: Option<String>,
    ) -> Result<Connection<IssueHistoryEntry>, CliError> {
        let query = format!(
            "query($id: String!, $first: Int, $after: String) {{
                issue(id: $id) {{
                    history(first: $first, after: $after) {{
                        nodes {{
                            id createdAt
                            actor {{ id name displayName email }}
                            {BOT_ACTOR_FIELDS}
                            fromState {{ id name type color }}
                            toState {{ id name type color }}
                            fromAssignee {{ id name displayName email }}
                            toAssignee {{ id name displayName email }}
                        }}
                        pageInfo {{ hasNextPage hasPreviousPage endCursor startCursor }}
                    }}
                }}
            }}"
        );
        let vars = serde_json::json!({ "id": issue, "first": first, "after": after });
        let resp: IssueHistoryQuery = self.query(&query, Some(vars)).await?;
        Ok(resp.issue.history)
    }
}
