//! The MCP (Model Context Protocol) binding of the read path: a stateless streamable-HTTP
//! endpoint at `POST /mcp`. It exists only with the cargo feature `debug-mcp`, and only the lab
//! builds with that feature. A tool binds one plain value that the process holds already, and it
//! changes nothing.

use axum::{
    Json, Router,
    extract::State,
    http::{HeaderMap, StatusCode, header::ORIGIN},
    response::{IntoResponse, Response},
    routing::post,
};
use serde_json::{Value, json};
use std::{future::Future, pin::Pin, sync::Arc};

/// The one revision of the protocol that this binding implements. It is the answer to every
/// client, whatever revision the client asks for; the client decides whether it can speak it.
const PROTOCOL_VERSION: &str = "2025-06-18";

/// `scripts/check-release-features.sh` searches the binaries for this text.
const MARKER: &str = "LAB_DEBUG_MCP_ENABLED";

pub type ToolResult = Result<Value, String>;
type ToolFuture = Pin<Box<dyn Future<Output = ToolResult> + Send>>;
type Handler = Box<dyn Fn(Value) -> ToolFuture + Send + Sync>;

pub struct Tool {
    name: &'static str,
    description: &'static str,
    input_schema: Value,
    handler: Handler,
}

impl Tool {
    /// The name is the question the tool answers. The handler receives the arguments and returns
    /// the answer as JSON, or the reason why there is none.
    pub fn new<F, Fut>(
        name: &'static str,
        description: &'static str,
        input_schema: Value,
        handler: F,
    ) -> Self
    where
        F: Fn(Value) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = ToolResult> + Send + 'static,
    {
        Self {
            name,
            description,
            input_schema,
            handler: Box::new(move |arguments| Box::pin(handler(arguments))),
        }
    }
}

/// The input schema of a tool that takes no argument.
pub fn no_arguments() -> Value {
    json!({ "type": "object", "properties": {}, "additionalProperties": false })
}

pub struct McpServer {
    name: String,
    tools: Vec<Tool>,
}

impl McpServer {
    pub fn new(name: impl Into<String>) -> Self {
        std::hint::black_box(MARKER);
        tracing::info!(marker = MARKER, "debug MCP binding enabled");
        Self {
            name: name.into(),
            tools: Vec::new(),
        }
    }

    pub fn with_tool(mut self, tool: Tool) -> Self {
        self.tools.push(tool);
        self
    }

    pub fn router(self) -> Router {
        Router::new()
            .route("/mcp", post(handle))
            .with_state(Arc::new(self))
    }

    /// The response to one JSON-RPC message, or none for a notification.
    async fn respond(&self, request: Value) -> Option<Value> {
        let id = request.get("id")?.clone();
        let method = request
            .get("method")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let params = request.get("params").cloned().unwrap_or(Value::Null);

        let outcome = match method {
            "initialize" => Ok(json!({
                "protocolVersion": PROTOCOL_VERSION,
                "capabilities": { "tools": {} },
                "serverInfo": { "name": self.name, "version": env!("CARGO_PKG_VERSION") },
            })),
            "ping" => Ok(json!({})),
            "tools/list" => Ok(json!({
                "tools": self.tools.iter().map(|tool| json!({
                    "name": tool.name,
                    "description": tool.description,
                    "inputSchema": tool.input_schema,
                })).collect::<Vec<_>>(),
            })),
            "tools/call" => {
                let name = params
                    .get("name")
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                let arguments = params
                    .get("arguments")
                    .cloned()
                    .unwrap_or_else(|| json!({}));
                match self.tools.iter().find(|tool| tool.name == name) {
                    Some(tool) => {
                        let (text, is_error) = match (tool.handler)(arguments).await {
                            Ok(answer) => (answer.to_string(), false),
                            Err(reason) => (reason, true),
                        };
                        Ok(json!({
                            "content": [{ "type": "text", "text": text }],
                            "isError": is_error,
                        }))
                    }
                    None => Err((-32602, format!("unknown tool: {name}"))),
                }
            }
            _ => Err((-32601, format!("method not found: {method}"))),
        };

        Some(match outcome {
            Ok(result) => json!({ "jsonrpc": "2.0", "id": id, "result": result }),
            Err((code, message)) => json!({
                "jsonrpc": "2.0",
                "id": id,
                "error": { "code": code, "message": message },
            }),
        })
    }
}

/// A browser sends `Origin`. A page of another site must not read the lab through the browser
/// of the person who runs it.
fn local_origin(origin: &str) -> bool {
    let host = origin.split_once("://").map_or(origin, |(_, rest)| rest);
    let host = match host.rsplit_once(':') {
        Some((host, port)) if !port.is_empty() && port.bytes().all(|b| b.is_ascii_digit()) => host,
        _ => host,
    };
    matches!(host, "localhost" | "127.0.0.1" | "[::1]")
}

async fn handle(
    State(server): State<Arc<McpServer>>,
    headers: HeaderMap,
    body: String,
) -> Response {
    if let Some(origin) = headers.get(ORIGIN)
        && !origin.to_str().is_ok_and(local_origin)
    {
        return StatusCode::FORBIDDEN.into_response();
    }

    let refusal = |code: i32, message: &str| {
        Json(json!({
            "jsonrpc": "2.0",
            "id": null,
            "error": { "code": code, "message": message },
        }))
        .into_response()
    };
    let Ok(request) = serde_json::from_str::<Value>(&body) else {
        return refusal(-32700, "parse error");
    };
    // This revision of the protocol has no batch: a message is one object.
    if !request.is_object() {
        return refusal(-32600, "a message is one JSON object");
    }

    match server.respond(request).await {
        Some(response) => Json(response).into_response(),
        None => StatusCode::ACCEPTED.into_response(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn server() -> McpServer {
        McpServer::new("test").with_tool(Tool::new(
            "what_were_the_arguments",
            "Returns its arguments.",
            json!({ "type": "object" }),
            |arguments| async move {
                if arguments.get("fail").is_some() {
                    Err("asked to fail".to_string())
                } else {
                    Ok(arguments)
                }
            },
        ))
    }

    async fn call(arguments: Value) -> Value {
        server()
            .respond(json!({
                "jsonrpc": "2.0",
                "id": 3,
                "method": "tools/call",
                "params": { "name": "what_were_the_arguments", "arguments": arguments },
            }))
            .await
            .unwrap()
    }

    #[tokio::test]
    async fn initialize_answers_with_its_one_version_whatever_is_asked() {
        for asked in ["2025-06-18", "2025-03-26", "1999-01-01"] {
            let response = server()
                .respond(json!({
                    "jsonrpc": "2.0",
                    "id": 1,
                    "method": "initialize",
                    "params": { "protocolVersion": asked },
                }))
                .await
                .unwrap();
            assert_eq!(response["result"]["protocolVersion"], PROTOCOL_VERSION);
            assert!(response["result"]["capabilities"]["tools"].is_object());
        }
    }

    #[tokio::test]
    async fn a_batch_is_refused_and_a_body_that_is_no_json_is_a_parse_error() {
        let post = |body: &'static str| async move {
            let response = handle(
                State(Arc::new(server())),
                HeaderMap::new(),
                body.to_string(),
            )
            .await;
            assert_eq!(response.status(), StatusCode::OK);
            let bytes = axum::body::to_bytes(response.into_body(), 4096)
                .await
                .unwrap();
            serde_json::from_slice::<Value>(&bytes).unwrap()
        };
        let batch = post(r#"[{"jsonrpc":"2.0","id":1,"method":"ping"}]"#).await;
        assert_eq!(batch["error"]["code"], -32600);
        let garbage = post("not json").await;
        assert_eq!(garbage["error"]["code"], -32700);
    }

    #[tokio::test]
    async fn a_tool_is_listed_and_called() {
        let response = server()
            .respond(json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/list" }))
            .await
            .unwrap();
        assert_eq!(
            response["result"]["tools"][0]["name"],
            "what_were_the_arguments"
        );

        let response = call(json!({ "x": 1 })).await;
        assert_eq!(response["result"]["isError"], false);
        assert_eq!(response["result"]["content"][0]["text"], "{\"x\":1}");
    }

    #[tokio::test]
    async fn a_tool_that_has_no_answer_reports_an_error_in_its_result() {
        let response = call(json!({ "fail": true })).await;
        assert_eq!(response["result"]["isError"], true);
        assert_eq!(response["result"]["content"][0]["text"], "asked to fail");
    }

    #[tokio::test]
    async fn an_unknown_tool_and_an_unknown_method_are_errors() {
        let response = server()
            .respond(json!({
                "jsonrpc": "2.0",
                "id": 4,
                "method": "tools/call",
                "params": { "name": "nope" },
            }))
            .await
            .unwrap();
        assert_eq!(response["error"]["code"], -32602);

        let response = server()
            .respond(json!({ "jsonrpc": "2.0", "id": 5, "method": "nope" }))
            .await
            .unwrap();
        assert_eq!(response["error"]["code"], -32601);
    }

    #[tokio::test]
    async fn a_notification_gets_no_response() {
        let response = server()
            .respond(json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }))
            .await;
        assert!(response.is_none());
    }

    #[test]
    fn only_a_local_origin_passes() {
        assert!(local_origin("http://localhost:6274"));
        assert!(local_origin("http://127.0.0.1"));
        assert!(local_origin("http://[::1]:3000"));
        assert!(!local_origin("https://example.com"));
        assert!(!local_origin("http://localhost.example.com:80"));
        assert!(!local_origin("null"));
    }
}
