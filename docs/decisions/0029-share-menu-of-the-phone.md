# 0029: Share menu of the phone

**Status:** decided while building F9 for version 1.2

Somebody who shares photos in any app on Android can choose Bulkferry, and the upload page opens with them. For this, the website can be installed as an app. Only Chrome and its relatives on Android can do that, and only over HTTPS. iPhones and Firefox cannot, so nobody sees the hint there.

## The files never go through the server for this

Android hands the files to the website as a form. A small helper in the browser (a service worker for `/shared` only) takes it, so the server never sees it. The upload page opens at once, and the person still chooses password, end date and all the rest there.

## Piece by piece instead of `formData()`

All guides let the browser read the whole form. Measured in Chrome 159:

| | 1 GB | 2.5 GB |
| --- | --- | --- |
| `request.formData()` | 1.3 GB of memory, and the file comes out **empty, without an error** | 3.1 GB of memory, and empty too |
| Read piece by piece into the storage of the browser (OPFS) | 0.12 GB of memory, complete | 0.12 GB of memory, complete |

So `incoming/receive.ts` reads the form itself. The price: the phone needs free storage of the same size for a while, and taking over 1.5 GB took 37 seconds on a tablet. Larger portions did not make it faster, because Android hands the files over at that speed.

## Order on the shelf

- Every share has its own folder, and whoever works with it holds a lock with its name. So a second tab cannot clear away what the first one is uploading.
- Files wait for one hour, for example until somebody has signed in.
- They are deleted after the upload, after signing out, and when nobody holds them any more.

## If the helper is missing

After somebody has cleared the browser, the form goes to the server. It does not read the files and sends the browser to the upload page, which says that they did not arrive, and brings the helper back. This address is the only one that takes a form from anywhere, because it changes nothing.

## Not chosen

- **An own app for Android:** a second program to build, sign and update, for one entry in a menu.
- **Uploading at once,** without the page: nobody could choose anything, and the phone ends helpers after a few minutes.
