use bf_server::{Config, Server, backup, crypt, db, session};
use std::io::{BufRead as _, Read as _, Write as _};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, TcpStream};
use std::path::Path;
use std::process::ExitCode;
use std::time::Duration;

const HELP: &str = "Bulkferry Server

  bulkferry-server                     Start the server
  bulkferry-server reset-admin [name]  Give an admin a new password and remove the second step
  bulkferry-server backup <file>       Save settings, accounts and records, without uploaded files
  bulkferry-server restore <file>      Replace them. The server uses them from its next start on
  bulkferry-server health              Ask the running server whether it works

The passphrase of a backup is read from BULKFERRY_PASSPHRASE or from the first line of the input.";

fn main() -> ExitCode {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let arguments: Vec<&str> = arguments.iter().map(String::as_str).collect();
    let runtime = match tokio::runtime::Builder::new_multi_thread().enable_all().build() {
        Ok(runtime) => runtime,
        Err(e) => return finish(Err(format!("The server cannot start: {e}"))),
    };
    finish(Config::from_env().and_then(|config| match arguments.as_slice() {
        [] => runtime.block_on(serve(config)),
        ["health"] => health(&config),
        ["reset-admin"] => runtime.block_on(reset_admin(&config, None)),
        ["reset-admin", name] => runtime.block_on(reset_admin(&config, Some(name))),
        ["backup", file] => runtime.block_on(make_backup(&config, Path::new(file))),
        ["restore", file] => runtime.block_on(restore(&config, Path::new(file))),
        _ => Err(HELP.into()),
    }))
}

fn finish(result: Result<(), String>) -> ExitCode {
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("{message}");
            ExitCode::FAILURE
        }
    }
}

async fn serve(config: Config) -> Result<(), String> {
    loop {
        let server = Server::start(config.clone()).await?;
        let app = server.app.clone();
        let signal = tokio::spawn(async move {
            asked_to_stop().await;
            app.stop.cancel();
        });
        let again = server.wait().await;
        signal.abort();
        if !again {
            return Ok(());
        }
    }
}

async fn asked_to_stop() {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{SignalKind, signal};
        if let Ok(mut terminate) = signal(SignalKind::terminate()) {
            tokio::select! { _ = terminate.recv() => {}, _ = tokio::signal::ctrl_c() => {} }
            return;
        }
    }
    _ = tokio::signal::ctrl_c().await;
}

/// The image has no shell and no curl, so the program checks itself.
fn health(config: &Config) -> Result<(), String> {
    let ip = match config.listen.ip() {
        IpAddr::V4(ip) if ip.is_unspecified() => Ipv4Addr::LOCALHOST.into(),
        IpAddr::V6(ip) if ip.is_unspecified() => Ipv6Addr::LOCALHOST.into(),
        ip => ip,
    };
    let ask = || -> std::io::Result<String> {
        let wait = Duration::from_secs(3);
        let mut stream = TcpStream::connect_timeout(&SocketAddr::new(ip, config.listen.port()), wait)?;
        stream.set_read_timeout(Some(wait))?;
        stream.write_all(b"GET /api/v1/health HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n")?;
        let mut answer = String::new();
        stream.read_to_string(&mut answer)?;
        Ok(answer)
    };
    match ask() {
        Ok(answer) if answer.starts_with("HTTP/1.1 200") => Ok(()),
        Ok(answer) => Err(format!(
            "The server has a problem: {}",
            answer.lines().next().unwrap_or_default()
        )),
        Err(e) => Err(format!("The server does not answer: {e}")),
    }
}

async fn database(config: &Config) -> Result<db::Db, String> {
    let file = db::file(&config.data).map_err(|e| e.to_string())?;
    if !file.exists() {
        return Err(format!("There is no database in {}", config.data.display()));
    }
    db::open(&file).await
}

async fn reset_admin(config: &Config, name: Option<&str>) -> Result<(), String> {
    let (name, password) = session::reset_admin(&database(config).await?, name).await?;
    println!(
        "Name: {name}\nNew password: {password}\n\nSign in and change it. Passkeys, authenticator app and open sessions of this account are gone."
    );
    Ok(())
}

fn passphrase() -> Result<String, String> {
    if let Ok(passphrase) = std::env::var("BULKFERRY_PASSPHRASE") {
        return Ok(passphrase);
    }
    eprintln!("Passphrase:");
    let mut line = String::new();
    std::io::stdin()
        .lock()
        .read_line(&mut line)
        .map_err(|e| e.to_string())?;
    Ok(line.trim_end_matches(['\r', '\n']).to_owned())
}

async fn make_backup(config: &Config, file: &Path) -> Result<(), String> {
    let db = database(config).await?;
    let key = crypt::Key::load_or_create(&config.data.join("server.key")).map_err(|e| e.to_string())?;
    let bytes = backup::make(&config.data, &db, &key, &passphrase()?).await?;
    crypt::write_private(file, &bytes).map_err(|e| format!("{} cannot be written: {e}", file.display()))?;
    println!("Saved to {}. Uploaded files are not in it.", file.display());
    Ok(())
}

async fn restore(config: &Config, file: &Path) -> Result<(), String> {
    let bytes = std::fs::read(file).map_err(|e| format!("{} cannot be read: {e}", file.display()))?;
    backup::prepare(&config.data, &bytes, &passphrase()?).await?;
    println!("The backup is fine. The server uses it from its next start on.");
    Ok(())
}
