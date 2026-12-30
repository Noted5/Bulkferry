use crate::config::Config;
use crate::crypt::{self, Key};
use crate::db::{self, Db};
use crate::devices::Presence;
use crate::error::Result;
use crate::health::{Health, Meter};
use crate::hub::Hub;
use crate::limit::{Crowd, Limits};
use crate::log::{Category, Entry};
use crate::mail::Account;
use crate::mover::Moving;
use crate::passkeys::Pending;
use crate::s3::S3;
use crate::scan::Scanner;
use crate::settings::Settings;
use crate::signin::Travellers;
use crate::web::Visitor;
use bf_client::Http;
use ipnet::IpNet;
use std::net::IpAddr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock, RwLock};
use std::time::Instant;
use tokio::sync::{Notify, broadcast};
use tokio_util::sync::CancellationToken;

pub type S = axum::extract::State<Arc<App>>;

pub struct App {
    pub config: Config,
    pub db: Db,
    pub key: Key,
    settings: RwLock<Arc<Settings>>,
    blocked: RwLock<Vec<IpNet>>,
    pub limits: Limits,
    pub crowd: Arc<Crowd>,
    pub hub: Hub,
    pub devices: Presence,
    pub live_log: broadcast::Sender<Entry>,
    /// Printed in the container log until an admin exists
    pub setup_code: Mutex<Option<String>>,
    /// For an admin who cannot sign in any more. Printed in the container log, like the first one.
    pub reset_code: Mutex<Option<(String, Instant)>>,
    pub travellers: Travellers,
    pub pending: Pending,
    /// Only one new share at a time, so two cannot take the same free space.
    pub reserving: tokio::sync::Mutex<()>,
    pub tidy: Notify,
    /// Nobody links, moves or deletes stored files at the same time.
    pub placing: tokio::sync::Mutex<()>,
    /// Something for the helpers that compare and move files
    pub work: Notify,
    /// A file was compared.
    pub hashed: Notify,
    pub moving: Mutex<Moving>,
    s3: RwLock<Option<Arc<S3>>>,
    pub scanner: Scanner,
    /// A message waits to be sent.
    pub outbox: Notify,
    mail: RwLock<Option<Arc<Account>>>,
    /// An email waits to be sent.
    pub letters: Notify,
    /// Tests put a certificate here that their mail server has.
    pub mail_root: OnceLock<Vec<u8>>,
    pub health: Mutex<Health>,
    pub meter: Meter,
    /// Differs with every start. It shows that an address really leads here.
    pub run: String,
    /// For questions to other servers. Tests put one here that knows their certificates.
    pub http: OnceLock<Http>,
    pub stop: CancellationToken,
    restart: AtomicBool,
}

impl App {
    pub async fn open(config: Config) -> Result<Arc<Self>, String> {
        let unusable = |folder: &std::path::Path, e: std::io::Error| {
            format!(
                "The folder {} cannot be used: {e}. If it is a folder of the computer, give it to the user in PUID and PGID, for example with: chown -R 1000:1000 <folder>",
                folder.display()
            )
        };
        for folder in [&config.data, &config.files] {
            crate::storage::probe(folder).map_err(|e| unusable(folder, e))?;
        }
        let restored =
            crate::backup::finish_restore(&config.data).map_err(|e| format!("The backup cannot be restored: {e}"))?;
        crate::pages::move_old_background(&config.data).map_err(|e| unusable(&config.data, e))?;
        let key = Key::load_or_create(&config.data.join("server.key"))
            .map_err(|e| format!("The key of the server cannot be read: {e}"))?;
        let db = db::open(&db::file(&config.data).map_err(|e| unusable(&config.data, e))?).await?;
        let failed = |e: sqlx::Error| format!("The database cannot be read: {e}");
        let settings = match sqlx::query_scalar::<_, String>("SELECT data FROM settings")
            .fetch_optional(&db)
            .await
            .map_err(failed)?
        {
            Some(json) => serde_json::from_str(&json).map_err(|e| format!("The settings cannot be read: {e}"))?,
            None => Settings::default(),
        };
        let nets: Vec<String> = sqlx::query_scalar("SELECT net FROM blocked")
            .fetch_all(&db)
            .await
            .map_err(failed)?;
        let app = Arc::new(Self {
            settings: RwLock::new(Arc::new(with_config(settings.complete(), &config))),
            blocked: RwLock::new(nets.iter().filter_map(|net| net.parse().ok()).collect()),
            limits: Limits::default(),
            crowd: Arc::default(),
            hub: Hub::default(),
            devices: Presence::default(),
            live_log: broadcast::channel(256).0,
            setup_code: Mutex::new(None),
            reset_code: Mutex::new(None),
            travellers: Travellers::default(),
            pending: Pending::default(),
            reserving: tokio::sync::Mutex::new(()),
            tidy: Notify::new(),
            placing: tokio::sync::Mutex::new(()),
            work: Notify::new(),
            hashed: Notify::new(),
            moving: Mutex::default(),
            s3: RwLock::default(),
            scanner: Scanner::default(),
            outbox: Notify::new(),
            mail: RwLock::default(),
            letters: Notify::new(),
            mail_root: OnceLock::new(),
            health: Mutex::default(),
            meter: Meter::default(),
            run: crypt::id(),
            http: OnceLock::new(),
            stop: CancellationToken::new(),
            restart: AtomicBool::new(false),
            config,
            db,
            key,
        });
        match crate::s3::load(&app).await {
            Ok(cloud) => app.set_s3(cloud),
            // Everything else works, and the health page says what is wrong.
            Err(e) => eprintln!("ERROR system the S3 storage cannot be used: {}", e.message),
        }
        match crate::mail::load(&app).await {
            Ok(account) => app.set_mail(account),
            Err(e) => eprintln!("ERROR system emails cannot be sent: {}", e.message),
        }
        if restored {
            app.log(Category::System, "A backup was restored").await;
        }
        let admins: i64 = sqlx::query_scalar("SELECT count(*) FROM users WHERE role = 'admin'")
            .fetch_one(&app.db)
            .await
            .map_err(failed)?;
        if admins == 0 {
            app.new_setup_code();
        }
        Ok(app)
    }

    /// Whoever can read the log of the container owns the server. The code is never stored.
    pub fn new_setup_code(&self) {
        let code = crypt::code();
        println!("\n  This server is new. Its setup code is:  {code}\n");
        *self.setup_code.lock().unwrap() = Some(code);
    }

    pub fn s3(&self) -> Option<Arc<S3>> {
        self.s3.read().unwrap().clone()
    }

    pub fn set_s3(&self, cloud: Option<S3>) {
        *self.s3.write().unwrap() = cloud.map(Arc::new);
    }

    /// The mail server, if there is one
    pub fn mail(&self) -> Option<Arc<Account>> {
        self.mail.read().unwrap().clone()
    }

    pub fn set_mail(&self, account: Option<Account>) {
        *self.mail.write().unwrap() = account.map(Arc::new);
    }

    pub fn settings(&self) -> Arc<Settings> {
        self.settings.read().unwrap().clone()
    }

    pub async fn save_settings(&self, settings: Settings) -> Result<()> {
        let json = serde_json::to_string(&settings).expect("settings are plain values");
        sqlx::query(
            "INSERT INTO settings (id, data) VALUES (1, ?) ON CONFLICT (id) DO UPDATE SET data = excluded.data",
        )
        .bind(json)
        .execute(&self.db)
        .await?;
        *self.settings.write().unwrap() = Arc::new(with_config(settings, &self.config));
        self.devices.tell_all();
        Ok(())
    }

    pub fn is_blocked(&self, ip: IpAddr) -> bool {
        self.blocked.read().unwrap().iter().any(|net| net.contains(&ip))
    }

    pub async fn reload_blocked(&self) -> Result<()> {
        let nets: Vec<String> = sqlx::query_scalar("SELECT net FROM blocked")
            .fetch_all(&self.db)
            .await?;
        *self.blocked.write().unwrap() = nets.iter().filter_map(|net| net.parse().ok()).collect();
        Ok(())
    }

    /// The start of every link: the public address, or the one this visitor used.
    pub fn base(&self, visitor: &Visitor) -> String {
        self.settings().public_url.clone().unwrap_or_else(|| visitor.origin())
    }

    /// Entries for the log start here: `app.log(Category::Share, "...").share(&id).await`.
    pub fn log(&self, category: Category, message: impl Into<String>) -> crate::log::Draft<'_> {
        crate::log::Draft::new(self, category, message.into())
    }

    /// Made when it is first needed, because it reads the certificates of the system.
    pub fn http(&self) -> Result<Http, bf_client::Fail> {
        if let Some(http) = self.http.get() {
            return Ok(http.clone());
        }
        let http = Http::new()?;
        Ok(self.http.get_or_init(|| http).clone())
    }

    /// Ends the server and starts it again inside the same process.
    pub fn restart(&self) {
        self.restart.store(true, Ordering::Relaxed);
        self.stop.cancel();
    }

    pub fn wants_restart(&self) -> bool {
        self.restart.load(Ordering::Relaxed)
    }
}

/// Environment variables win over the WebUI.
fn with_config(mut settings: Settings, config: &Config) -> Settings {
    if config.public_url.is_some() {
        settings.public_url.clone_from(&config.public_url);
    }
    if config.lan_url.is_some() {
        settings.lan_url.clone_from(&config.lan_url);
    }
    settings
}
