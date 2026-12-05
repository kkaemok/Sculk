//! Operator-configured HTTPS API profiles.
use reqwest::{
    header::{HeaderMap, HeaderName, HeaderValue},
    Client, Method, Url,
};
use sculk_script::{
    addon::{AddonContext, AddonError, Capability, Registry, Syntax},
    Type, Value,
};
use serde::Deserialize;
use std::{collections::BTreeMap, path::Path, sync::Arc, time::Duration};

const MAX_BODY: usize = 16_384;

#[derive(Clone, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct Settings {
    profiles: BTreeMap<String, Profile>,
    addons: BTreeMap<String, String>,
}
#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct Profile {
    origin: String,
    #[serde(default)]
    headers: BTreeMap<String, String>,
    bearer_key_env: Option<String>,
}
struct Endpoint {
    origin: Url,
    headers: HeaderMap,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Package {
    api: u16,
    method: String,
    path: String,
}

fn label(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 64
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
}

#[cfg(unix)]
fn package(base: &Path, name: &str) -> crate::Result<Package> {
    use rustix::fs::{open, openat, Mode, OFlags};
    use std::{fs::File, io::Read};
    let dir = open(
        base.join("addons"),
        OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
        Mode::empty(),
    )
    .map_err(|_| "HTTP addon directory unavailable")?;
    let file = File::from(
        openat(
            &dir,
            format!("{name}.toml"),
            OFlags::RDONLY | OFlags::NONBLOCK | OFlags::NOFOLLOW | OFlags::CLOEXEC,
            Mode::empty(),
        )
        .map_err(|_| "HTTP addon manifest unavailable")?,
    );
    if !file.metadata()?.is_file() {
        return Err("HTTP addon manifest must be a regular file".into());
    }
    let mut content = String::new();
    file.take(8193)
        .read_to_string(&mut content)
        .map_err(|_| "invalid HTTP addon manifest")?;
    if content.len() > 8192 {
        return Err("HTTP addon manifest exceeds 8 KiB".into());
    }
    toml::from_str(&content).map_err(|_| "invalid HTTP addon manifest".into())
}

#[cfg(not(unix))]
fn package(_base: &Path, _name: &str) -> crate::Result<Package> {
    Err("HTTP addon manifests require a Unix host".into())
}

fn origin(value: &str) -> crate::Result<Url> {
    let url = Url::parse(value).map_err(|_| "invalid HTTP profile origin")?;
    if url.scheme() != "https"
        || url.host_str().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.path() != "/"
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return Err("HTTP profiles require a bare HTTPS origin".into());
    }
    Ok(url)
}
fn target(origin: &Url, path: &str) -> Result<Url, AddonError> {
    if !path.starts_with('/')
        || path.starts_with("//")
        || path.contains('\\')
        || path.len() > 4096
        || path.chars().any(char::is_control)
    {
        return Err(AddonError::HttpRequest);
    }
    let url = origin.join(path).map_err(|_| AddonError::HttpRequest)?;
    if url.origin() != origin.origin()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.fragment().is_some()
    {
        return Err(AddonError::HttpRequest);
    }
    Ok(url)
}
fn endpoints(settings: &Settings) -> crate::Result<BTreeMap<String, Endpoint>> {
    if settings.profiles.len() > 16 {
        return Err("too many HTTP profiles".into());
    }
    let mut endpoints = BTreeMap::new();
    for (name, profile) in &settings.profiles {
        if !label(name) || profile.headers.len() > 16 {
            return Err("invalid HTTP profile".into());
        }
        let mut headers = HeaderMap::new();
        for (key, env) in &profile.headers {
            let header = HeaderName::from_bytes(key.as_bytes())
                .map_err(|_| "invalid HTTP profile header")?;
            if matches!(
                header.as_str(),
                "host"
                    | "connection"
                    | "content-length"
                    | "transfer-encoding"
                    | "proxy-authorization"
                    | "upgrade"
                    | "te"
                    | "trailer"
                    | "accept-encoding"
            ) {
                return Err("HTTP profile cannot override transport headers".into());
            }
            if !valid_env(env) {
                return Err("invalid HTTP secret environment variable name".into());
            }
            let secret =
                std::env::var(env).map_err(|_| "HTTP profile environment variable missing")?;
            if secret.is_empty() || secret.len() > 8192 {
                return Err("invalid HTTP profile header value".into());
            }
            let mut value =
                HeaderValue::from_str(&secret).map_err(|_| "invalid HTTP profile header value")?;
            value.set_sensitive(true);
            headers.insert(header, value);
        }
        if let Some(env) = &profile.bearer_key_env {
            if headers.contains_key(reqwest::header::AUTHORIZATION) || !valid_env(env) {
                return Err("invalid or conflicting HTTP bearer key configuration".into());
            }
            let key =
                std::env::var(env).map_err(|_| "HTTP bearer key environment variable missing")?;
            if key.is_empty()
                || key.len() > 8185
                || key.bytes().any(|byte| byte.is_ascii_whitespace())
            {
                return Err("invalid HTTP bearer key".into());
            }
            let mut value = HeaderValue::from_str(&format!("Bearer {key}"))
                .map_err(|_| "invalid HTTP bearer key")?;
            value.set_sensitive(true);
            headers.insert(reqwest::header::AUTHORIZATION, value);
        }
        endpoints.insert(
            name.clone(),
            Endpoint {
                origin: origin(&profile.origin)?,
                headers,
            },
        );
    }
    Ok(endpoints)
}
fn valid_env(value: &str) -> bool {
    !value.is_empty()
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
}
fn string(args: &[Value], index: usize) -> Result<&str, AddonError> {
    args.get(index)
        .and_then(Value::as_string)
        .ok_or(AddonError::Type)
}
async fn request(
    client: &Client,
    ctx: AddonContext,
    endpoint: &Endpoint,
    method: Method,
    path: &str,
    body: &str,
) -> Result<(), AddonError> {
    ctx.begin_http()?;
    if body.len() > MAX_BODY
        || ((method == Method::GET || method == Method::HEAD) && !body.is_empty())
    {
        return Err(AddonError::HttpRequest);
    }
    let url = target(&endpoint.origin, path)?;
    let mut request = client
        .request(method, url)
        .headers(endpoint.headers.clone());
    if !body.is_empty() {
        if !endpoint.headers.contains_key(reqwest::header::CONTENT_TYPE) {
            request = request.header(reqwest::header::CONTENT_TYPE, "application/json");
        }
        request = request.body(body.to_owned());
    }
    let operation = async {
        let mut response = request.send().await.map_err(|error| {
            if error.is_timeout() {
                AddonError::HttpTimeout
            } else {
                AddonError::HttpTransport
            }
        })?;
        let status = response.status().as_u16();
        if response
            .content_length()
            .is_some_and(|size| size > MAX_BODY as u64)
        {
            return Err(AddonError::StringLimit);
        }
        let mut bytes = Vec::new();
        while let Some(chunk) = response.chunk().await.map_err(|error| {
            if error.is_timeout() {
                AddonError::HttpTimeout
            } else {
                AddonError::HttpResponse
            }
        })? {
            if bytes.len() + chunk.len() > MAX_BODY {
                return Err(AddonError::StringLimit);
            }
            bytes.extend_from_slice(&chunk);
        }
        let text = String::from_utf8(bytes).map_err(|_| AddonError::HttpResponse)?;
        ctx.set_http_response(status, text)
    };
    tokio::select! {
        biased;
        _ = ctx.cancelled() => Err(AddonError::Cancelled),
        result = operation => result,
    }
}
fn method(input: &str) -> Result<Method, AddonError> {
    Ok(match input {
        "GET" => Method::GET,
        "HEAD" => Method::HEAD,
        "POST" => Method::POST,
        "PUT" => Method::PUT,
        "PATCH" => Method::PATCH,
        "DELETE" => Method::DELETE,
        _ => return Err(AddonError::HttpRequest),
    })
}

pub(crate) fn registry(settings: &Settings, base: &Path) -> crate::Result<Registry> {
    let endpoints = Arc::new(endpoints(settings)?);
    let client = Client::builder()
        .https_only(true)
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(Duration::from_secs(4))
        .timeout(Duration::from_secs(12))
        .build()
        .map_err(|_| "HTTP client initialization failed")?;
    let mut registry = Registry::new();
    if settings.addons.len() > 16 {
        return Err("too many HTTP addons".into());
    }
    for (name, profile) in &settings.addons {
        if !label(name) || name.bytes().any(|byte| byte.is_ascii_uppercase()) {
            return Err("invalid HTTP addon name".into());
        }
        let addon = Arc::new(package(base, name)?);
        let endpoint = endpoints
            .get(profile)
            .ok_or("HTTP addon profile unavailable")?;
        let verb = method(&addon.method)?;
        if addon.api != sculk_script::addon::MANIFEST_API
            || !matches!(verb, Method::GET | Method::POST)
        {
            return Err("unsupported HTTP addon API version or method".into());
        }
        target(&endpoint.origin, &addon.path)?;
        let syntax = if verb == Method::POST {
            Syntax::new(format!("addon {name} request with %body%")).parameter("body", Type::String)
        } else {
            Syntax::new(format!("addon {name} request"))
        }
        .cost(64)
        .requires(Capability::Http);
        let (client, endpoints, profile) = (client.clone(), endpoints.clone(), profile.clone());
        registry.effect(syntax, move |ctx, args| {
            let (client, endpoints, profile, addon, verb) = (
                client.clone(),
                endpoints.clone(),
                profile.clone(),
                addon.clone(),
                verb.clone(),
            );
            async move {
                let body = if verb == Method::POST {
                    string(&args, 0)?
                } else {
                    ""
                };
                request(&client, ctx, &endpoints[&profile], verb, &addon.path, body).await
            }
        })?;
    }
    registry.effect(
        Syntax::new("http request %method% to %path% with %body% using %profile%")
            .parameter("method", Type::String)
            .parameter("path", Type::String)
            .parameter("body", Type::String)
            .parameter("profile", Type::String)
            .cost(64)
            .requires(Capability::Http),
        move |ctx, args| {
            let client = client.clone();
            let endpoints = endpoints.clone();
            async move {
                let endpoint = endpoints
                    .get(string(&args, 3)?)
                    .ok_or(AddonError::HttpRequest)?;
                request(
                    &client,
                    ctx,
                    endpoint,
                    method(string(&args, 0)?)?,
                    string(&args, 1)?,
                    string(&args, 2)?,
                )
                .await
            }
        },
    )?;
    registry.expression(
        Syntax::new("http response status")
            .returns(Type::Integer)
            .cost(2)
            .requires(Capability::Http),
        |ctx, _| Ok(Value::Integer(i64::from(ctx.http_response()?.0))),
    )?;
    registry.expression(
        Syntax::new("http response body")
            .returns(Type::String)
            .cost(4)
            .requires(Capability::Http),
        |ctx, _| Ok(Value::String(ctx.http_response()?.1.into())),
    )?;
    registry.expression(
        Syntax::new("http json text at %pointer%")
            .parameter("pointer", Type::String)
            .returns(Type::String)
            .cost(16)
            .requires(Capability::Http),
        |ctx, args| {
            let (_, body) = ctx.http_response()?;
            let json: serde_json::Value =
                serde_json::from_str(&body).map_err(|_| AddonError::Failed)?;
            let value = json
                .pointer(string(args, 0)?)
                .and_then(serde_json::Value::as_str)
                .ok_or(AddonError::Context)?;
            Ok(Value::String(value.into()))
        },
    )?;
    registry.expression(
        Syntax::new("json quote %text%")
            .parameter("text", Type::String)
            .returns(Type::String)
            .cost(8),
        |_, args| {
            Ok(Value::String(
                serde_json::to_string(string(args, 0)?)
                    .map_err(|_| AddonError::Failed)?
                    .into(),
            ))
        },
    )?;
    Ok(registry)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_profile_origin_paths_are_allowed() {
        let base = origin("https://example.com").unwrap();
        assert!(target(&base, "/v1/chat?q=hi").is_ok());
        for path in [
            "https://evil.example/x",
            "//evil.example/x",
            "/\\evil.example/x",
            "/x#fragment",
        ] {
            assert!(target(&base, path).is_err());
        }
        assert!(origin("http://example.com").is_err());
        assert!(origin("https://user@example.com").is_err());
    }
    #[test]
    fn http_syntax_compiles_with_existing_json_and_commands() {
        let compiler = sculk_script::Compiler::default()
            .with_registry(registry(&Settings::default(), Path::new(".")).unwrap())
            .capabilities([Capability::Http]);
        let result = compiler.compile(&[sculk_script::Source {
            filename: "api.sc",
            text: "command ask <question>:\n    trigger:\n        set {_q} to json quote arg-1\n        http request \"POST\" to \"/v1/chat\" with {_q} using \"api\"\n        if http response status is 200:\n            reply (http json text at \"/answer\")\n",
        }]);
        assert!(result.is_ok(), "HTTP script must compile");
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn independently_installed_addon_uses_only_its_profile_and_a_tls_failure_is_isolated() {
        use sculk_bot::{Bot, Event, Message};
        use sculk_protocol::{Command, Packet};
        use sculk_script::{Compiler, Source};
        use tokio::{net::TcpListener, sync::watch};
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let work = tempfile::tempdir().unwrap();
        let addon = work.path().join("addons/status.toml");
        std::fs::create_dir(addon.parent().unwrap()).unwrap();
        let settings: Settings = toml::from_str(&format!(
            "[profiles.local]\norigin = \"https://{}\"\n[addons]\nstatus = \"local\"\n",
            listener.local_addr().unwrap()
        ))
        .unwrap();
        std::fs::write(
            &addon,
            "api = 1\nmethod = 'GET'\npath = '//outside.invalid/status'\n",
        )
        .unwrap();
        assert!(registry(&settings, work.path()).is_err());
        std::fs::write(&addon, "api = 2\nmethod = 'GET'\npath = '/status'\n").unwrap();
        assert!(registry(&settings, work.path()).is_err());
        std::fs::remove_file(&addon).unwrap();
        let absolute = work.path().join("actual.toml");
        let manifest = "api = 1\nmethod = 'GET'\npath = '/status'\n";
        std::fs::write(&absolute, manifest).unwrap();
        std::os::unix::fs::symlink(&absolute, &addon).unwrap();
        assert!(registry(&settings, work.path()).is_err());
        std::fs::remove_file(&addon).unwrap();
        std::fs::write(&addon, manifest).unwrap();
        let program = Compiler::default().with_registry(registry(&settings, work.path()).unwrap())
            .capabilities([Capability::Http]).compile(&[Source { filename: "http.sc", text: "command status:\n    trigger:\n        addon status request\ncommand healthy:\n    trigger:\n        stop\n" }]).unwrap();
        let diagnostic = Arc::new(std::sync::Mutex::new(Vec::new()));
        let captured = diagnostic.clone();
        let bot = program
            .install_with_errors(
                Bot::new(Default::default()).unwrap(),
                Arc::new(move |error| captured.lock().unwrap().push(error.error)),
            )
            .unwrap();
        let (tx, source) = sculk_bot::channel(2).unwrap();
        for (id, text) in [(1_i64, "!status"), (2, "!healthy")] {
            let packet = Packet::from_document(0, Command::new("MSG").unwrap(), &bson::doc! { "chatId":42_i64,"chatLog":{"logId":id,"authorId":43_i64,"type":1,"sendAt":1_i64,"message":text}}).unwrap();
            tx.try_send(Event::Message(Message::from_packet(packet).unwrap()))
                .unwrap();
        }
        drop(tx);
        let (_stop, cancel) = watch::channel(false);
        let (report, ()) = tokio::time::timeout(Duration::from_secs(2), async {
            tokio::join!(bot.run(source, cancel), async {
                drop(listener.accept().await.unwrap());
            })
        })
        .await
        .unwrap();
        assert_eq!(
            (report.commands, report.completed, report.failures),
            (2, 2, 1)
        );
        assert_eq!(
            *diagnostic.lock().unwrap(),
            [sculk_script::RuntimeError::Addon(AddonError::HttpTransport)]
        );
    }
}
