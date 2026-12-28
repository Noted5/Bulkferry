#[path = "../../assets/resources.rs"]
mod resources;

fn main() {
    resources::add_resources("bulkferry-agent.exe", "Bulkferry", Some(resources::MODERN));
}
