#[path = "../../assets/resources.rs"]
mod resources;

fn main() {
    resources::add_resources("bf-cli.exe", "Bulkferry command line", None);
}
