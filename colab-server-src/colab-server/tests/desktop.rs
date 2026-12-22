//! Headless end-to-end test of the desktop: a real `cs serve` plus the real `Desktop` driven frame
//! by frame (no window needed). One test function, because it sets process-wide environment.
#![cfg(all(feature = "desktop", unix))]

use colab_server::client::api::Api;
use colab_server::desktop::testing::{Action, AppKind};
use colab_server::desktop::{Desktop, Options};
use eframe::egui;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::time::{Duration, Instant};

const TOKEN: &str = "desktop-test-token-0123456789";

struct Server(Child);
impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn free_port() -> u16 {
    std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port()
}

fn start_server(root: &Path, port: u16) -> Server {
    let child = Command::new(env!("CARGO_BIN_EXE_cs"))
        .args(["serve", "--tunnel", "none", "--platform", "generic", "--token", TOKEN, "--port", &port.to_string(), "--root"])
        .arg(root)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("start cs serve");
    for _ in 0..100 {
        if std::net::TcpStream::connect(("127.0.0.1", port)).is_ok() {
            return Server(child);
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    panic!("server did not start");
}

struct Rig {
    ctx: egui::Context,
    d: Desktop,
}

impl Rig {
    fn frame(&mut self) {
        let input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(1280.0, 800.0))), ..Default::default() };
        let d = &mut self.d;
        let mut out = self.ctx.run_ui(input, |ui| d.show(ui));
        out.textures_delta.clear(); // nothing is painted in the test
        drop(out);
    }

    /// Run frames until `cond` holds (panics with `what` after 20 s).
    fn until(&mut self, what: &str, cond: impl Fn(&Desktop) -> bool) {
        let end = Instant::now() + Duration::from_secs(20);
        loop {
            self.frame();
            if cond(&self.d) {
                return;
            }
            if Instant::now() > end {
                panic!("timed out waiting for: {what}; toasts = {:?}", self.d.t_toasts());
            }
            std::thread::sleep(Duration::from_millis(25));
        }
    }

    fn act(&mut self, a: Action) {
        self.d.act(a);
    }

    /// Wait until the explorer has finished loading and holds (or lacks) `name`.
    fn listed(&mut self, name: &str, present: bool) {
        let n = name.to_string();
        self.until(&format!("{name} present={present}"), move |d| d.t_explorer().is_some_and(|(_, _, names, loading)| !loading && names.contains(&n) == present));
    }

    fn go(&mut self, path: &str) {
        let (win, ..) = self.d.t_explorer().unwrap();
        self.act(Action::Navigate { win, path: path.into(), record: true });
        let p = path.to_string();
        self.until(&format!("explorer at {p}"), move |d| d.t_explorer().is_some_and(|(_, cur, _, loading)| cur == p && !loading));
    }
}

fn read(p: &Path) -> String {
    std::fs::read_to_string(p).unwrap()
}

#[test]
fn desktop_end_to_end() {
    let tmp = std::env::temp_dir().join(format!("cs-desktop-test-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    let (root, home) = (tmp.join("root"), tmp.join("home"));
    std::fs::create_dir_all(root.join("data")).unwrap();
    std::fs::create_dir_all(&home).unwrap();
    std::fs::write(root.join("notes.txt"), "hello colab").unwrap();
    // a small tar.gz to extract
    let stage = tmp.join("stage");
    std::fs::create_dir_all(stage.join("proj/src")).unwrap();
    std::fs::write(stage.join("proj/src/main.py"), "print(1)\n").unwrap();
    assert!(Command::new("tar").args(["czf"]).arg(root.join("data/bundle.tar.gz")).arg("-C").arg(&stage).arg("proj").status().unwrap().success());

    let port = free_port();
    let url = format!("http://127.0.0.1:{port}");
    let _srv = start_server(&root, port);
    // SAFETY: this is the only test in the binary, so nothing else reads the environment concurrently.
    unsafe {
        std::env::set_var("CS_URL", &url);
        std::env::set_var("CS_TOKEN", TOKEN);
        std::env::set_var("HOME", &home);
        std::env::set_var("XDG_CONFIG_HOME", home.join(".config"));
        std::env::remove_var("XDG_DOWNLOAD_DIR");
        std::env::remove_var("XDG_PICTURES_DIR");
    }
    colab_server::init_tls();
    let api = Api::new(&url, TOKEN).unwrap();
    let rt = Arc::new(tokio::runtime::Runtime::new().unwrap());
    let ctx = egui::Context::default();
    let d = Desktop::new(&ctx, rt.clone(), Options { open: vec!["explorer".into()], shot: None });
    let mut r = Rig { ctx, d };

    // ---- connect and list
    r.until("online", |d| d.t_online());
    r.listed("notes.txt", true);
    r.listed("data", true);

    // ---- create folder / file
    r.act(Action::NewFolder { dir: "/".into(), name: "docs".into() });
    r.listed("docs", true);
    r.go("/docs");
    r.act(Action::NewFile { dir: "/docs".into(), name: "a.txt".into() });
    r.listed("a.txt", true);
    // creating something that exists must fail and say so
    r.act(Action::NewFile { dir: "/docs".into(), name: "a.txt".into() });
    r.until("exists toast", |d| d.t_toasts().iter().any(|t| t.contains("already exists")));

    // ---- notepad: open, edit, save, conflict
    r.act(Action::OpenFile("/docs/a.txt".into()));
    r.until("notepad loaded", |d| d.t_notepad("/docs/a.txt").is_some_and(|n| n.4.is_some()));
    let (win, _, _, _, etag) = r.d.t_notepad("/docs/a.txt").unwrap();
    r.d.t_set_text(win, "한글 hello\nline2");
    assert!(r.d.t_notepad("/docs/a.txt").unwrap().2, "edited text is dirty");
    r.act(Action::Save { win, path: "/docs/a.txt".into(), text: "한글 hello\nline2".into(), etag: etag.clone(), create: false });
    r.until("saved", |d| d.t_notepad("/docs/a.txt").is_some_and(|n| !n.2 && n.3 == "saved"));
    assert_eq!(rt.block_on(api.read_all("/docs/a.txt")).unwrap(), "한글 hello\nline2".as_bytes());
    // somebody else changes the file; saving with the old etag must be refused
    rt.block_on(api.put_chunk("/docs/a.txt", 0, true, 5, true, None, None, bytes::Bytes::from_static(b"other"))).unwrap();
    r.act(Action::Save { win, path: "/docs/a.txt".into(), text: "mine".into(), etag, create: false });
    r.until("conflict reported", |d| d.t_notepad("/docs/a.txt").is_some_and(|n| n.3 != "saved" && !n.3.is_empty()));
    assert_eq!(rt.block_on(api.read_all("/docs/a.txt")).unwrap(), b"other", "conflicting save must not overwrite");
    // save-as for a new file refuses to overwrite
    r.act(Action::Save { win, path: "/docs/a.txt".into(), text: "x".into(), etag: None, create: true });
    r.until("save-as refused", |d| d.t_notepad("/docs/a.txt").is_some_and(|n| n.3.contains("already exists")));
    assert_eq!(rt.block_on(api.read_all("/docs/a.txt")).unwrap(), b"other");

    // ---- rename, copy, cut
    r.act(Action::Rename { from: "/docs/a.txt".into(), to: "/docs/b.txt".into() });
    r.listed("b.txt", true);
    r.listed("a.txt", false);
    r.act(Action::Copy("/docs/b.txt".into()));
    r.act(Action::Paste("/docs".into()));
    r.listed("b copy.txt", true);
    r.act(Action::Paste("/docs".into())); // the clipboard keeps a copy: pasting again makes "copy 2"
    r.listed("b copy 2.txt", true);
    r.act(Action::Cut("/docs/b copy 2.txt".into()));
    r.act(Action::Paste("/".into()));
    r.listed("b copy 2.txt", false);
    r.go("/");
    r.listed("b copy 2.txt", true);

    // ---- recycle bin: delete, list, restore, empty
    r.act(Action::Trash(vec!["/b copy 2.txt".into(), "/docs".into()]));
    r.listed("docs", false);
    r.until("two items in the bin", |d| d.t_trash().len() == 2);
    assert!(!root.join("docs").exists() && !root.join("b copy 2.txt").exists());
    let origs: Vec<String> = r.d.t_trash().into_iter().map(|t| t.1).collect();
    assert!(origs.contains(&"/docs".to_string()) && origs.contains(&"/b copy 2.txt".to_string()));
    let docs_id = r.d.t_trash().into_iter().find(|t| t.1 == "/docs").unwrap().0;
    r.act(Action::TrashRestore(docs_id));
    r.listed("docs", true);
    r.until("one item left", |d| d.t_trash().len() == 1);
    assert_eq!(read(&root.join("docs/b.txt")), "other", "folder contents survive trash and restore");
    // restoring over an existing name must refuse rather than overwrite
    std::fs::write(root.join("b copy 2.txt"), "squatter").unwrap();
    let id = r.d.t_trash()[0].0.clone();
    r.act(Action::TrashRestore(id));
    r.until("restore refused", |d| d.t_toasts().iter().any(|t| t.contains("already exists")));
    assert_eq!(read(&root.join("b copy 2.txt")), "squatter");
    assert_eq!(r.d.t_trash().len(), 1);
    r.act(Action::TrashEmpty);
    r.until("bin empty", |d| d.t_trash().is_empty());
    assert!(!root.join(".cs-trash").exists() || std::fs::read_dir(root.join(".cs-trash")).unwrap().next().is_none());

    // ---- extract an archive on the server
    r.go("/data");
    r.act(Action::Extract("/data/bundle.tar.gz".into()));
    r.listed("proj", true);
    assert_eq!(read(&root.join("data/proj/src/main.py")), "print(1)\n");

    // ---- download a file and a folder (tar.gz and zip) to the local Downloads folder
    r.act(Action::Download { path: "/notes.txt".into(), archive: None });
    let dl = home.join("Downloads");
    wait_for(|| dl.join("notes.txt").exists(), "downloaded file");
    assert_eq!(read(&dl.join("notes.txt")), "hello colab");
    r.act(Action::Download { path: "/notes.txt".into(), archive: None }); // second time must not clobber
    wait_for(|| dl.join("notes (1).txt").exists(), "second download gets a new name");
    r.act(Action::Download { path: "/data".into(), archive: Some("tar.gz") });
    r.act(Action::Download { path: "/data".into(), archive: Some("zip") });
    wait_for(|| ext_count(&dl, "tar.gz") == 1 && ext_count(&dl, "zip") == 1, "folder archives");
    let zip = std::fs::read_dir(&dl).unwrap().flatten().map(|e| e.path()).find(|p| p.to_string_lossy().ends_with(".zip")).unwrap();
    let mut za = zip::ZipArchive::new(std::fs::File::open(&zip).unwrap()).unwrap();
    assert!(za.by_name("data/proj/src/main.py").is_ok(), "saved zip contains the extracted project");
    let tgz = std::fs::read_dir(&dl).unwrap().flatten().map(|e| e.path()).find(|p| p.to_string_lossy().ends_with(".tar.gz")).unwrap();
    let mut names = vec![];
    for e in tar::Archive::new(flate2::read::GzDecoder::new(std::fs::File::open(&tgz).unwrap())).entries().unwrap() {
        names.push(e.unwrap().path().unwrap().to_string_lossy().to_string());
    }
    assert!(names.iter().any(|n| n.ends_with("proj/src/main.py")), "tar.gz contains the project: {names:?}");

    // ---- upload a file and a folder; existing names are skipped, never overwritten
    let up = tmp.join("up");
    std::fs::create_dir_all(up.join("pkg/sub")).unwrap();
    std::fs::write(up.join("one.txt"), "first").unwrap();
    std::fs::write(up.join("pkg/a.txt"), "A").unwrap();
    std::fs::write(up.join("pkg/sub/b.txt"), "B").unwrap();
    r.go("/");
    r.act(Action::Upload { files: vec![up.join("one.txt"), up.join("pkg")], dir: "/".into() });
    r.listed("one.txt", true);
    r.listed("pkg", true);
    assert_eq!(read(&root.join("pkg/sub/b.txt")), "B");
    std::fs::write(up.join("one.txt"), "second version").unwrap();
    r.act(Action::Upload { files: vec![up.join("one.txt")], dir: "/".into() });
    r.until("skip toast", |d| d.t_toasts().iter().any(|t| t.contains("skipped 1") || t.contains("건너뜀 1")));
    assert_eq!(read(&root.join("one.txt")), "first");
    r.act(Action::Upload { files: vec![PathBuf::from("/definitely/not/here")], dir: "/".into() });
    r.until("missing file toast", |d| d.t_toasts().iter().any(|t| t.contains("not found")));

    // ---- capture tool: save a PNG locally and on the server
    let px: Vec<egui::Color32> = (0..64).map(|i| egui::Color32::from_rgb(i as u8 * 4, 10, 200)).collect();
    let img = Arc::new(egui::ColorImage::new([8, 8], px));
    r.act(Action::SaveShot { image: img.clone(), crop: Some([2, 2, 4, 4]), to_server: false });
    let pics = home.join("Pictures/ColabServer");
    wait_for(|| ext_count(&pics, "png") == 1, "local png");
    let png = std::fs::read(std::fs::read_dir(&pics).unwrap().next().unwrap().unwrap().path()).unwrap();
    assert_eq!(&png[1..4], b"PNG");
    r.act(Action::SaveShot { image: img, crop: None, to_server: true });
    wait_for(|| ext_count(&root.join("Screenshots"), "png") == 1, "server png");

    // ---- every app window opens and renders without panicking
    for k in [AppKind::Explorer, AppKind::Notepad, AppKind::Trash, AppKind::Clock, AppKind::Calendar, AppKind::Capture, AppKind::Jobs] {
        r.act(Action::Open(k));
    }
    for _ in 0..30 {
        r.frame();
    }
    assert!(r.d.t_window_count() >= 8);
    let _ = std::fs::remove_dir_all(&tmp);
}

fn ext_count(dir: &Path, ext: &str) -> usize {
    std::fs::read_dir(dir).map(|rd| rd.flatten().filter(|e| e.path().to_string_lossy().ends_with(ext)).count()).unwrap_or(0)
}

fn wait_for(cond: impl Fn() -> bool, what: &str) {
    let end = Instant::now() + Duration::from_secs(20);
    while !cond() {
        assert!(Instant::now() < end, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(50));
    }
}
