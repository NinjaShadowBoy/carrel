//! Thin binary entrypoint delegating CLI parsing, subcommands, and server startup to `cli`.

mod cli;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    cli::run().await
}
