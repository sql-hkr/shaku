//! Tells AI programs on this computer how to start the MCP server: one entry in the settings of
//! each. Nothing is written unless somebody asks for it, and nothing but that entry is changed.
use crate::splice;
use serde_json::{Value, json};
use std::ffi::OsString;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

const NAME: &str = "shaku";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Os {
    Mac,
    Windows,
    /// And the other systems that keep to the XDG folders.
    Linux,
}

impl Os {
    pub const HERE: Os = if cfg!(target_os = "macos") {
        Os::Mac
    } else if cfg!(windows) {
        Os::Windows
    } else {
        Os::Linux
    };
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Form {
    /// JSON: the object with the servers, and what an entry has besides the program.
    Json(&'static str, &'static [(&'static str, &'static str)]),
    Toml(&'static str),
}

/// An AI program that is installed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct App {
    pub name: &'static str,
    /// Its settings; there may be no such file yet.
    pub file: PathBuf,
    form: Form,
}

/// How to start the server.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Start {
    pub program: PathBuf,
    /// The AI reads and writes drawings here.
    pub folder: PathBuf,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum State {
    Off,
    On,
    /// With this folder instead.
    Folder(PathBuf),
    /// Another program or other options, such as after Shaku was moved.
    Other,
    /// The settings cannot be read, or not well enough to change them.
    Unclear,
}

#[derive(Debug)]
pub enum Error {
    /// The settings are written in a way that is not understood.
    Unclear,
    /// macOS runs a downloaded program from a place that changes until it is moved.
    Moved,
    Io(std::io::Error),
}

const STDIO: &[(&str, &str)] = &[("type", "stdio")];

/// Programs found on this computer.
pub fn apps() -> Vec<App> {
    std::env::home_dir().map_or(vec![], |h| find(Os::HERE, &h, &|n| std::env::var_os(n)))
}

fn find(os: Os, home: &Path, var: &dyn Fn(&str) -> Option<OsString>) -> Vec<App> {
    // Relative ones would mean another folder for each program.
    let dir = |n: &str| var(n).map(PathBuf::from).filter(|p| p.has_root());
    let config = match os {
        Os::Mac => home.join("Library/Application Support"),
        Os::Windows => dir("APPDATA").unwrap_or_else(|| home.join("AppData").join("Roaming")),
        Os::Linux => dir("XDG_CONFIG_HOME").unwrap_or_else(|| home.join(".config")),
    };
    let mut v = vec![];
    // `there`: a file or folder only this program makes.
    let mut add = |name, there: &Path, file: PathBuf, form| {
        if there.exists() {
            v.push(App { name, file, form });
        }
    };
    let servers = Form::Json("mcpServers", &[]);

    let claude = dir("CLAUDE_CONFIG_DIR");
    let file = claude.clone().unwrap_or_else(|| home.into()).join(".claude.json");
    let there = if file.exists() { file.clone() } else { claude.unwrap_or_else(|| home.join(".claude")) };
    add("Claude Code", &there, file, Form::Json("mcpServers", STDIO));

    let mut desktop = vec![config.join("Claude")];
    if os == Os::Windows {
        // From the Microsoft Store it has a folder of its own that stands for the usual one.
        let packages = dir("LOCALAPPDATA").unwrap_or_else(|| home.join("AppData").join("Local")).join("Packages");
        let own = fs::read_dir(packages).into_iter().flatten().flatten().filter(|e| e.file_name().to_string_lossy().starts_with("Claude_"));
        let own: Vec<PathBuf> = own.map(|e| e.path().join("LocalCache").join("Roaming").join("Claude")).filter(|p| p.exists()).collect();
        if !own.is_empty() {
            desktop = own;
        }
    }
    for d in desktop {
        add("Claude Desktop", &d, d.join("claude_desktop_config.json"), servers);
    }

    let codex = dir("CODEX_HOME").unwrap_or_else(|| home.join(".codex"));
    add("Codex", &codex, codex.join("config.toml"), Form::Toml("mcp_servers"));
    let gemini = home.join(".gemini");
    add("Gemini CLI", &gemini.join("settings.json"), gemini.join("settings.json"), servers);
    add("Antigravity", &gemini.join("antigravity"), gemini.join("config").join("mcp_config.json"), servers);
    let copilot = home.join(".copilot");
    add("GitHub Copilot CLI", &copilot, copilot.join("mcp-config.json"), Form::Json("mcpServers", &[("type", "local")]));
    let code = config.join("Code").join("User");
    add("Visual Studio Code", &code, code.join("mcp.json"), Form::Json("servers", STDIO));
    let cursor = home.join(".cursor");
    add("Cursor", &cursor, cursor.join("mcp.json"), servers);
    let windsurf = home.join(".codeium").join("windsurf");
    add("Windsurf", &windsurf, windsurf.join("mcp_config.json"), servers);
    let zed = match os {
        Os::Mac => home.join(".config").join("zed"),
        Os::Windows => config.join("Zed"),
        Os::Linux => config.join("zed"),
    };
    add("Zed", &zed, zed.join("settings.json"), Form::Json("context_servers", &[]));
    v
}

/// The folder for documents, as something to begin with.
pub fn documents() -> Option<PathBuf> {
    let home = std::env::home_dir()?;
    let config = std::env::var_os("XDG_CONFIG_HOME").map_or_else(|| home.join(".config"), PathBuf::from);
    let named = if Os::HERE == Os::Linux { fs::read_to_string(config.join("user-dirs.dirs")).ok().and_then(|s| xdg_documents(&s, &home)) } else { None };
    // Windows may keep them in OneDrive.
    let drive = std::env::var_os("OneDrive").map(|d| PathBuf::from(d).join("Documents"));
    named.into_iter().chain(drive).chain([home.join("Documents"), home.clone()]).find(|p| p.is_dir())
}

fn xdg_documents(s: &str, home: &Path) -> Option<PathBuf> {
    let v = s.lines().find_map(|l| l.trim().strip_prefix("XDG_DOCUMENTS_DIR="))?.trim().trim_matches('"');
    Some(match v.strip_prefix("$HOME") {
        Some(r) => home.join(r.trim_start_matches('/')),
        None => PathBuf::from(v),
    })
}

impl Start {
    /// This program.
    pub fn here(folder: PathBuf) -> Result<Start, Error> {
        // An AppImage is unpacked somewhere else at every start.
        let program = match std::env::var_os("APPIMAGE").filter(|_| Os::HERE == Os::Linux) {
            Some(p) => p.into(),
            None => std::env::current_exe().map_err(Error::Io)?,
        };
        if program.components().any(|c| c.as_os_str() == "AppTranslocation") {
            return Err(Error::Moved);
        }
        Ok(Start { program, folder })
    }

    fn args(&self) -> Value {
        json!(["mcp", "--show", "--root", self.folder.to_string_lossy()])
    }

    /// The way most programs want it, for those that are not known here.
    pub fn text(&self) -> String {
        let v = json!({"mcpServers": {NAME: {"command": self.program.to_string_lossy(), "args": self.args()}}});
        serde_json::to_string_pretty(&v).unwrap_or_default()
    }
}

/// Empty if there is no such file.
fn read(p: &Path) -> std::io::Result<String> {
    match fs::read_to_string(p) {
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(String::new()),
        r => r,
    }
}

impl App {
    pub fn state(&self, want: &Start) -> State {
        let Ok(s) = read(&self.file) else { return State::Unclear };
        let found = match self.form {
            Form::Json(group, _) => splice::json_get(&s, group, NAME),
            Form::Toml(group) => splice::toml_get(&s, group, NAME),
        };
        let e = match found {
            None => return State::Unclear,
            Some(None) => return State::Off,
            Some(Some(e)) => e,
        };
        if e["command"].as_str() != Some(&*want.program.to_string_lossy()) {
            return State::Other;
        }
        if e["args"] == want.args() {
            return State::On;
        }
        let other = e["args"].as_array().and_then(|a| a.last()?.as_str()).map(|f| Start { folder: f.into(), ..want.clone() });
        match other {
            Some(o) if e["args"] == o.args() => State::Folder(o.folder),
            _ => State::Other,
        }
    }

    pub fn connect(&self, s: &Start) -> Result<(), Error> {
        self.change(Some(s))
    }
    pub fn disconnect(&self) -> Result<(), Error> {
        self.change(None)
    }

    fn change(&self, new: Option<&Start>) -> Result<(), Error> {
        let old = match read(&self.file) {
            Err(e) if e.kind() == ErrorKind::InvalidData => return Err(Error::Unclear),
            r => r.map_err(Error::Io)?,
        };
        let entry = new.map(|s| (json!(s.program.to_string_lossy()), s.args()));
        let text = match self.form {
            Form::Json(group, more) => {
                // What somebody has added to it stays, such as tools allowed without asking.
                let had = splice::json_get(&old, group, NAME).ok_or(Error::Unclear)?;
                let e = entry.map(|(command, args)| {
                    let mut m = had.and_then(|v| v.as_object().cloned()).unwrap_or_default();
                    m.extend(more.iter().map(|(k, v)| (k.to_string(), json!(v))));
                    m.insert("command".into(), command);
                    m.insert("args".into(), args);
                    if self.name == "GitHub Copilot CLI" {
                        // It offers none without this.
                        m.entry("tools").or_insert(json!(["*"]));
                    }
                    Value::Object(m)
                });
                splice::json_set(&old, group, NAME, e.as_ref())
            }
            Form::Toml(group) => {
                let e = entry.map(|(command, args)| [("command", command), ("args", args)]);
                splice::toml_set(&old, group, NAME, e.as_ref().map(|e| &e[..]))
            }
        };
        let text = text.ok_or(Error::Unclear)?;
        if text == old {
            return Ok(());
        }
        // The file may be a link to one that is kept elsewhere.
        let file = self.file.canonicalize().unwrap_or_else(|_| self.file.clone());
        if let Some(d) = file.parent() {
            fs::create_dir_all(d).map_err(Error::Io)?;
        }
        shaku_io::write_file(&file, text.as_bytes()).map_err(|e| Error::Io(std::io::Error::other(e.to_string())))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Temp(PathBuf);
    impl Temp {
        fn new(n: &str) -> Temp {
            let d = std::env::temp_dir().join(format!("shaku-connect-{n}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&d);
            fs::create_dir_all(&d).unwrap();
            Temp(d.canonicalize().unwrap())
        }
        fn put(&self, f: &str, s: &str) {
            let p = self.0.join(f);
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            fs::write(p, s).unwrap();
        }
        fn get(&self, f: &str) -> String {
            fs::read_to_string(self.0.join(f)).unwrap()
        }
    }
    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn where_each_system_keeps_them() {
        let t = Temp::new("where");
        for f in [
            ".claude.json",
            ".codex/config.toml",
            ".gemini/settings.json",
            ".gemini/antigravity/x",
            ".copilot/config.json",
            ".cursor/argv.json",
            ".codeium/windsurf/x",
            "Library/Application Support/Claude/config.json",
            "Library/Application Support/Code/User/settings.json",
            ".config/zed/settings.json",
            "xdg/Claude/x",
            "xdg/Code/User/x",
            "xdg/zed/x",
            "AppData/Roaming/Code/User/x",
            "AppData/Roaming/Zed/settings.json",
            "AppData/Local/Packages/Claude_pzs8/LocalCache/Roaming/Claude/x",
        ] {
            t.put(f, "");
        }
        let xdg = t.0.join("xdg");
        let files = |os| {
            let var = |n: &str| (n == "XDG_CONFIG_HOME").then(|| xdg.clone().into_os_string());
            let v = find(os, &t.0, &var);
            assert_eq!(v.len(), 10, "{os:?} {v:?}");
            let own = v.iter().filter(|a| ["Claude Desktop", "Visual Studio Code", "Zed"].contains(&a.name));
            own.map(|a| a.file.strip_prefix(&t.0).unwrap().to_string_lossy().replace('\\', "/")).collect::<Vec<_>>()
        };
        assert_eq!(
            files(Os::Mac),
            ["Library/Application Support/Claude/claude_desktop_config.json", "Library/Application Support/Code/User/mcp.json", ".config/zed/settings.json"]
        );
        assert_eq!(files(Os::Linux), ["xdg/Claude/claude_desktop_config.json", "xdg/Code/User/mcp.json", "xdg/zed/settings.json"]);
        assert_eq!(
            files(Os::Windows),
            ["AppData/Local/Packages/Claude_pzs8/LocalCache/Roaming/Claude/claude_desktop_config.json", "AppData/Roaming/Code/User/mcp.json", "AppData/Roaming/Zed/settings.json"]
        );
        // Nothing is made up.
        let e = Temp::new("empty");
        for os in [Os::Mac, Os::Windows, Os::Linux] {
            assert_eq!(find(os, &e.0, &|_| None), []);
        }
    }

    #[test]
    fn documents_of_linux() {
        let h = Path::new("/home/a");
        assert_eq!(xdg_documents("# x\nXDG_DESKTOP_DIR=\"$HOME/d\"\nXDG_DOCUMENTS_DIR=\"$HOME/ドキュメント\"\n", h), Some(h.join("ドキュメント")));
        assert_eq!(xdg_documents("XDG_DOCUMENTS_DIR=\"/data\"", h), Some("/data".into()));
        assert_eq!(xdg_documents("", h), None);
    }

    #[test]
    fn connect_and_disconnect() {
        let t = Temp::new("connect");
        let before = [
            (".claude.json", "{\n  \"numStartups\": 3,\n  \"mcpServers\": {\n    \"other\": {\n      \"command\": \"x\"\n    }\n  }\n}\n"),
            (".codex/config.toml", "model = \"x\" # mine\n\n[mcp_servers.other]\ncommand = \"x\"\n"),
            (".gemini/settings.json", "{\"mcpServers\": {\"other\": {}}}"),
            (".config/zed/settings.json", "// Zed\n{\n  \"context_servers\": {\n    \"other\": {},\n  },\n}\n"),
        ];
        before.iter().for_each(|(f, s)| t.put(f, s));
        fs::create_dir_all(t.0.join(".cursor")).unwrap();
        fs::create_dir_all(t.0.join(".copilot")).unwrap();
        fs::create_dir_all(t.0.join(".gemini/antigravity")).unwrap();
        let v = find(Os::Mac, &t.0, &|_| None);
        assert_eq!(v.len(), 7);
        // Both kinds of paths, on any system.
        for program in ["/Applications/Shaku.app/Contents/MacOS/shaku", "C:\\Program Files\\Shaku\\shaku.exe"] {
            let a = Start { program: program.into(), folder: "C:\\Users\\山田\\図面".into() };
            let b = Start { folder: "/other place".into(), ..a.clone() };
            for x in &v {
                assert_eq!(x.state(&a), if program.starts_with('/') { State::Off } else { State::Other }, "{}", x.name);
                x.connect(&a).unwrap_or_else(|e| panic!("{} {e:?}", x.name));
                assert_eq!((x.state(&a), x.state(&b)), (State::On, State::Folder(a.folder.clone())));
                x.connect(&b).unwrap();
                x.connect(&b).unwrap();
                assert_eq!(x.state(&b), State::On);
            }
        }
        assert!(t.get(".copilot/mcp-config.json").contains("\"*\""));
        assert!(t.get(".claude.json").contains("\"stdio\""));
        for x in &v {
            x.disconnect().unwrap();
            assert_eq!(x.state(&Start { program: "x".into(), folder: "y".into() }), State::Off);
        }
        before.iter().for_each(|(f, s)| assert_eq!(t.get(f), *s));
    }

    #[test]
    fn what_was_added_by_hand_stays() {
        let t = Temp::new("hand");
        t.put(".gemini/settings.json", "{\"mcpServers\": {\"shaku\": {\"command\": \"old\", \"trust\": true}}}");
        t.put(".cursor/mcp.json", "{ not json");
        let v = find(Os::Linux, &t.0, &|_| None);
        let s = Start { program: "/new".into(), folder: "/d".into() };
        assert_eq!(v[0].state(&s), State::Other);
        v[0].connect(&s).unwrap();
        assert!(t.get(".gemini/settings.json").contains("trust"));
        assert_eq!(v[1].state(&s), State::Unclear);
        assert!(matches!(v[1].connect(&s), Err(Error::Unclear)));
        assert_eq!(t.get(".cursor/mcp.json"), "{ not json");
    }

    #[cfg(unix)]
    #[test]
    fn private_files_stay_private_and_links_stay_links() {
        use std::os::unix::fs::{PermissionsExt, symlink};
        let t = Temp::new("unix");
        t.put("dotfiles/claude.json", "{}");
        let real = t.0.join("dotfiles/claude.json");
        fs::set_permissions(&real, fs::Permissions::from_mode(0o600)).unwrap();
        symlink(&real, t.0.join(".claude.json")).unwrap();
        let a = &find(Os::Mac, &t.0, &|_| None)[0];
        a.connect(&Start { program: "/x".into(), folder: "/d".into() }).unwrap();
        assert!(t.0.join(".claude.json").is_symlink());
        assert_eq!(fs::metadata(&real).unwrap().permissions().mode() & 0o777, 0o600);
        assert!(t.get("dotfiles/claude.json").contains("shaku"));
    }
}
