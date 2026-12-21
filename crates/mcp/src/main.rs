//! `parlour-mcp profile` or `parlour-mcp admin`: an MCP server on stdio.
//! See docs/MCP.md. Configuration comes only from the environment so the
//! credential never appears in a command line or a tool argument.

use parlour_mcp::{Context, Server};
use serde_json::{json, Value};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

#[tokio::main(flavor = "current_thread")]
async fn main() {
    let (context, variable) = match std::env::args().nth(1).as_deref() {
        Some("profile") => (Context::Profile, "PARLOUR_MCP_TOKEN"),
        Some("admin") => (Context::Admin, "PARLOUR_MCP_SESSION"),
        _ => exit("Usage: parlour-mcp profile|admin"),
    };
    let target = std::env::var("PARLOUR_MCP_URL").unwrap_or_else(|_| exit("Set PARLOUR_MCP_URL."));
    let credential = std::env::var(variable).unwrap_or_else(|_| exit(&format!("Set {variable}.")));
    let server = Server::new(context, &target, &credential).unwrap_or_else(|e| exit(&e));

    let mut lines = BufReader::new(tokio::io::stdin()).lines();
    let mut out = tokio::io::stdout();
    while let Ok(Some(line)) = lines.next_line().await {
        if line.trim().is_empty() {
            continue;
        }
        let reply = match serde_json::from_str::<Value>(&line) {
            Ok(msg) => server.handle(msg).await,
            Err(_) => Some(json!({"jsonrpc": "2.0", "id": null,
                "error": {"code": -32700, "message": "Parse error"}})),
        };
        if let Some(reply) = reply {
            let mut text = reply.to_string();
            text.push('\n');
            if out.write_all(text.as_bytes()).await.is_err() || out.flush().await.is_err() {
                break;
            }
        }
    }
}

fn exit(message: &str) -> ! {
    eprintln!("{message}");
    std::process::exit(2)
}
