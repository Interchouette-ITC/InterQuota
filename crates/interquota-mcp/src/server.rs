//! MCP server handler wiring tools and resources.

use rmcp::{
    ErrorData, RoleServer, ServerHandler,
    handler::server::{router::tool::ToolRouter, wrapper::Parameters},
    model::{
        ListResourcesResult, PaginatedRequestParams, ReadResourceRequestParams,
        ReadResourceResponse, ReadResourceResult, ServerCapabilities, ServerConfig,
    },
    schemars::{self, JsonSchema},
    service::RequestContext,
    tool, tool_handler, tool_router,
};
use serde::Deserialize;

use crate::resources;
use crate::tools;

/// `InterQuota` MCP server.
///
/// Exposes tools (`list_providers`, `list_accounts`, `get_usage`, `get_resets`,
/// `get_history`, `usage_status`) and resources (`interquota://providers`,
/// `interquota://status/{provider}`). Mutations stay on the CLI.
#[derive(Clone)]
pub struct InterQuotaMcp {
    /// Router retained so `#[tool_handler]` can dispatch tool calls.
    tool_router: ToolRouter<Self>,
}

impl Default for InterQuotaMcp {
    fn default() -> Self {
        Self {
            tool_router: Self::tool_router(),
        }
    }
}

#[derive(Debug, Default, Deserialize, JsonSchema)]
struct ProviderFilter {
    /// Optional provider slug.
    provider: Option<String>,
}

#[derive(Debug, Default, Deserialize, JsonSchema)]
struct AccountFilter {
    /// Optional provider slug.
    provider: Option<String>,
    /// Optional account id.
    account: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
struct HistoryInput {
    /// Provider slug.
    provider: String,
    /// Account id.
    account: String,
    /// Maximum readings (1–200).
    #[serde(default = "default_history_limit")]
    limit: u32,
}

const fn default_history_limit() -> u32 {
    20
}

#[tool_router]
#[allow(clippy::unused_async)]
impl InterQuotaMcp {
    #[tool(
        name = "list_providers",
        description = "List InterQuota providers and whether they support local import or Connect."
    )]
    async fn list_providers_tool(&self) -> Result<rmcp::model::CallToolResult, ErrorData> {
        Ok(tools::list_providers())
    }

    #[tool(
        name = "list_accounts",
        description = "List saved InterQuota accounts. Optionally filter by provider slug."
    )]
    async fn list_accounts_tool(
        &self,
        Parameters(input): Parameters<ProviderFilter>,
    ) -> Result<rmcp::model::CallToolResult, ErrorData> {
        Ok(tools::list_accounts(input.provider.as_deref()))
    }

    #[tool(
        name = "get_usage",
        description = "Get latest usage windows for saved accounts. Optionally filter by provider and account."
    )]
    async fn get_usage_tool(
        &self,
        Parameters(input): Parameters<AccountFilter>,
    ) -> Result<rmcp::model::CallToolResult, ErrorData> {
        Ok(tools::get_usage(
            input.provider.as_deref(),
            input.account.as_deref(),
        ))
    }

    #[tool(
        name = "get_resets",
        description = "Get reset times for saved usage windows. Optionally filter by provider and account."
    )]
    async fn get_resets_tool(
        &self,
        Parameters(input): Parameters<AccountFilter>,
    ) -> Result<rmcp::model::CallToolResult, ErrorData> {
        Ok(tools::get_resets(
            input.provider.as_deref(),
            input.account.as_deref(),
        ))
    }

    #[tool(
        name = "get_history",
        description = "Get bounded usage history for one provider account."
    )]
    async fn get_history_tool(
        &self,
        Parameters(input): Parameters<HistoryInput>,
    ) -> Result<rmcp::model::CallToolResult, ErrorData> {
        Ok(tools::get_history(
            &input.provider,
            &input.account,
            input.limit,
        ))
    }

    #[tool(
        name = "usage_status",
        description = "Compact agent-oriented usage health summary across accounts."
    )]
    async fn usage_status_tool(
        &self,
        Parameters(input): Parameters<ProviderFilter>,
    ) -> Result<rmcp::model::CallToolResult, ErrorData> {
        Ok(tools::usage_status(input.provider.as_deref()))
    }
}

#[tool_handler]
#[allow(clippy::unused_async, clippy::unused_async_trait_impl)]
impl ServerHandler for InterQuotaMcp {
    fn get_info(&self) -> ServerConfig {
        // Keep the router field live for the tool_handler macro wiring.
        let _ = &self.tool_router;
        ServerConfig::new(
            ServerCapabilities::builder()
                .enable_tools()
                .enable_resources()
                .build(),
        )
        .with_instructions(
            "Read InterQuota usage through list_providers, list_accounts, get_usage, get_resets, get_history, and usage_status. Resources: interquota://providers and interquota://status/{provider}. Mutations use the interquota CLI.",
        )
    }

    async fn list_resources(
        &self,
        _request: Option<PaginatedRequestParams>,
        _context: RequestContext<RoleServer>,
    ) -> Result<ListResourcesResult, ErrorData> {
        Ok(ListResourcesResult::with_all_items(resources::list()))
    }

    async fn read_resource(
        &self,
        request: ReadResourceRequestParams,
        _context: RequestContext<RoleServer>,
    ) -> Result<ReadResourceResponse, ErrorData> {
        let contents = resources::read(&request.uri)?;
        Ok(ReadResourceResponse::from(ReadResourceResult::new(
            contents,
        )))
    }
}
