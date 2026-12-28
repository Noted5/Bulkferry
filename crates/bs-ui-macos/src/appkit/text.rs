//! Words and symbols, in the fonts of macOS

use super::parts::rect;
use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_app_kit::*;
use objc2_foundation::*;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Font {
    Title,
    Label,
    Strong,
    Body,
    Small,
    Letter(f64),
}

pub fn font(font: Font) -> Retained<NSFont> {
    // SAFETY: numbers that never change.
    let (bold, semibold, medium, regular) = unsafe {
        (
            NSFontWeightBold,
            NSFontWeightSemibold,
            NSFontWeightMedium,
            NSFontWeightRegular,
        )
    };
    let (size, weight) = match font {
        Font::Title => (24.0, bold),
        Font::Label => (13.0, semibold),
        Font::Strong => (13.0, medium),
        Font::Body => (13.0, regular),
        Font::Small => (11.0, regular),
        Font::Letter(size) => (size, semibold),
    };
    NSFont::systemFontOfSize_weight(size, weight)
}

/// With `wrap`, long words get more lines. Otherwise the middle is left out, because the end of a name says what it is.
pub fn words(main: MainThreadMarker, text: &str, kind: Font, wrap: bool) -> Retained<NSTextField> {
    let text = NSString::from_str(text);
    let label = if wrap {
        NSTextField::wrappingLabelWithString(&text, main)
    } else {
        NSTextField::labelWithString(&text, main)
    };
    label.setSelectable(false);
    label.setFont(Some(&font(kind)));
    if !wrap {
        label.setLineBreakMode(NSLineBreakMode::ByTruncatingMiddle);
    }
    label
}

/// Setting the same words again would throw away what is selected.
pub fn set(label: &NSTextField, text: &str) {
    let text = NSString::from_str(text);
    if *label.stringValue() != *text {
        label.setStringValue(&text);
    }
}

pub fn height(label: &NSTextField, width: f64) -> f64 {
    let Some(cell) = label.cell() else { return 0.0 };
    cell.cellSizeForBounds(rect(0.0, 0.0, width + 4.0, 100_000.0))
        .height
        .ceil()
}

pub fn symbol(name: &str, size: f64, weight: NSFontWeight) -> Option<Retained<NSImage>> {
    let image = NSImage::imageWithSystemSymbolName_accessibilityDescription(&NSString::from_str(name), None)?;
    let look = NSImageSymbolConfiguration::configurationWithPointSize_weight(size, weight);
    image.imageWithSymbolConfiguration(&look)
}
