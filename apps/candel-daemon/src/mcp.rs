// Candel (https://candel.app) — Copyright (C) 2026 MahanYTT
// Licensed under GNU AGPL-3.0-or-later. See LICENSE and NOTICE.

//! Built-in Model Context Protocol (MCP) JSON-RPC 2.0 server for external AI agents.

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

#[derive(Debug, Deserialize)]
pub struct McpRequest {
    #[allow(dead_code)]
    pub jsonrpc: Option<String>,
    pub id: Option<Value>,
    pub method: String,
    #[serde(default)]
    pub params: Value,
}

#[derive(Debug, Serialize)]
pub struct McpResponse {
    pub jsonrpc: &'static str,
    pub id: Value,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub result: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<Value>,
}

impl McpResponse {
    pub fn ok(id: Value, result: Value) -> Self {
        Self {
            jsonrpc: "2.0",
            id,
            result: Some(result),
            error: None,
        }
    }

    pub fn err(id: Value, code: i64, message: impl Into<String>) -> Self {
        Self {
            jsonrpc: "2.0",
            id,
            result: None,
            error: Some(json!({
                "code": code,
                "message": message.into(),
            })),
        }
    }
}

pub fn server_capabilities() -> Value {
    json!({
        "protocolVersion": "2024-11-05",
        "capabilities": {
            "tools": {}
        },
        "serverInfo": {
            "name": "candel-mcp",
            "version": env!("CARGO_PKG_VERSION")
        }
    })
}

pub fn tool_definitions() -> Value {
    json!({
        "tools": [
            {
                "name": "candel_get_command_schema",
                "description": "Returns the JSON schema for all Human-AI ChartCommand drawing and indicator operations.",
                "inputSchema": {
                    "type": "object",
                    "properties": {}
                }
            },
            {
                "name": "candel_council_convene",
                "description": "Returns four deterministic rule-based views of provider candles. This tool does not call AI models or execute trades.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "exchange": { "type": "string" },
                        "ticker": { "type": "string" },
                        "tf": { "type": "string", "default": "15m" },
                        "prompt": { "type": "string" }
                    },
                    "required": ["exchange","ticker","prompt"]
                }
            },
            {
                "name": "candel_strategy_lab",
                "description": "Runs Candel Strategy Lab with 70/30 walk-forward validation to compare candidate strategies on historical bars. This is a simulation, not evidence of future returns or absence of overfitting.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "exchange": { "type": "string" },
                        "ticker": { "type": "string" },
                        "tf": { "type": "string", "default": "15m" },
                        "limit": { "type": "integer", "default": 300, "minimum": 60, "maximum": 1500 }
                    },
                    "required":["exchange","ticker"]
                }
            },
            {
                "name": "candel_run_backtest",
                "description": "Compiles and executes a Candel Script strategy with historical simulated fills and a Monte Carlo report; no trades are submitted.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "exchange": { "type": "string" },
                        "ticker": { "type": "string" },
                        "tf": { "type": "string", "default": "15m" },
                        "source": { "type": "string" }
                    },
                    "required": ["exchange","ticker","source"]
                }
            }
        ]
    })
}
