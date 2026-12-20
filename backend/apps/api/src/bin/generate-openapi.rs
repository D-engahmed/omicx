use std::path::Path;

use omicx_api::ApiDoc;
use utoipa::OpenApi;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let output = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "contracts/openapi/openapi.json".to_owned());

    let document = ApiDoc::openapi();
    let json = serde_json::to_string_pretty(&document)?;

    if let Some(parent) = Path::new(&output).parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent)?;
    }

    std::fs::write(&output, format!("{json}\n"))?;
    eprintln!("wrote OpenAPI contract to {output}");
    Ok(())
}
