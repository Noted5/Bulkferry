# 0007: Native window on Windows, in the style of Arc

**Status:** the owner chose native on 25 December 2026 and agreed to record this look after opening a sample window.

- **Windows:** WinUI 3 through `windows-reactor`, as in D1, but with Arc's colours, corners, spacing and fonts.
- **macOS:** native AppKit, with Liquid Glass where macOS has it.
- **Linux and the website:** Arc UI v2 itself.

## Measured on Windows 11

Arc's real components in WebView2 were tried first. Medians of 7 to 10 starts. The two pairs were measured with different scripts, so compare only within a pair.

| | Arc in WebView2 | Plain WinUI | | Plain WinUI | WinUI in Arc's style |
| --- | --- | --- | --- | --- | --- |
| Window with content | 546 to 580 ms | 359 ms | | 344 ms | 340 ms |
| Private memory while open | 180 MB | 85 MB | | 85 MB | 88 MB |
| Closes in | 0.2 s | 0.1 s | | 0.1 s | 0.1 s |
| Program size | 3.5 MB | 2.8 MB | | 2.8 MB | 3.0 MB and fonts |

## The look

- **Size:** 440 x 600 instead of square. The owner lifted the square rule.
- **Fonts:** Geist for titles, Inter for everything else, both under the SIL Open Font License. The files lie next to the program and are not installed in Windows. Other scripts fall back to the Windows fonts.
- **Colours:** Arc's light and dark values, converted once to normal RGB.
- **Switcher:** our own part made of normal buttons. A raised plate springs to the chosen option, see [0010](0010-movement.md). Arrow keys work.
- No Arc code is used on Windows, only its published design values.

## Rules for M2

- Windows does not repaint a reused button when its colours change. A new screen or theme therefore gets new controls.
- Turn all movement off when Windows animations are off.
- Use the complete official font files. The test used Latin letters only.
- Give buttons a real "selected" and "on" state for screen readers. The test puts it in the name.
- Check high contrast mode, and move the keyboard focus on every new screen.

## Not tested

High contrast, a real screen reader, display scaling above 100 %, and dropping real files by hand.
