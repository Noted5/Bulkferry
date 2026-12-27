# 0013: The app and the server together

**Status:** decided while building M5

## How a computer gets its key

The website shows a code that works once, for 10 minutes. The app exchanges it for a key of its own, which can be removed on the website at any time. The key lies in the credential store of Windows. It can do what its account can do with links, but never anything of an admin, and it cannot change the account.

The specification also allows an approval on the website instead of a code. One way is enough, so only the code exists.

## Home first, but only the right server

The app tries the address at home first. An upload from home then runs at the speed of the home network, and nothing goes through a tunnel. Links still carry the public address.

An address such as `http://192.168.1.10:8080` exists in many networks, and without encryption anybody can sit there. So the app never sends its key to a plain address before the server there has **proven that it knows the key**: the app sends a random question, and the server answers with a keyed hash of the question and its own address. Two details matter:

- The answer contains the address that was asked, so it is of no use at another one.
- The server answers only if the question comes straight from the home network, without a proxy or tunnel. Otherwise a stranger could pass the question on to the real server.

The app refuses `http://` addresses on the internet completely.

This does not protect against somebody who listens in the home network. That is the limit of plain HTTP at home, see [0006](0006-plain-http-on-the-lan.md).

## News by waiting, not by a stream

The specification asks for live events. The app asks `POST /device/wait` instead, and the server answers when something is new, at the latest after 50 seconds. This works through every proxy and tunnel, also where Server-Sent Events do not get through. The answer is always the whole state, so nothing can get lost between two questions. For an idle computer that is one small question every 50 seconds.

## Files from the website go through the normal door

An offer from the website is saved by the same code as one from a neighbour: the same question, the same checks of names, hidden part files, notes for resuming, and the mark for foreign files. Nobody can trust such a sender, because a name on a server is no device.

- **The question comes first.** The browser can upload only after somebody at the computer has said yes, and only the files that were chosen there.
- The computer loads pieces of 8 MiB, each with its hash.
- The files leave the server as soon as the computer has them.
- Everybody with an account sees the computers of the others that take files right now, as in a local network. "Offline" in the app hides a computer.

The files travel twice, first to the server and then to the computer. Loading while the upload is still running would be faster, but a lot more complicated.

## Uploads

Parts, sizes and retries work as on the website. An upload survives a lost connection, a restart of the server and a restart of the app. If a file has changed meanwhile, the upload stops and says so, because half of an old and half of a new file help nobody.

## Fixed addresses in the compose files

The server believes only its own proxy what that says about visitors. So the proxy has a fixed address, outside of the range that Docker hands out. Trusting the whole Docker network would have included its gateway, through which computers at home arrive.
