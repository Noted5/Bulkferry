//! Keys for servers, in the safe of the desktop: GNOME Keyring, KWallet or another one with the "Secret Service".
//! The keys cross D-Bus as they are, which only programs of the same user can listen to. They could also ask the safe.

use futures_util::StreamExt as _;
use std::collections::HashMap;
use std::time::Duration;
use zbus::{Connection, OwnedObjectPath, OwnedVariant, Proxy, Variant};

/// The usual name, and the one that wakes up KWallet if nobody has the usual one
const NAMES: [&str; 2] = ["org.freedesktop.secrets", "org.kde.secretservicecompat"];
/// Somebody may have to type a password.
const PATIENCE: Duration = Duration::from_secs(90);

/// Session, parameters, the key itself, and what it is
type Secret = (OwnedObjectPath, Vec<u8>, Vec<u8>, String);

struct Safe<'a> {
    bus: &'a Connection,
    name: &'static str,
    service: Proxy<'a>,
    session: OwnedObjectPath,
}

impl<'a> Safe<'a> {
    async fn open(bus: &'a Connection) -> zbus::Result<Self> {
        let first = Self::open_as(bus, NAMES[0]).await;
        match first {
            Err(error) if is_missing(&error) => Self::open_as(bus, NAMES[1]).await,
            other => other,
        }
    }

    async fn open_as(bus: &'a Connection, name: &'static str) -> zbus::Result<Self> {
        let interface = "org.freedesktop.Secret.Service";
        let service = Proxy::new(bus, name, "/org/freedesktop/secrets", interface).await?;
        let (_, session): (OwnedVariant, OwnedObjectPath) =
            service.call("OpenSession", &("plain", Variant::from(""))).await?;
        Ok(Self {
            bus,
            name,
            service,
            session,
        })
    }

    async fn proxy(&self, path: OwnedObjectPath, interface: &'static str) -> zbus::Result<Proxy<'a>> {
        Proxy::new(self.bus, self.name, path, interface).await
    }

    /// Waits for the person, if the safe wants to ask something.
    async fn prompt(&self, path: OwnedObjectPath) -> zbus::Result<Option<OwnedVariant>> {
        if path.as_str() == "/" {
            return Ok(None);
        }
        let prompt = self.proxy(path, "org.freedesktop.Secret.Prompt").await?;
        let mut answers = prompt.receive_signal("Completed").await?;
        prompt.call::<_, _, ()>("Prompt", &("",)).await?;
        let answer = tokio::time::timeout(PATIENCE, answers.next()).await.ok().flatten();
        let Some(answer) = answer else {
            return Err(zbus::Error::Failure("nobody answered".into()));
        };
        let (dismissed, result): (bool, OwnedVariant) = answer.body().deserialize()?;
        if dismissed {
            return Err(zbus::Error::Failure("the safe stays locked".into()));
        }
        Ok(Some(result))
    }

    async fn unlock(&self, paths: &[OwnedObjectPath]) -> zbus::Result<()> {
        if !paths.is_empty() {
            let (_, prompt): (Vec<OwnedObjectPath>, _) = self.service.call("Unlock", &(paths,)).await?;
            self.prompt(prompt).await?;
        }
        Ok(())
    }

    async fn find(&self, attributes: HashMap<&str, &str>) -> zbus::Result<Vec<OwnedObjectPath>> {
        let (mut open, locked): (Vec<OwnedObjectPath>, Vec<OwnedObjectPath>) =
            self.service.call("SearchItems", &(attributes,)).await?;
        self.unlock(&locked).await?;
        open.extend(locked);
        Ok(open)
    }

    /// Where new keys go
    async fn collection(&self) -> zbus::Result<OwnedObjectPath> {
        let found: OwnedObjectPath = self.service.call("ReadAlias", &("default",)).await?;
        if found.as_str() != "/" {
            self.unlock(std::slice::from_ref(&found)).await?;
            return Ok(found);
        }
        let label = HashMap::from([("org.freedesktop.Secret.Collection.Label", Variant::from("Login"))]);
        let (made, prompt): (OwnedObjectPath, _) = self.service.call("CreateCollection", &(label, "default")).await?;
        match self.prompt(prompt).await? {
            Some(made) => OwnedObjectPath::try_from(made),
            None => Ok(made),
        }
    }
}

/// Nobody has this name, and nobody can be started for it.
fn is_missing(error: &zbus::Error) -> bool {
    error.to_string().contains("ServiceUnknown")
}

fn attributes(name: &str) -> HashMap<&str, &str> {
    HashMap::from([("application", "bulkferry"), ("device", name)])
}

/// All keys of Bulkferry. Nothing, if there is no safe or it stays locked.
pub async fn all(bus: &Connection) -> HashMap<String, String> {
    let read = async {
        let safe = Safe::open(bus).await?;
        let mut keys = HashMap::new();
        for path in safe.find(HashMap::from([("application", "bulkferry")])).await? {
            let item = safe.proxy(path, "org.freedesktop.Secret.Item").await?;
            let attributes: HashMap<String, String> = item.get_property("Attributes").await?;
            let ((_, _, key, _),): (Secret,) = item.call("GetSecret", &(&safe.session,)).await?;
            if let (Some(name), Ok(key)) = (attributes.get("device"), String::from_utf8(key)) {
                keys.insert(name.clone(), key);
            }
        }
        zbus::Result::Ok(keys)
    };
    read.await.unwrap_or_default()
}

pub async fn write(bus: &Connection, name: &str, secret: Option<&str>) -> Result<(), String> {
    let write = async {
        let safe = Safe::open(bus).await?;
        let Some(secret) = secret else {
            for path in safe.find(attributes(name)).await? {
                let item = safe.proxy(path, "org.freedesktop.Secret.Item").await?;
                safe.prompt(item.call("Delete", &()).await?).await?;
            }
            return Ok(());
        };
        let collection = safe.collection().await?;
        let collection = safe.proxy(collection, "org.freedesktop.Secret.Collection").await?;
        let about = HashMap::from([
            ("org.freedesktop.Secret.Item.Label", Variant::from("Bulkferry server")),
            (
                "org.freedesktop.Secret.Item.Attributes",
                Variant::from(attributes(name)),
            ),
        ]);
        let secret = (&safe.session, Vec::<u8>::new(), secret.as_bytes(), "text/plain");
        let (_, prompt): (OwnedObjectPath, _) = collection.call("CreateItem", &(about, secret, true)).await?;
        safe.prompt(prompt).await.map(drop)
    };
    write.await.map_err(|error: zbus::Error| match error {
        error if is_missing(&error) => "there is no safe for keys. Install gnome-keyring or KWallet".into(),
        zbus::Error::Failure(why) => why,
        other => other.to_string(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    #[ignore = "needs a safe: dbus-run-session, and gnome-keyring-daemon --unlock"]
    async fn a_key_is_kept_and_removed() {
        let bus = Connection::session().await.unwrap();
        write(&bus, "one", Some("bsd_first")).await.unwrap();
        write(&bus, "one", Some("bsd_second")).await.unwrap();
        write(&bus, "two", Some("bsd_other")).await.unwrap();
        let found = all(&bus).await;
        assert_eq!(found.get("one").map(String::as_str), Some("bsd_second"));
        assert_eq!(found.len(), 2);
        write(&bus, "one", None).await.unwrap();
        write(&bus, "one", None).await.unwrap();
        write(&bus, "two", None).await.unwrap();
        assert!(all(&bus).await.is_empty());
    }
}
