# 0015: Ways to sign in, a way back in, and the look of the website

**Status:** decided after the owner's first days with a real server

## Passkeys

The first version asked for the name before it offered a passkey, and a passkey counted as a second step as soon as it was added. The owner typed another name, got no helpful answer, and could not get in with the password either.

- **Nobody has to enter a name.** The browser is told to store the passkey together with the account (`residentKey: required`), and shows what it has. Many browsers also offer it right in the field for the name. A name is used only if it fits, for old security keys that cannot store accounts.
- **A passkey protects the password only after it has worked once.** Until then, the password alone still signs in. So a passkey that was saved in the wrong place locks nobody out.
- If the server does not know a passkey, it tells the browser, and password managers that can do so forget it.

## A way back in

| Who | How |
| --- | --- |
| Member | An admin makes a link under Settings, People. It works once, for 24 hours. The admin never learns the password |
| Admin | "I cannot sign in" writes a code into the log of the container, next to the names of the admins. It works for 15 minutes. Whoever can read this log owns the server anyway, as with the first setup |
| Admin, without the website | `reset-admin` in the container, as before |

All of them also remove passkeys, the authenticator app and open sessions, because these may be what was lost. Asking for a code again shows the same one, so a stranger cannot make the code of an admin worthless. The log on the website never shows it.

## Other services

- **One standard for all: OpenID Connect.** Google, Discord, Microsoft, Pocket ID, Authentik, Keycloak and GitLab speak it, so nothing is written for one of them alone. Only the names of the rights differ at Discord. GitHub does not speak it for signing in, so it is missing.
- **The server asks only who somebody is** and what they are called, not for the email address.
- **Strangers get no account** unless the admin switches that on for the service. An account made like this is never an admin.
- **Names and passwords always go on working,** so a service that is down locks nobody out.
- The answer comes straight from the service over HTTPS, and a secret that never leaves the server (PKCE) proves who asked. So the signature of the token does not have to be checked, as the standard allows for this way.
- The way back works once, for 10 minutes, and only in the browser that began.

## Look

- **The panel glides when the tab changes.** Before, only its height did. The width of 300 pixels and the place on the page changed within one picture, which looked like a jump. Now all of it follows the same spring, and each page keeps its own width meanwhile, so no line breaks anew. The dock answers before the new page is ready, and a page that was open before shows its old content at once.
- **The page and the menu bar can stand left, in the middle or right** on screens from 1000 pixels. The server puts this into the page, so nothing moves while it loads.
- **A note of up to 300 characters** stands at the bottom of every page. It is plain text.
- **The theme of the admin counts until somebody chooses one.** "System" is a choice too, and was not before.

## Smooth corners in the app

Windows only knows circles. Four small drawings lie over the corners of panels and buttons: the colour around them outside of the curve, and the thin line along it. The curve is that of the website ([0012](0012-website.md)). Fields and the switcher stay round, because Windows draws their focus frame itself. The window opens as fast as before and needs about 4 MB more while it is open.
