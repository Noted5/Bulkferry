# 0026: Phones with LocalSend

**Status:** decided while building F26 for version 1.1

LocalSend is a free app for phones and computers. Bulkferry speaks its public [protocol, version 2.2](https://github.com/localsend/protocol), so phones can send and receive at home without an app of our own. The code is written from that description. Nothing was copied from LocalSend.

## The same door as everybody else

Files from LocalSend become a normal offer. So the question, safe names, free space, "keep both", folders, history and notifications need no second version. A single text is shown as a text, and never opened.

## Who is it?

LocalSend devices have a certificate too, and name themselves by its fingerprint. That is exactly our device ID, so "known", "trusted" and "blocked" work for them.

- Bulkferry sends only over TLS, and only if the certificate belongs to the device that was chosen.
- Older versions of LocalSend send without showing their certificate. They can send files here, but always count as new. Nobody can trust them, because nobody could tell them apart.
- Devices where encryption was switched off do not appear.

## Our name stays private

LocalSend announces the name of a device to the whole network, readable for everybody. Bulkferry has never done that. Its announcement says only "Bulkferry", and the real name is given over the encrypted connection afterwards. Current versions of LocalSend show that one.

Two Bulkferry devices do not show each other a second time: the announcement says what it is, and they already know each other through our own protocol.

## Only while it is needed

- An idle Bulkferry only listens. It looks for phones while a window is open or files wait for a device, once at the start and then every 10 seconds.
- LocalSend has no goodbye. A device that does not answer twice in a row disappears from the list.
- It works while Bulkferry is online, because the answer of a phone is a connection to this computer.

## One program per computer

Both programs use port 53317. If LocalSend runs already, Bulkferry says so in the settings and goes on without this feature. The other way round, LocalSend cannot receive while Bulkferry has the port. That is why there is a switch, and why its text says it.

## What LocalSend cannot do

| Missing | What happens |
| --- | --- |
| Going on after a lost connection | The transfer ends with an error, and can be sent again |
| A zip of unknown size | The zip is made twice, the first time only to count its bytes |
| Empty folders | They are left out |
| A PIN of the receiver | Bulkferry asks to switch it off there. A field for it can come if somebody needs it |
| Connection check, waking, pictures of people | Only between two Bulkferry devices |

No new library is needed. `hyper` was there for the page for guests, and now also makes requests.
