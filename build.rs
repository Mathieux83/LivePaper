fn main() {
    #[cfg(windows)]
    {
        let mut res = winres::WindowsResource::new();
        res.set_icon("assets/icon.ico");
        res.set("ProductName", "LivePaper");
        res.set("FileDescription", "Fond d'écran vidéo et animé");
        res.set("OriginalFilename", "livepaper.exe");
        res.compile().expect("compilation des ressources Windows");
    }
}
