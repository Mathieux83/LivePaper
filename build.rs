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
        // OUT_DIR vaut <cible>/<profil>/build/<paquet>-<hash>/out : le
        // dossier du profil est trois niveaux au-dessus. Le déduire ainsi
        // respecte CARGO_TARGET_DIR, contrairement à un chemin
        // « target/<profil> » codé en dur sous le manifeste.
        let out_dir =
            std::path::PathBuf::from(std::env::var_os("OUT_DIR").expect("OUT_DIR absent"));
        let profile_dir = out_dir
            .ancestors()
            .nth(3)
            .expect("arborescence OUT_DIR inattendue")
            .to_path_buf();

        let source = manifest.join("vendor").join("mpv.exe");
        if source.exists() {
            std::fs::create_dir_all(&profile_dir)
                .expect("creation du dossier de sortie de l'executable");
            std::fs::copy(&source, profile_dir.join("mpv.exe"))
                .expect("copie de mpv.exe a cote de l'executable");
        } else {
            println!("cargo:warning=vendor/mpv.exe absent : mpv ne sera pas embarque");
        }
    }
}
