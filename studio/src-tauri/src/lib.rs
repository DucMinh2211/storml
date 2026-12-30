use std::path::{Path, PathBuf};
use storml_api::StoryHost;
use tauri::Manager;

fn ensure_starter_story(dir: &Path) {
    if dir.join("storml.toml").exists() {
        return;
    }
    let _ = std::fs::create_dir_all(dir.join("stories"));
    let _ = std::fs::write(
        dir.join("storml.toml"),
        "[project]\nname = \"My StorML Story\"\nentry = \"intro\"\nlocale = \"vi\"\n\n[rules]\ndice = \"1d20\"\n\n[characters.hero]\nname = \"Người kể chuyện\"\nrole = \"Lữ khách\"\n\n[state.flags]\ngreeted = false\n",
    );
    let _ = std::fs::write(
        dir.join("stories/intro.storml.md"),
        "# intro\n@entry\n@hub\nhero: Chào mừng tới StorML Studio trên Mobile!\n* [Thử nhánh phụ] -> .more\n* [Kết thúc] @fallback -> END\n\n## more\nhero: Bạn có thể soạn thoại bằng Visual Blocks và dịch Locale ngay trên điện thoại.\n-> intro\n",
    );
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .setup(|app| {
            let story_dir = if cfg!(mobile) {
                let base = app
                    .path()
                    .app_data_dir()
                    .unwrap_or_else(|_| PathBuf::from("."));
                let dir = base.join("story");
                ensure_starter_story(&dir);
                dir
            } else {
                std::env::args()
                    .nth(1)
                    .map(PathBuf::from)
                    .unwrap_or_else(|| PathBuf::from("."))
            };

            std::thread::spawn(move || {
                if let Ok(mut host) = StoryHost::open_tolerant(&story_dir) {
                    let _ = host.serve_http("127.0.0.1:7878");
                }
            });
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running StorML Studio");
}
