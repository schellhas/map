//! Shader sources: each module is the shared `common.wgsl` plus its own file.

const COMMON: &str = include_str!("../shaders/common.wgsl");
const SPHERE: &str = include_str!("../shaders/sphere.wgsl");
const DATA: &str = include_str!("../shaders/data.wgsl");
/// Interface shapes; needs nothing from `common.wgsl`.
pub const UI: &str = include_str!("../shaders/ui.wgsl");
/// Map label text; needs nothing from `common.wgsl`.
pub const TEXT: &str = include_str!("../shaders/text.wgsl");

fn with_common(body: &str) -> String {
    format!("{COMMON}\n{body}")
}

/// Background and grid overlay.
pub fn sphere() -> String {
    with_common(SPHERE)
}

/// Map data meshes.
pub fn data() -> String {
    with_common(DATA)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn validate(label: &str, source: &str) {
        let module = naga::front::wgsl::parse_str(source)
            .unwrap_or_else(|e| panic!("{label}: {}", e.emit_to_string(source)));
        naga::valid::Validator::new(
            naga::valid::ValidationFlags::all(),
            naga::valid::Capabilities::all(),
        )
        .validate(&module)
        .unwrap_or_else(|e| panic!("{label}: {e:?}"));
    }

    #[test]
    fn every_shader_parses_and_validates() {
        validate("sphere", &sphere());
        validate("data", &data());
        validate("ui", UI);
        validate("text", TEXT);
    }
}
