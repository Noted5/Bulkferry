//! On Windows 11 nobody would notice that the window no longer starts on Windows 10.
#![cfg(windows)]

use std::collections::BTreeMap;

/// Number at a place in the file.
fn number(file: &[u8], at: usize) -> usize {
    u32::from_le_bytes(file[at..at + 4].try_into().unwrap()) as usize
}

fn name(file: &[u8], at: usize) -> String {
    let end = file[at..].iter().position(|byte| *byte == 0).unwrap();
    String::from_utf8_lossy(&file[at..at + end]).into_owned()
}

/// Functions by library, from one of the two import tables of a 64-bit program.
fn imports(file: &[u8], table: usize, entry: usize, library: usize, names: usize) -> BTreeMap<String, Vec<String>> {
    let header = number(file, 60) + 24;
    let sections = header + (number(file, header - 4) & 0xffff);
    let count = number(file, header - 18) & 0xffff;
    let place = |address: usize| {
        let section = (0..count).map(|index| sections + index * 40).find(|section| {
            let start = number(file, section + 12);
            (start..start + number(file, section + 16)).contains(&address)
        });
        let section = section.expect("an address inside the file");
        address - number(file, section + 12) + number(file, section + 20)
    };
    let mut found = BTreeMap::<_, Vec<_>>::new();
    let table = number(file, header + 112 + table * 8);
    if table == 0 {
        return found;
    }
    for at in (place(table)..).step_by(entry) {
        if number(file, at + library) == 0 {
            return found;
        }
        let functions = found.entry(name(file, place(number(file, at + library)))).or_default();
        for at in (place(number(file, at + names))..).step_by(8) {
            // The highest bit means a number in place of a name.
            match (number(file, at), number(file, at + 4)) {
                (0, 0) => break,
                (address, 0) => functions.push(name(file, place(address) + 2)),
                _ => {}
            }
        }
    }
    found
}

#[test]
fn starts_without_functions_of_windows_11() {
    let file = std::fs::read(env!("CARGO_BIN_EXE_bulkferry-ui")).unwrap();
    let at_start = imports(&file, 1, 20, 12, 0);
    let when_used = imports(&file, 13, 32, 4, 16);
    assert!(at_start.len() > 5, "{at_start:?}");
    for function in ["TryCreatePackageDependency", "AddPackageDependency"] {
        let has = |imports: &BTreeMap<String, Vec<String>>| imports.values().flatten().any(|name| name == function);
        assert!(!has(&at_start), "{function} is needed at the start");
        assert!(has(&when_used), "{function} is not found, so this test checks nothing");
    }
    // A fresh Windows does not have this one.
    assert!(
        !at_start
            .keys()
            .any(|library| library.to_lowercase().starts_with("vcruntime"))
    );
}
