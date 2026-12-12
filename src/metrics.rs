use prometheus::{Registry, TextEncoder};

pub fn render(registry: &Registry) -> String {
    TextEncoder::new()
        .encode_to_string(&registry.gather())
        .expect("the metrics encode as text")
}
