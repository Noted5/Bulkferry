//! Bulkferry Server: one program, one database file, one folder for uploads.

mod account;
mod admin;
mod app;
pub mod backup;
mod channels;
mod collections;
pub mod config;
pub mod crypt;
pub mod db;
mod devices;
mod downloads;
mod edit;
mod error;
pub mod health;
mod hub;
mod limit;
mod log;
mod look;
mod mail;
mod mover;
mod pages;
mod passkeys;
mod requests;
mod rooms;
mod s3;
mod scan;
mod sealed;
pub mod session;
mod settings;
mod shares;
mod signin;
mod simple;
mod stats;
mod storage;
pub mod tidy;
mod twins;
mod updates;
mod uploads;
mod users;
mod visit;
mod web;
mod zip;

pub use app::App;
use axum::extract::{ConnectInfo, DefaultBodyLimit, State};
use axum::routing::{any, delete, get, patch, post, put};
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
        .route("/session/forgot", post(session::forgot).put(session::with_code))
        .route("/session/reset", put(session::with_link))
        .route("/session/with/{id}", get(signin::begin))
        .route("/session/with/{id}/back", get(signin::finish))
        .route(
            "/session/passkey",
            post(passkeys::begin_sign_in).put(passkeys::finish_sign_in),
        )
        .route(
            "/look/logo",
            get(pages::logo)
                .put(pages::set_logo)
                .delete(pages::remove_logo)
                .layer(DefaultBodyLimit::max(6 << 20)),
        )
        .route(
            "/look/backgrounds",
            post(pages::add_background).layer(DefaultBodyLimit::max(6 << 20)),
        )
        .route(
            "/look/backgrounds/{id}",
            get(pages::background).delete(pages::remove_background),
        )
        .route("/legal", get(pages::legal))
        .route("/invites/accept", post(users::accept))
        .route("/account", get(account::overview))
        .route("/account/sessions", delete(account::end_other_sessions))
        .route("/account/sessions/{id}", delete(account::end_session))
        .route("/account/password", put(account::password))
        .route(
            "/account/authenticator",
            post(account::new_authenticator)
                .put(account::add_authenticator)
                .delete(account::remove_authenticator),
        )
        .route("/account/mail", post(mail::set_own).delete(mail::remove_own))
        .route("/account/recovery-codes", post(account::new_recovery_codes))
        .route("/account/passkeys", post(passkeys::begin_new).put(passkeys::finish_new))
        .route("/account/passkeys/{id}", delete(passkeys::remove))
        .route(
            "/account/services/{id}",
            post(signin::may_connect).delete(signin::disconnect),
        )
        .route("/account/keys", post(account::new_key))
        .route("/account/keys/{id}", delete(account::remove_key))
        .route(
            "/shares",
            get(shares::list)
                .post(shares::create)
                .layer(DefaultBodyLimit::max(16 << 20)),
        )
        .route("/shares/withdraw", post(shares::withdraw_many))
        // The owner uses the ID, visitors the last part of the link.
        .route(
            "/shares/{id}",
            get(shares::show).patch(shares::change).delete(shares::withdraw),
        )
        .route("/shares/{id}/details", get(shares::show_own))
        .route("/shares/{id}/sealed", get(sealed::show))
        .route(
            "/shares/{id}/background",
            put(look::set).delete(look::clear).layer(DefaultBodyLimit::max(6 << 20)),
        )
        .route("/shares/{id}/complete", post(shares::complete))
        .route("/shares/{id}/unlock", post(shares::unlock))
        .route("/shares/{id}/events", get(shares::events))
        .route(
            "/shares/{id}/files",
            post(edit::add_files).layer(DefaultBodyLimit::max(16 << 20)),
        )
        .route("/shares/{id}/files/{file}", delete(edit::remove_file))
        .route("/shares/{id}/files/{file}/restore", post(edit::restore_file))
        .route("/shares/{id}/restore", post(edit::restore))
        .route("/shares/{id}/mail", get(mail::recipients).post(mail::share))
        .route("/shares/{id}/copy", post(edit::copy))
        .route("/collections", get(collections::list).post(collections::create))
        .route(
            "/collections/{id}",
            get(collections::show)
                .patch(collections::change)
                .delete(collections::remove),
        )
        .route("/collections/{id}/details", get(collections::show_own))
        .route("/requests", get(requests::list).post(requests::create))
        // As with shares: the owner uses the ID, others the last part of the link.
        .route("/requests/{id}", get(requests::show).delete(requests::close))
        .route("/requests/{id}/unlock", post(requests::unlock))
        .route(
            "/requests/{id}/shares",
            post(requests::send).layer(DefaultBodyLimit::max(16 << 20)),
        )
        .route("/rooms", get(rooms::list).post(rooms::create))
        .route(
            "/rooms/{id}",
            get(rooms::show).patch(rooms::change).delete(rooms::close),
        )
        .route("/rooms/{id}/unlock", post(rooms::unlock))
        .route("/rooms/{id}/events", get(rooms::events))
        .route(
            "/rooms/{id}/shares",
            post(rooms::add).layer(DefaultBodyLimit::max(16 << 20)),
        )
        .route("/rooms/{id}/files/{file}", delete(rooms::remove_file))
        .route("/files", post(simple::upload))
        .route("/uploads/{file}", get(uploads::stored))
        .route("/uploads/{file}/same", post(twins::same))
        .route("/uploads/{file}/thumb", put(uploads::thumb))
        .route("/uploads/{file}/parts/{n}", put(uploads::part))
        .route("/devices", get(devices::list))
        .route("/devices/codes", post(devices::new_code))
        .route("/devices/{id}", delete(devices::forget))
        .route("/device", delete(devices::leave))
        .route("/device/pair", post(devices::pair))
        .route("/device/hello", get(devices::hello))
        .route("/device/wait", post(devices::wait))
        .route(
            "/device/offers/{id}",
            post(devices::answer).layer(DefaultBodyLimit::max(2 << 20)),
        )
        .route("/device/offers/{id}/files/{file}/pieces/{n}", get(devices::piece))
        .route("/device/offers/{id}/taken", post(devices::taken))
        .route("/admin/settings", get(admin::settings).put(admin::save_settings))
        .route("/admin/storage", get(admin::storage))
        .route("/admin/storage/move", post(mover::start).delete(mover::stop))
        .route(
            "/admin/storage/s3",
            get(storage::s3).put(storage::set_s3).delete(storage::remove_s3),
        )
        .route("/admin/scanner", get(scan::show))
        .route("/admin/scanner/old", post(scan::check_old))
        .route("/admin/statistics", get(stats::show))
        .route("/admin/health", get(health::show))
        .route("/admin/updates", post(updates::check_now))
        .route("/admin/mail", get(mail::show).put(mail::set).delete(mail::remove))
        .route("/admin/channels", get(channels::list).post(channels::add))
        .route("/admin/channels/{id}", patch(channels::change).delete(channels::remove))
        .route("/admin/channels/{id}/test", post(channels::test))
        .route("/admin/logs", get(admin::logs))
        .route("/admin/logs/live", get(admin::live_logs))
        .route("/admin/logs/export", get(admin::export_logs))
        .route("/admin/audit", get(admin::audit))
        .route("/admin/blocked", get(admin::blocked).post(admin::block))
        .route("/admin/blocked/{id}", delete(admin::unblock))
        .route("/admin/files/{id}/hold", put(admin::hold_back))
        .route("/admin/users", get(users::list).post(users::add))
        .route("/admin/users/{id}/sessions", delete(users::sign_out))
        .route("/admin/users/{id}", patch(users::change).delete(users::remove))
        .route("/admin/users/{id}/reset", post(users::reset))
        .route("/admin/providers", get(signin::list).post(signin::add))
        .route("/admin/providers/{id}", patch(signin::change).delete(signin::remove))
        .route("/admin/invites", get(users::invites).post(users::invite))
        .route("/admin/invites/{id}", delete(users::withdraw_invite))
        .route(
            "/admin/backup",
            get(backup::plan)
                .post(backup::download)
                .put(backup::set_plan)
                .delete(backup::stop_plan),
        )
        .route(
            "/admin/restore",
            post(backup::restore).layer(DefaultBodyLimit::max(1 << 30)),
        );
    Router::new()
        .nest("/api/v1", api)
        .route("/s/{slug}/file/{id}", get(downloads::file))
        .route("/s/{slug}/zip", get(downloads::all))
        .route("/s/{slug}/view/{id}", get(downloads::view))
        .route("/s/{slug}/thumb/{id}", get(downloads::thumb))
        .route("/s/{slug}/background", get(look::show))
        .route("/s/{slug}", get(pages::share))
        .route("/c/{slug}", get(pages::collection))
        .route("/r/{slug}", get(pages::request))
        .route("/room/{slug}", get(pages::room))
        .route("/room/{slug}/file/{id}", get(downloads::room_file))
        .route("/room/{slug}/view/{id}", get(downloads::room_view))
        .route("/room/{slug}/thumb/{id}", get(downloads::room_thumb))
        .route("/room/{slug}/zip", get(downloads::room_all))
        .route("/manifest.webmanifest", get(pages::manifest))
        .route("/shared", any(pages::shared))
        .fallback(pages::other)
        .layer(middleware::from_fn_with_state(app.clone(), web::guard))
        .with_state(app)
}

async fn health(State(app): State<Arc<App>>) -> Result<Json<Value>, Fail> {
    sqlx::query("SELECT 1").execute(&app.db).await?;
    Ok(Json(json!({ "ok": true, "version": bf_core::VERSION, "run": app.run })))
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
            format!("Bulkferry Server {} started on {address}", bf_core::VERSION),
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
    let helpers = tokio::spawn({
        let app = app.clone();
        async move {
            tokio::join!(
                tidy::run(&app),
                channels::run(&app),
                mail::run(&app),
                health::run(&app),
                backup::run(&app),
                mover::run(&app),
                twins::run(&app),
                scan::run(&app),
                health::measure(&app)
            )
        }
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
    _ = helpers.await;
    app.log(Category::System, "The server stops").await;
    app.db.close().await;
}
