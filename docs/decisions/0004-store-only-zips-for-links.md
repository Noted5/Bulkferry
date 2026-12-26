# 0004: Zips for links are not compressed

**Status:** accepted by the owner on 26 December 2026, built in M3

The spec asks for three things that do not fit together: zips that are streamed without a temporary file, fast Deflate for some file types, and a size that is known before the upload starts. The size is needed for the reserved space, the estimated time, resuming and the "correct total size" of zip downloads. With Deflate the size is only known at the end.

**Decision:** zips for links and zip downloads only store the files. The size can then be calculated exactly, and a resumed upload can start in the middle. Transfers between two PCs may still use Deflate, because the receiver does not need the exact size.

**Cost:** text, documents and similar files upload at full size. Photos, videos, audio and archives do not shrink anyway.
