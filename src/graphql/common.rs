use serde::{Deserialize, Serialize};

#[derive(Deserialize, Debug, Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct PageInfo {
    pub has_next_page: bool,
    pub has_previous_page: bool,
    pub end_cursor: Option<String>,
    pub start_cursor: Option<String>,
}

#[derive(Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Connection<T> {
    pub nodes: Vec<T>,
    pub page_info: PageInfo,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ListResponse<T: Serialize> {
    pub nodes: Vec<T>,
    pub page_info: PageInfoResponse,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PageInfoResponse {
    pub has_next_page: bool,
    pub end_cursor: Option<String>,
}

impl From<&PageInfo> for PageInfoResponse {
    fn from(pi: &PageInfo) -> Self {
        Self {
            has_next_page: pi.has_next_page,
            end_cursor: pi.end_cursor.clone(),
        }
    }
}

#[derive(Serialize)]
pub struct MutationResponse<T: Serialize> {
    pub success: bool,
    pub data: Option<T>,
}

/// A non-user actor (integration, import, automation) behind a change. `id` and
/// `name` are null for some actor types, so `actor_type` is the only certain field.
#[derive(Deserialize, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BotActor {
    pub id: Option<String>,
    pub name: Option<String>,
    #[serde(rename = "type")]
    pub actor_type: String,
    pub sub_type: Option<String>,
    /// The outside user the bot acted for, when known.
    pub user_display_name: Option<String>,
}

impl BotActor {
    /// Best human-readable name, e.g. "GitHub (bot)".
    pub fn label(&self) -> String {
        let name = self
            .user_display_name
            .as_deref()
            .or(self.name.as_deref())
            .unwrap_or(&self.actor_type);
        format!("{name} (bot)")
    }
}

/// Someone outside the workspace who acts through an integration such as Slack.
#[derive(Deserialize, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExternalUser {
    pub id: String,
    pub name: String,
    pub display_name: String,
    pub email: Option<String>,
}

pub const BOT_ACTOR_FIELDS: &str = "botActor { id name type subType userDisplayName }";
