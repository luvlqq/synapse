mod api;
mod integrations;
mod store;
mod templates;

use std::{net::SocketAddr, path::Path};
use store::Store;

const USAGE: &str =
    "synapse-server init DIR (--demo | --new ID NAME | --git CLONE BRANCH PROJECT_ID)
synapse-server serve DIR [127.0.0.1:8787]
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
        "init" => println!("{}", Store::initialize(dir, rest)?),
        "rotate-admin" if rest.is_empty() => println!(
            "{}",
            Store::open(dir)?
                .rotate()
                .map_err(|_| "Не удалось сохранить новый ключ.")?
        ),
        "serve" if rest.len() <= 1 => {
            let addr = rest
                .first()
                .map_or("127.0.0.1:8787", String::as_str)
                .parse::<SocketAddr>()
                .ok()
                .filter(|a| a.ip().is_loopback())
                .ok_or("Укажите локальный адрес, например 127.0.0.1:8787.")?;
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
