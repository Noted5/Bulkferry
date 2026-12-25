# 0010: Movement in the Windows app

**Status:** decided while building M2, after the owner's guidelines: movement has a purpose, follows physical laws, and takes a time that fits the size.

## What moves, and what it says

| What | Movement | Time | Says |
| --- | --- | --- | --- |
| Page opened from the main screen: text, QR code, history, files, offers, transfers | Pops up: it grows from 90 % to its size while the main screen fades. It shrinks a little when it is closed | 260 ms | It lies over the main screen |
| Settings, and every page behind another one | The old page fades out while the new one fades in and glides a few pixels to its place: from the right when it lies deeper, from the left on the way back | 130 ms for the fading, about 330 ms for the way | Where you are |
| Switcher, on and off | Spring: a little past the place, then back. A longer way takes longer and swings further | 240 to 300 ms with the start | What you have switched |
| Rows, people, fields | The others make room, the new one comes in | 220 ms | What is new |
| Progress bar | Follows the numbers at an even pace | as long as the transfer | How far it is |
| Finish mark | Lands with weight: 112 %, 97 %, 100 % | 370 ms | It is done |
| Mark of a failure | A short shake | 360 ms | It is not done |
| Arrow in the drop area | Lifts on a spring while files are above the window | 200 ms | They can be dropped here |
| Sign on the empty page of people nearby | Breathes slowly | while it is there | Still looking |

Nothing else moves. Hover, press and focus change at once. While a page slides in, its rows do not move on their own.

## How

Windows moves the parts itself (implicit transitions of WinUI). They have no springs and no curves of their own, so [`motion.rs`](../../crates/bs-ui-windows/src/motion.rs) plays phases: first past the target, then back to it. Real springs exist in the layer below, but the libraries used here do not reach it for WinUI, and the difference cannot be seen in movements this short.

Everything was filmed at 100 pictures per second. What did not work:

- `AddDelete`, for new rows, waits for half a second before it shows anything.
- A transition for the progress bar starts slowly again with every number, so the bar went in jerks. Now a small step every 30 ms leads it, and only while the bar has at least one pixel to go.

## Pages

The owner chose the difference between popping up and sliding. They found the first two versions of the page change odd or jittery, and the reasons can be seen in the films:

- `Entrance` and `Content`, the transitions of Windows for pages, come up from below. In this app nothing lies below.
- Phases, as for the springs, start slowly, and between two pages the window was empty for 30 to 160 ms.

Now a sliding page gets one push, and `Reposition` of Windows moves it all the way: it starts fast and slows down gently. The push comes when Windows has laid out the page, not after a guessed time. Movement and fading need a part each, because Windows drops the fading of a part that it moves. The old page stays below until the new one can be seen. It takes no clicks and is removed after 450 ms.

A page that pops up does not bounce. That was tried too, and it halted for about 80 ms at its largest point, which looks like a hitch on something so large.

If animations are switched off in Windows, nothing moves.
