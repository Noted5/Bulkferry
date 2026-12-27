# 0020: Email

**Status:** decided with the third round of ideas (F12)

## What it is for

- Send a link to people, and warn its owner before it ends. The messages of the server (F11) can go out by email too.
- The warning goes to the owner and not to those who got the link. Only the owner can give a link more time.
- An invitation or a new password does not go out by email. Nobody asked for that, and a link for a new password is as good as the password.

## How it is sent

- **Through an account at an email provider.** Emails straight from a home connection end up in the spam folder or are refused.
- **The library `lettre`** writes the emails and talks to the mail server. It brings five small packages. Names, subjects and long lines in emails have many old rules, and mistakes there open the door for forged emails. Everything around it is ours: which address may be reached, what waits, and what an error means.
- As with the other services, the name of the mail server is looked up once, and only an address on the internet is allowed. A mail server at home needs an extra yes.
- **The password never leaves without encryption,** except inside the home network with that yes.
- Settings are saved only if a real test email goes out. An old password is never sent to another server or name.

## What an email contains

- Never the password of a link. It says that there is one and whom to ask.
- The same words as text and as a simple page. No pictures and nothing else that is loaded, so nobody can see whether it was read.
- Dates in full. "Tomorrow" is wrong for somebody who reads it two days later.
- Everybody gets an email of their own, so nobody sees the addresses of the others. Answers go to the person who sent the link, if they have confirmed their address.

## Against abuse

- Only people with an account send links, on the website. An API key or a connected computer cannot.
- 20 people at once and 100 emails a day for each person.
- An own address counts only with a code that was sent there. So nobody can have warnings sent to a stranger. The code is calculated from the address and the hour, so nothing has to be stored for it.

## What is kept

- An email that waits is encrypted in the database, because the link in it is a secret. After it was sent, the text is deleted.
- The owner of a link sees who got it. The addresses are deleted together with the files of the link.
- If the mail server does not answer, the server tries for one day. A link that ends meanwhile is not sent any more.
- A warning comes one day before the end, and only for links that once had more than two days left. Links that end within two days come in one email. Whoever shortens a link gets no warning about it.
