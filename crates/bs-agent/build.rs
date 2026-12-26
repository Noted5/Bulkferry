#[path = "../../assets/resources.rs"]
mod resources;

fn main() {
    resources::add_resources("bulkshare-agent.exe", "BulkShare", Some(resources::MODERN));
}
