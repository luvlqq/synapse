mod api;
mod integrations;
mod project;
mod releases;
mod store;
mod templates;
mod work;

use std::{net::SocketAddr, path::Path};
use store::{Account, Role, Store};

const USAGE: &str =
    "synapse-server init DIR (--demo | --new ID NAME | --git CLONE BRANCH PROJECT_ID)
synapse-server serve DIR [127.0.0.1:8787]
synapse-server serve-proxy DIR (behind HTTPS proxy only, requires PORT)
synapse-server rotate-admin DIR";

#[tokio::main]
async fn main() {
    if let Err(message) = run().await {
        eprintln!("{message}");
        std::process::exit(1);
    }
}

async fn run() -> Result<(), String> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    if matches!(args.as_slice(), [flag] if flag=="--help" || flag=="-h") {
        println!("{USAGE}");
        return Ok(());
    }
    let [cmd, dir, rest @ ..] = args.as_slice() else {
        return Err(USAGE.into());
    };
    let dir = Path::new(dir);
    match cmd.as_str() {
        "init" => {
            let (admin, token) =
                Account::issue(Role::Admin).map_err(|_| "Не удалось создать ключ.")?;
            Store::initialize(dir, rest, admin)?;
            println!("{token}");
        }
        "rotate-admin" if rest.is_empty() => println!(
            "{}",
            Store::open(dir)?
                .rotate()
                .map_err(|_| "Не удалось сохранить новый ключ.")?
        ),
        "serve" | "serve-proxy" => {
            let addr = match (cmd.as_str(), rest) {
                ("serve", args) if args.len() <= 1 => args
                    .first()
                    .map_or("127.0.0.1:8787", String::as_str)
                    .parse::<SocketAddr>()
                    .ok()
                    .filter(|a| a.ip().is_loopback())
                    .ok_or("Укажите локальный адрес, например 127.0.0.1:8787.")?,
                ("serve-proxy", []) => {
                    let port = std::env::var("PORT")
                        .ok()
                        .and_then(|p| p.parse::<u16>().ok())
                        .ok_or("Укажите PORT для HTTPS-прокси.")?;
                    if !dir.try_exists().map_err(|_| "Проверьте папку состояния.")?
                    {
                        bootstrap(dir)?;
                    }
                    SocketAddr::from(([0, 0, 0, 0], port))
                }
                _ => return Err(USAGE.into()),
            };
            let store = Store::open(dir)?;
            let tcp = tokio::net::TcpListener::bind(addr)
                .await
                .map_err(|_| "Не удалось открыть порт.")?;
            println!("http://{}", tcp.local_addr().map_err(|e| e.to_string())?);
            axum::serve(tcp, api::router(store))
                .with_graceful_shutdown(shutdown())
                .await
                .map_err(|e| e.to_string())?;
        }
        _ => return Err(USAGE.into()),
    }
    Ok(())
}

fn bootstrap(dir: &Path) -> Result<(), String> {
    let value = std::env::var("SYNAPSE_BOOTSTRAP_SHA256").unwrap_or_default();
    if value.len() != 64 || !value.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("Для первого запуска нужен SYNAPSE_BOOTSTRAP_SHA256.".into());
    }
    let hash = std::array::from_fn(|i| u8::from_str_radix(&value[2 * i..2 * i + 2], 16).unwrap());
    Store::initialize(
        dir,
        &["--new".into(), "synapse".into(), "Synapse".into()],
        Account {
            role: Role::Admin,
            hash,
        },
    )
}

async fn shutdown() {
    #[cfg(unix)]
    if let Ok(mut term) = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
    {
        tokio::select! {
            _=term.recv()=>(),
            _=tokio::signal::ctrl_c()=>(),
        }
        return;
    }
    let _ = tokio::signal::ctrl_c().await;
}
