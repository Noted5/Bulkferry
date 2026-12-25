//! Shared building blocks without any user interface or network code.

/// Name shown to people.
pub const PRODUCT_NAME: &str = "BulkShare";

/// Version of this build, the same for every BulkShare program.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
