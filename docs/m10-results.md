# M10: results for version 1.2

What is in version 1.2, and how it was tested. Steps 1 and 2 are in [the plan](plan.md) and in [experiment 8](experiments/08-iroh.md).

## Step 3: more previews (F49)

Tested on 1 and 2 January 2027 with real files of others, which are not part of the project.

| Files | Result |
| --- | --- |
| 23 camera files: Canon, Nikon, Sony, Fujifilm, Olympus, Panasonic, Pentax, Leica, Samsung, Ricoh, DJI, LG | 22 show a picture, all of them upright. The DNG of an LG phone has none inside, and the page says so |
| What a visitor loads for that | 0.4 to 1.5 MB for most of them, at most 6 MB, of files with 5 to 41 MB |
| 26 Photoshop files: RGB, CMYK, Lab, grey, indexed, black and white, with 8, 16 and 32 bits | 25 show a picture. One with separate channels says that it cannot |
| Colours | The same as in the library Pillow for every pixel in RGB, CMYK, grey and indexed files with 8 bits. In black and white, Pillow has them reversed, and the small picture of Photoshop inside the file agrees with us |
| 2 Illustrator files | Open as a PDF. On phones in a new tab, like every PDF |
| 2 HEIC files | Show in the engine of Safari 27.3 on a Mac. Chrome says that only Safari can do it |
| The same files in an encrypted link | The same results in Chrome |
| 39,000 damaged files | No crash, no endless work. At most 0.7 seconds and 210 MB |
| A Photoshop file with 99 million pixels, 297 MB | 0.7 seconds of work, and the page is never busy for more than 40 ms |

Found on the way: in an encrypted link, the preview after a PDF took 5 seconds, because the helper also waited for the window of the PDF. Repaired.

On an Android tablet (Android 17, Chrome 159): ten of the files, in a normal and in an encrypted link. All show, each in less than a second, and HEIC says that only Safari can do it.

**Not tested:** an iPhone in the hand, encrypted links in Safari with these files, and Firefox.

## Step 4: share menu of the phone (F9)

Tested on 2 January 2027 on a real Samsung tablet with Android 17 and Chrome 159, connected to a test server by cable.

| What | Result |
| --- | --- |
| Install from the hint on the upload page | Works. Android lists the app for files of every type |
| Share two pictures and a film of 1.5 GB from "My Files" | All three become a link, with the same checksums as on the tablet |
| Taking them over | 37 seconds, with a display of the progress. All processes of Chrome together needed about 40 MB more memory for it |
| Another app in front for 10 seconds meanwhile | It goes on |
| Afterwards | The copies are deleted |
| A share without readable files | The page says that they did not arrive |

In Chrome on the PC, as tests that always run: sharing before signing in, a second share, signing out, a missing helper, names with special letters, and a form that is cut at any place.

**Not tested:** a phone with too little storage, a phone by another maker, Samsung Internet and Edge, and a real server over HTTPS.

**Known:** whoever shares something while an upload is running in the app interrupts that upload. Chrome opens the page anew for every share.

## Step 5: shared rooms (F25)

Tested on 2 January 2027 on one PC, with three separate browsers. One of them had the size of a phone. [How rooms work](decisions/0030-shared-rooms.md)

| What | Result |
| --- | --- |
| Three people add files of 600, 500 and 400 MB at the same time | All three are there for everybody after 7 seconds, without a reload |
| Then each of them loads the file of another person | The checksums match |
| A file is deleted, the room is changed, gets another password, or is closed | Everybody in the room sees it at once. A download that is running stops when the room is closed |
| Two people bring a file with the same name | Both stay. In the zip, the second one is called `IMG_1 (2).bin` |
| An upload that broke off | Goes on after the same file is chosen again, and the others see it |
| A file that waits for the virus scanner, or has a virus | Nobody can load it, alone or in the zip |
| A room with 5,000 files | The page is there after 0.4 seconds. While somebody adds a file, the list is sent only when it changes |

**Not tested:** real phones, Safari and Firefox, a real server over HTTPS, and more than three people at once.

## From 1.1 to 1.2

Tested on 2 January 2027.

- **Server:** data of 1.1.0 was opened with 1.2, after 1.1.0 was killed in the middle. The session, links, a password, an API key, a connected computer, the settings and the content of a file were still there, and a shared room could be made at once. A backup from 1.1.0 can be restored in 1.2. The other way round, 1.1.0 refuses the newer database and says so.
- **App:** 200 MB went from 1.1.0 to 1.2 and back, unchanged. Its code is the same as in 1.1.0, except for `zbus` on Linux and the two repairs below.
- **First start:** the finished setup was tried on a clean Windows 10 before publishing, and two old bugs showed up. With the power cut two seconds after the first start, `device.crt` was full of zeros and the app never started again. With the repair, the same cut leaves the identity whole, and the app starts with Windows. The window stayed away if only the small library for Windows 10 was missing, because the agent ignored the second order to open it. With the repair, it opens about one second after the library is there, twice out of two.
- **Updates:** the update to 1.2 itself can only be tried once it is published.
