#[path = "../../assets/resources.rs"]
mod resources;

fn main() {
    resources::add_resources("bs-cli.exe", "BulkShare command line", None);
}
