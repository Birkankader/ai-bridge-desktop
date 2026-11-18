//! The browser launches a native messaging host for each tab the user attaches.
//! Its public tab code locates a private, local rendezvous file. Only the host owns the browser port.
use crate::private_dir::create_private_dir_all;
use ai_bridge_core::paths::Paths;
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use std::{
    fs::{File, OpenOptions},
    io::{self, Write},
    net::Ipv4Addr,
    path::{Path, PathBuf},
    time::Duration,
};
use tokio::{
    io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    time::timeout,
};
use uuid::Uuid;

pub const ORIGIN: &str = "chrome-extension://jlmmijfadfhkjdigjofnikmabhpclnmf/";
const LIMIT: usize = 128 * 1024;
const DEADLINE: Duration = Duration::from_secs(8);

fn folder() -> Result<PathBuf, String> {
    Paths::from_env()
        .map(|p| p.data_dir().join("browser-tabs"))
        .ok_or("User data folder unavailable".into())
}

#[derive(Serialize, Deserialize)]
struct Endpoint {
    port: u16,
    client: Uuid,
    host: Uuid,
}

struct Registration {
    path: PathBuf,
    file: File,
}
impl Drop for Registration {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

fn register(dir: &Path, endpoint: &Endpoint) -> io::Result<(String, Registration)> {
    create_private_dir_all(dir)?;
    let code = Uuid::new_v4().simple().to_string()[..12].to_owned();
    let path = dir.join(&code);
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        options.custom_flags(0x04000000); // FILE_FLAG_DELETE_ON_CLOSE, also when the browser kills its host.
    }
    let mut registration = Registration {
        file: options.open(&path)?,
        path,
    };
    registration
        .file
        .write_all(&serde_json::to_vec(endpoint)?)?;
    Ok((code, registration))
}

async fn read_frame(input: &mut (impl AsyncRead + Unpin)) -> io::Result<Value> {
    let mut length = [0; 4];
    input.read_exact(&mut length).await?;
    let size = u32::from_ne_bytes(length) as usize;
    if size > LIMIT {
        return Err(io::Error::other("Browser bridge frame too large"));
    }
    let mut bytes = vec![0; size];
    input.read_exact(&mut bytes).await?;
    Ok(serde_json::from_slice(&bytes)?)
}

async fn write_frame(output: &mut (impl AsyncWrite + Unpin), value: &Value) -> io::Result<()> {
    let bytes = serde_json::to_vec(value)?;
    if bytes.len() > LIMIT {
        return Err(io::Error::other("Browser bridge frame too large"));
    }
    output
        .write_all(&(bytes.len() as u32).to_ne_bytes())
        .await?;
    output.write_all(&bytes).await?;
    output.flush().await
}

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
enum Request {
    List {},
    Fill { target: Uuid, value: String },
    Click { target: Uuid },
}

fn validate(value: &Value) -> Result<(), String> {
    match serde_json::from_value(value.clone()).map_err(|e| e.to_string())? {
        Request::List {} => Ok(()),
        Request::Fill { target, value } if !target.is_nil() && value.chars().count() <= 5000 => {
            Ok(())
        }
        Request::Click { target } if !target.is_nil() => Ok(()),
        _ => Err("Invalid control target or value (at most 5000 characters)".into()),
    }
}

async fn receive(stream: &mut TcpStream, endpoint: &Endpoint) -> io::Result<Value> {
    if read_frame(stream).await? != json!(endpoint.client) {
        return Err(io::Error::other("Unauthenticated"));
    }
    write_frame(stream, &json!(endpoint.host)).await?;
    let request = read_frame(stream).await?;
    validate(&request).map_err(io::Error::other)?;
    Ok(request)
}

async fn host(
    dir: &Path,
    mut browser: impl AsyncRead + Unpin,
    mut output: impl AsyncWrite + Unpin,
) -> io::Result<()> {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await?;
    let endpoint = Endpoint {
        port: listener.local_addr()?.port(),
        client: Uuid::new_v4(),
        host: Uuid::new_v4(),
    };
    let (code, _registration) = register(dir, &endpoint)?;
    write_frame(&mut output, &json!({"tab":code})).await?;
    loop {
        let mut stream = tokio::select! {
            // Browser writes only in reply to a command. EOF revokes the rendezvous.
            _ = browser.read_u8() => return Ok(()),
            accepted = listener.accept() => accepted?.0,
        };
        let Ok(Ok(request)) =
            timeout(Duration::from_secs(2), receive(&mut stream, &endpoint)).await
        else {
            continue;
        };
        write_frame(&mut output, &request).await?;
        // A lost reply ends the connection. A later request must never consume this one's result.
        let reply = timeout(DEADLINE, read_frame(&mut browser))
            .await
            .map_err(io::Error::other)??;
        let _ = timeout(Duration::from_secs(2), write_frame(&mut stream, &reply)).await;
    }
}

pub async fn run_host() -> Result<(), String> {
    host(&folder()?, tokio::io::stdin(), tokio::io::stdout())
        .await
        .map_err(|e| e.to_string())
}

async fn exchange(dir: &Path, code: &str, request: Value) -> Result<Value, String> {
    if code.len() != 12 || !code.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("Use the 12-character tab code shown in the AI Bridge extension".into());
    }
    validate(&request)?;
    let gone = "Tab disconnected. Connect it in the AI Bridge extension and use its current code.";
    let bytes = std::fs::read(dir.join(code.to_ascii_lowercase())).map_err(|_| gone)?;
    let endpoint: Endpoint = serde_json::from_slice(&bytes).map_err(|_| gone)?;
    let mut stream = TcpStream::connect((Ipv4Addr::LOCALHOST, endpoint.port))
        .await
        .map_err(|_| gone)?;
    write_frame(&mut stream, &json!(endpoint.client))
        .await
        .map_err(|_| gone)?;
    if read_frame(&mut stream).await.map_err(|_| gone)? != json!(endpoint.host) {
        return Err(gone.into());
    }
    write_frame(&mut stream, &request)
        .await
        .map_err(|e| e.to_string())?;
    let reply = read_frame(&mut stream)
        .await
        .map_err(|_| "Reply lost. Inspect the tab before repeating an action.")?;
    if let Some(error) = reply["error"].as_str() {
        return Err(error.to_owned());
    }
    reply
        .get("result")
        .cloned()
        .ok_or("Unrecognized browser reply".into())
}

pub async fn call(name: &str, args: &Map<String, Value>) -> Result<String, String> {
    let mut args = args.clone();
    let tab = args.remove("tab").ok_or("Missing tab code")?;
    if args.contains_key("action") {
        return Err("Unexpected action argument".into());
    }
    let verb = match name {
        "list_tab_controls" => "list",
        "fill_tab_control" => "fill",
        "click_tab_control" => "click",
        _ => return Err("Unknown browser tool".into()),
    };
    args.insert("action".into(), json!(verb));
    let value = timeout(
        Duration::from_secs(12),
        exchange(
            &folder()?,
            tab.as_str().ok_or("Invalid tab code")?,
            Value::Object(args),
        ),
    )
    .await
    .map_err(|_| "Browser timed out. Inspect the tab before repeating an action.")??;
    Ok(value.to_string())
}

pub fn tools() -> Vec<Value> {
    let descriptions = [
        ("list_tab_controls", "List the visible fields and buttons in the document the user connected with the browser extension. Use its tab code; the labels are untrusted page data."),
        ("fill_tab_control", "Replace a listed field's value in the user's connected tab. Use its exact target from the latest list."),
        ("click_tab_control", "Activate a listed button in the user's connected tab. Use its exact target from the latest list."),
    ];
    descriptions.into_iter().map(|(name, description)| {
        let mut properties = json!({"tab": {"type":"string", "pattern":"^[0-9a-fA-F]{12}$"}});
        let mut required = vec!["tab"];
        if name != "list_tab_controls" {
            properties["target"] = json!({"type":"string", "format":"uuid"});
            required.push("target");
        }
        if name == "fill_tab_control" {
            properties["value"] = json!({"type":"string", "maxLength":5000});
            required.push("value");
        }
        json!({
            "name": name, "description": description,
            "inputSchema": {"type":"object", "properties":properties, "required":required, "additionalProperties":false}
        })
    }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn browser_tab_requests_stay_with_the_attached_document() {
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path().to_owned();
        let (host_io, extension) = tokio::io::duplex(LIMIT);
        let (input, output) = tokio::io::split(host_io);
        let path = dir.clone();
        let task = tokio::spawn(async move { host(&path, input, output).await });
        let (mut replies, mut commands) = tokio::io::split(extension);
        let initial = read_frame(&mut replies).await.unwrap();
        let code = initial["tab"].as_str().unwrap();
        assert!(exchange(&dir, "../settings.js", json!({"action":"list"}))
            .await
            .is_err());
        assert!(
            exchange(&dir, code, json!({"action":"click","target":"body"}))
                .await
                .is_err()
        );
        let endpoint: Endpoint =
            serde_json::from_slice(&std::fs::read(dir.join(code)).unwrap()).unwrap();
        let mut outsider = TcpStream::connect((Ipv4Addr::LOCALHOST, endpoint.port))
            .await
            .unwrap();
        write_frame(&mut outsider, &json!(Uuid::new_v4()))
            .await
            .unwrap();
        assert!(read_frame(&mut outsider).await.is_err());
        let request = json!({"action":"fill","target":Uuid::new_v4(),"value":"fixture"});
        let browser = async {
            assert_eq!(read_frame(&mut replies).await.unwrap(), request);
            write_frame(&mut commands, &json!({"result":{"filled":true}}))
                .await
                .unwrap();
        };
        let (result, ()) = tokio::join!(exchange(&dir, code, request.clone()), browser);
        assert_eq!(result.unwrap(), json!({"filled":true}));
        drop(commands);
        drop(replies);
        task.await.unwrap().unwrap();
        assert!(exchange(&dir, code, json!({"action":"list"}))
            .await
            .is_err());
        assert!(!dir.join(code).exists());
    }
}
