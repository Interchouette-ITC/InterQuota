//! MCP protocol and HTTP auth smoke tests.

use std::net::SocketAddr;

use interquota_mcp::{InterQuotaMcp, validate_http_bind};

#[test]
fn server_info_enables_tools_and_resources() {
    let server = InterQuotaMcp::default();
    let info = rmcp::ServerHandler::get_info(&server);
    assert!(info.capabilities.tools.is_some());
    assert!(info.capabilities.resources.is_some());
}

#[test]
fn list_providers_tool_returns_structured_envelope() {
    let result = interquota_mcp::tools_list_providers_for_test();
    let value = result.structured_content.expect("structured content");
    assert_eq!(value["schemaVersion"], "interquota.v1");
    assert_eq!(value["command"], "list_providers");
    assert_eq!(value["meta"]["runtime"], "mcp");
    assert!(value["data"]["providers"].is_array());
}

#[test]
fn http_bind_rejects_non_loopback() {
    // SAFETY: test process owns this environment variable for the assertion.
    unsafe {
        std::env::remove_var(interquota_mcp::ALLOW_NON_LOOPBACK_ENV);
    }
    let loopback: SocketAddr = "127.0.0.1:8787".parse().unwrap();
    let open: SocketAddr = "0.0.0.0:8787".parse().unwrap();
    assert!(validate_http_bind(loopback).is_ok());
    assert!(validate_http_bind(open).is_err());
}
