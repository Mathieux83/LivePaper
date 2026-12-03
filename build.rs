fn main() {
    #[cfg(windows)]
    {
        let mut res = winres::WindowsResource::new();
        res.set_icon("assets/icon.ico");
        res.set("ProductName", "LivePaper");
        res.set("FileDescription", "Fond d'écran vidéo et animé");
        res.set("OriginalFilename", "livepaper.exe");
        res.compile().expect("compilation des ressources Windows");

        println!("cargo:rerun-if-changed=vendor/mpv.exe");

        let manifest = std::path::PathBuf::from(
            std::env::var_os("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR absent"),
        );
        let profile = std::env::var_os("PROFILE").expect("PROFILE absent");
        let target_dir = manifest.join("target").join(profile);

        let source = manifest.join("vendor").join("mpv.exe");
        if source.exists() {
            std::fs::copy(&source, target_dir.join("mpv.exe"))
                .expect("copie de mpv.exe a cote de l'executable");
        } else {
            println!("cargo:warning=vendor/mpv.exe absent : mpv ne sera pas embarque");
        }
    }
}
