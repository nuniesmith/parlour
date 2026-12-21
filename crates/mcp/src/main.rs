//! `parlour-mcp profile` or `parlour-mcp admin`: an MCP server on stdio.
//! See docs/MCP.md. Configuration comes only from the environment so the
//! credential never appears in a command line or a tool argument.

use parlour_mcp::{parse_fixtures, Context, Server, Session, Trials};
use serde_json::{json, Value};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::sync::mpsc;

#[tokio::main(flavor = "current_thread")]
async fn main() {
    let (context, variable) = match std::env::args().nth(1).as_deref() {
        Some("profile") => (Context::Profile, "PARLOUR_MCP_TOKEN"),
        Some("admin") => (Context::Admin, "PARLOUR_MCP_SESSION"),
        _ => exit("Usage: parlour-mcp profile|admin"),
    };
    let target = std::env::var("PARLOUR_MCP_URL").unwrap_or_else(|_| exit("Set PARLOUR_MCP_URL."));
    let credential = std::env::var(variable).unwrap_or_else(|_| exit(&format!("Set {variable}.")));
    let fixtures = |name: &str| {
        parse_fixtures(&std::env::var(name).unwrap_or_default())
            .unwrap_or_else(|e| exit(&format!("{name}: {e}")))
    };
    let trials = Trials {
        profile: std::env::var("PARLOUR_MCP_PROFILE")
            .ok()
            .map(|p| p.trim().to_owned())
            .filter(|p| !p.is_empty()),
        items: fixtures("PARLOUR_MCP_ITEMS"),
        libraries: fixtures("PARLOUR_MCP_LIBRARIES"),
    };
    let server = Server::new(context, &target, &credential)
        .unwrap_or_else(|e| exit(&e))
        .with_trials(trials);

    let (out, mut outgoing) = mpsc::unbounded_channel::<Value>();
    let (to_session, incoming) = mpsc::unbounded_channel();
    let parse_error = out.clone();
    tokio::spawn(async move {
        let mut lines = BufReader::new(tokio::io::stdin()).lines();
        while let Ok(Some(line)) = lines.next_line().await {
            if line.trim().is_empty() {
                continue;
            }
            match serde_json::from_str::<Value>(&line) {
                Ok(msg) => {
                    let _ = to_session.send(msg);
                }
                Err(_) => {
                    let _ = parse_error.send(json!({"jsonrpc": "2.0", "id": null,
                        "error": {"code": -32700, "message": "Parse error"}}));
                }
            }
        }
        // Dropping both senders ends the session once its calls finish.
    });
    let writer = tokio::spawn(async move {
        let mut stdout = tokio::io::stdout();
        while let Some(msg) = outgoing.recv().await {
            let mut text = msg.to_string();
            text.push('\n');
            if stdout.write_all(text.as_bytes()).await.is_err() || stdout.flush().await.is_err() {
                break;
            }
        }
    });
    Session::new(server, out).run(incoming).await;
    let _ = writer.await;
}

fn exit(message: &str) -> ! {
    eprintln!("{message}");
    std::process::exit(2)
}
