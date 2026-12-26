//! BulkShare Server: one program, one database file, one folder for uploads.

mod account;
mod admin;
mod app;
pub mod backup;
pub mod config;
pub mod crypt;
pub mod db;
mod downloads;
mod error;
mod hub;
mod limit;
mod log;
mod passkeys;
pub mod session;
mod settings;
mod shares;
mod tidy;
mod uploads;
mod users;
mod web;
mod zip;

pub use app::App;
use axum::extract::{ConnectInfo, DefaultBodyLimit, State};
use axum::http::StatusCode;
use axum::routing::{delete, get, patch, post, put};
use axum::{Extension, Json, Router, middleware};
pub use config::Config;
use error::Fail;
use hyper_util::rt::{TokioIo, TokioTimer};
use hyper_util::server::graceful::GracefulShutdown;
use hyper_util::service::TowerToHyperService;
use log::Category;
use serde_json::{Value, json};
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;
use tokio::net::TcpListener;
use tokio::sync::Semaphore;
use tokio::task::JoinHandle;

const MOST_CONNECTIONS: usize = 1024;
/// Docker waits 10 seconds before it kills the server.
const LAST_ANSWERS: Duration = Duration::from_secs(6);

fn router(app: Arc<App>) -> Router {
    let api = Router::new()
        .route("/health", get(health))
        .route("/setup", post(session::setup))
        .route(
            "/session",
            get(session::state).post(session::login).delete(session::logout),
        )
        .route("/session/confirm", post(session::confirm))
        .route(
            "/session/passkey",
            post(passkeys::begin_sign_in).put(passkeys::finish_sign_in),
        )
        .route("/invites/accept", post(users::accept))
        .route("/account", get(account::overview))
        .route("/account/password", put(account::password))
        .route(
            "/account/authenticator",
            post(account::new_authenticator)
                .put(account::add_authenticator)
                .delete(account::remove_authenticator),
        )
        .route("/account/recovery-codes", post(account::new_recovery_codes))
        .route("/account/passkeys", post(passkeys::begin_new).put(passkeys::finish_new))
        .route("/account/passkeys/{id}", delete(passkeys::remove))
        .route("/account/keys", post(account::new_key))
        .route("/account/keys/{id}", delete(account::remove_key))
        .route(
            "/shares",
            get(shares::list)
                .post(shares::create)
                .layer(DefaultBodyLimit::max(16 << 20)),
        )
        // The owner uses the ID, visitors the last part of the link.
        .route(
            "/shares/{id}",
            get(shares::show).patch(shares::change).delete(shares::withdraw),
        )
        .route("/shares/{id}/details", get(shares::show_own))
        .route("/shares/{id}/complete", post(shares::complete))
        .route("/shares/{id}/unlock", post(shares::unlock))
        .route("/shares/{id}/events", get(shares::events))
        .route("/uploads/{file}", get(uploads::stored))
        .route("/uploads/{file}/parts/{n}", put(uploads::part))
        .route("/admin/settings", get(admin::settings).put(admin::save_settings))
        .route("/admin/storage", get(admin::storage))
        .route("/admin/logs", get(admin::logs))
        .route("/admin/logs/live", get(admin::live_logs))
        .route("/admin/logs/export", get(admin::export_logs))
        .route("/admin/audit", get(admin::audit))
        .route("/admin/blocked", get(admin::blocked).post(admin::block))
        .route("/admin/blocked/{id}", delete(admin::unblock))
        .route("/admin/files/{id}/hold", put(admin::hold_back))
        .route("/admin/users", get(users::list))
        .route("/admin/users/{id}", patch(users::change).delete(users::remove))
        .route("/admin/invites", get(users::invites).post(users::invite))
        .route("/admin/invites/{id}", delete(users::withdraw_invite))
        .route("/admin/backup", post(backup::download))
        .route(
            "/admin/restore",
            post(backup::restore).layer(DefaultBodyLimit::max(1 << 30)),
        );
    Router::new()
        .nest("/api/v1", api)
        .route("/s/{slug}/file/{id}", get(downloads::file))
        .route("/s/{slug}/zip", get(downloads::all))
        .route(
            "/",
            get(async || "BulkShare Server is running. Its website comes with the next version."),
        )
        .fallback(async || {
            Fail::new(
                StatusCode::NOT_FOUND,
                "no_such_page",
                "There is no page at this address",
            )
        })
        .layer(middleware::from_fn_with_state(app.clone(), web::guard))
        .with_state(app)
}

async fn health(State(app): State<Arc<App>>) -> Result<Json<Value>, Fail> {
    sqlx::query("SELECT 1").execute(&app.db).await?;
    Ok(Json(json!({ "ok": true, "version": bs_core::VERSION })))
}

pub struct Server {
    pub app: Arc<App>,
    pub address: SocketAddr,
    work: JoinHandle<()>,
}

impl Server {
    pub async fn start(config: Config) -> Result<Self, String> {
        let listener = TcpListener::bind(config.listen)
            .await
            .map_err(|e| format!("The port {} cannot be used: {e}", config.listen))?;
        let address = listener.local_addr().map_err(|e| e.to_string())?;
        let app = App::open(config).await?;
        app.log(
            Category::System,
            format!("BulkShare Server {} started on {address}", bs_core::VERSION),
        )
        .await;
        let work = tokio::spawn(run(app.clone(), listener));
        Ok(Self { app, address, work })
    }

    pub fn stop(&self) {
        self.app.stop.cancel();
    }

    /// `true` if it should start again.
    pub async fn wait(self) -> bool {
        _ = self.work.await;
        self.app.wants_restart()
    }
}

async fn run(app: Arc<App>, listener: TcpListener) {
    let tidy = tokio::spawn({
        let app = app.clone();
        async move { tidy::run(&app).await }
    });
    let router = router(app.clone());
    let graceful = GracefulShutdown::new();
    let places = Arc::new(Semaphore::new(MOST_CONNECTIONS));
    loop {
        let next = async {
            let place = places.clone().acquire_owned().await.expect("never closed");
            (place, listener.accept().await)
        };
        let (place, accepted) = tokio::select! { () = app.stop.cancelled() => break, next = next => next };
        let (stream, peer) = match accepted {
            Ok(accepted) => accepted,
            Err(e) => {
                eprintln!("Error System a connection failed: {e}");
                tokio::time::sleep(Duration::from_millis(100)).await;
                continue;
            }
        };
        _ = stream.set_nodelay(true);
        let service = TowerToHyperService::new(router.clone().layer(Extension(ConnectInfo(peer))));
        let connection = hyper::server::conn::http1::Builder::new()
            .timer(TokioTimer::new())
            .header_read_timeout(Duration::from_secs(30))
            .serve_connection(TokioIo::new(stream), service);
        let connection = graceful.watch(connection);
        tokio::spawn(async move {
            // Visitors leave in the middle all the time.
            _ = connection.await;
            drop(place);
        });
    }
    drop(listener);
    _ = tokio::time::timeout(LAST_ANSWERS, graceful.shutdown()).await;
    _ = tidy.await;
    app.log(Category::System, "The server stops").await;
    app.db.close().await;
}
