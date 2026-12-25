//! Paths from a stranger. An accepted path always stays inside the chosen folder.
#![no_main]

use bs_core::filename::SafePath;
use std::path::{Component, Path};

libfuzzer_sys::fuzz_target!(|wire: &str| {
    let Ok(path) = SafePath::parse(wire) else { return };
    assert!(!path.parts().is_empty());
    for part in path.parts() {
        assert!(!part.is_empty() && part.len() <= 255);
        assert!(!part.contains(['/', '\\', ':', '\0', '<', '>', '"', '|', '?', '*']));
        assert!(!part.chars().any(char::is_control));
        assert!(!part.ends_with(['.', ' ']));
        let components: Vec<_> = Path::new(part).components().collect();
        assert!(matches!(components[..], [Component::Normal(_)]));
    }
    // Cleaning a clean path changes nothing.
    assert_eq!(SafePath::parse(&path.parts().join("/")).unwrap().parts(), path.parts());
});
