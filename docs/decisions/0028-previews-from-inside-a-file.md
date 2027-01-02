# 0028: Previews of camera, Photoshop and Illustrator files

**Status:** decided while building F49 for version 1.2

Visitors want to see these files before they load 40 MB. No browser can show them, and the server never opens what strangers send. It should stay like that.

## Decision

The browser of the visitor takes out the finished picture that the program or the camera has put into the file. `web/apps/server/src/share/inside.ts` does it, without a library.

- **Camera files:** they contain at least one JPEG. The page reads the lists in the file, asks the server only for that piece, and takes the smallest one with at least 1,600 pixels. If the maker hides its place in notes of its own, the page searches the first 4 MB. The camera file also says how the picture has to be turned.
- **Photoshop:** the file ends with the finished picture, line by line. The page unpacks it and makes it smaller. If somebody switched off "Maximize Compatibility", there is none.
- **Illustrator:** almost every file is a PDF inside.
- **HEIC:** only Safari can show it. Free decoders are large C libraries, or have licences that do not fit.
- The browser of the sender makes the small pictures for the gallery in the same way. For encrypted links it does not, as before.

## Limits

- Colours of Photoshop are converted simply, without the profile in the file. Colours for printing look stronger than in Photoshop.
- No preview above 300 million pixels or 300 MB of picture data, because a tiny file can claim to be huge.
- Developing the sensor data itself is not possible this way. A camera file without a JPEG inside has no preview.
- The list of endings has only what was tested with a real file: CR2, CR3, NEF, ARW, RAF, ORF, RW2, RWL, PEF, SRW and DNG.

## Not chosen

- **A library such as LibRaw in WebAssembly:** more than 1 MB for every visitor, and it would need the whole file.
- **A converter on the server:** it would open the files of strangers there.
