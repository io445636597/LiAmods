fn main() {
    println!("cargo:rerun-if-changed=resources/avatars");
    let mut entries = Vec::new();
    for game in std::fs::read_dir("resources/avatars").unwrap() {
        let game = game.unwrap();
        if !game.path().is_dir() {
            continue;
        }
        for file in std::fs::read_dir(game.path()).unwrap() {
            let path = file.unwrap().path();
            if path.extension().is_some_and(|ext| ext == "webp") {
                let game = game.file_name().into_string().unwrap();
                let name = path.file_stem().unwrap().to_str().unwrap();
                entries.push(format!(
                    r#"("{game}/{name}", include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/resources/avatars/{game}/{name}.webp")).as_slice())"#
                ));
            }
        }
    }
    entries.sort();
    let out = std::path::PathBuf::from(std::env::var_os("OUT_DIR").unwrap());
    std::fs::write(
        out.join("avatars.rs"),
        format!("&[{}]", entries.join(",\n")),
    )
    .unwrap();

    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        println!("cargo::rerun-if-changed=resources/lia.ico");
        println!("cargo::rerun-if-changed=resources/lia.rc");
        embed_resource::compile(
            "resources/lia.rc",
            embed_resource::ParamsIncludeDirs(["resources"]),
        )
        .manifest_required()
        .unwrap();
    }
}
