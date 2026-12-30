//! Pure text extensions. No WASI, host imports, native code or ambient handles.
#![forbid(unsafe_code)]
mod calculator;
pub mod smart;
use base64::Engine as _;
use possu_sdk::{Kind, MAX_TEXT, Manifest};
use sha2::{Digest, Sha256};
use std::{io::Read, path::Path, sync::Arc};
use wasmi::{Config, Engine, Linker, Module, Store, StoreLimitsBuilder};

struct Sandbox {
    engine: Engine,
    module: Module,
}
impl Sandbox {
    fn load(data: &[u8]) -> Result<Self, String> {
        let mut config = Config::default();
        config.consume_fuel(true);
        let engine = Engine::new(&config);
        let module = Module::new(&engine, data).map_err(|e| e.to_string())?;
        if module.imports().next().is_some() {
            return Err("imports forbidden".into());
        }
        let sandbox = Self { engine, module };
        sandbox.invoke(None)?;
        Ok(sandbox)
    }
    fn run(&self, text: &str) -> Result<String, String> {
        self.invoke(Some(text))
    }
    fn invoke(&self, text: Option<&str>) -> Result<String, String> {
        let limits = StoreLimitsBuilder::new()
            .instances(1)
            .tables(1)
            .table_elements(1024)
            .memories(1)
            .memory_size(4 * MAX_TEXT)
            .build();
        let mut store = Store::new(&self.engine, limits);
        store.limiter(|l| l);
        let err = |_| "invalid Wasm extension".to_string();
        store.set_fuel(500_000).map_err(err)?;
        let instance = Linker::new(&self.engine)
            .instantiate(&mut store, &self.module)
            .map_err(err)?
            .ensure_no_start(&mut store)
            .map_err(|e| e.to_string())?;
        let memory = instance
            .get_memory(&store, "memory")
            .ok_or("missing memory")?;
        let f = instance
            .get_typed_func::<i32, i32>(&store, "transform")
            .map_err(err)?;
        let Some(text) = text else {
            return Ok(String::new());
        };
        memory
            .write(&mut store, 0, text.as_bytes())
            .map_err(|e| e.to_string())?;
        let len = f.call(&mut store, text.len() as i32).map_err(err)? as usize;
        if len > MAX_TEXT {
            return Err("output too large".into());
        }
        let mut bytes = vec![0; len];
        memory
            .read(&store, 0, &mut bytes)
            .map_err(|e| e.to_string())?;
        String::from_utf8(bytes).map_err(|e| e.to_string())
    }
}
pub enum Output {
    Text(String),
    Timestamp(possu_core::time::Timestamp),
    Unix(possu_core::time::UnixTime),
}
impl Output {
    pub fn value(&self) -> &str {
        match self {
            Self::Text(text) => text,
            Self::Timestamp(time) => &time.local,
            Self::Unix(time) => &time.seconds,
        }
    }
}

pub struct Transform {
    pub id: String,
    pub title: String,
    aliases: Vec<String>,
    action: String,
    wasm: Option<Arc<Sandbox>>,
}
impl Transform {
    pub fn matches(&self, key: &str) -> bool {
        self.aliases.iter().any(|a| a.eq_ignore_ascii_case(key))
    }
    pub fn run(&self, input: &str) -> Result<String, String> {
        self.preview(input).map(|output| match output {
            Output::Text(value) => value,
            Output::Timestamp(time) => time.local,
            Output::Unix(time) => time.seconds,
        })
    }
    pub fn preview(&self, input: &str) -> Result<Output, String> {
        if input.len() > MAX_TEXT {
            return Err("输入过长".into());
        }
        let value = match self.action.as_str() {
            "camel" | "snake" => {
                let mut out = String::new();
                let mut sep = false;
                let mut lower = false;
                for ch in input.chars() {
                    if !ch.is_alphanumeric() {
                        sep = !out.is_empty();
                        continue;
                    }
                    if self.action == "camel" && sep {
                        out.extend(ch.to_uppercase())
                    } else {
                        if self.action == "snake" && (sep || ch.is_uppercase() && lower) {
                            out.push('_')
                        }
                        out.extend(ch.to_lowercase())
                    }
                    lower = ch.is_lowercase() || ch.is_numeric();
                    sep = false;
                }
                out
            }
            "base64" => base64::engine::general_purpose::STANDARD.encode(input),
            "decode" => percent_encoding::percent_decode_str(input)
                .decode_utf8()
                .map_err(|_| "无效的 UTF-8 编码")?
                .into_owned(),
            "url" => input
                .bytes()
                .map(|b| {
                    if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) {
                        (b as char).to_string()
                    } else {
                        format!("%{b:02X}")
                    }
                })
                .collect(),
            "sha256" => format!("{:x}", Sha256::digest(input)),
            "calc" => calculator::calculate(input)?,
            "json" | "compact" => smart::json(input, self.action == "json")?,
            "timestamp" if matches!(input.trim().as_bytes().get(4), Some(b'-' | b'/')) => {
                return Ok(Output::Unix(possu_core::time::unix_time(input)?));
            }
            "timestamp" => return Ok(Output::Timestamp(possu_core::time::timestamp(input)?)),
            "text.uppercase" => input.to_uppercase(),
            "text.lowercase" => input.to_lowercase(),
            "transform" => self.wasm.as_ref().ok_or("missing module")?.run(input)?,
            _ => return Err("unknown action".into()),
        };
        if value.len() > MAX_TEXT {
            return Err("输出过长".into());
        }
        Ok(Output::Text(value))
    }
}
fn read(path: &Path, max: u64) -> Result<Vec<u8>, String> {
    let err = |e: std::io::Error| e.to_string();
    if !path.symlink_metadata().map_err(err)?.is_file() {
        return Err("expected regular file".into());
    }
    let mut data = Vec::new();
    std::fs::File::open(path)
        .map_err(err)?
        .take(max + 1)
        .read_to_end(&mut data)
        .map_err(err)?;
    if data.len() as u64 > max {
        return Err("file too large".into());
    }
    Ok(data)
}
pub fn package(dir: &Path) -> Result<Vec<Transform>, String> {
    if !dir.symlink_metadata().is_ok_and(|m| m.is_dir()) {
        return Err("expected directory".into());
    }
    let m = Manifest::parse(&read(&dir.join("plugin.json"), 32768)?)?;
    let wasm = if m.kind == Kind::Wasm {
        Some(Arc::new(Sandbox::load(&read(
            &dir.join("plugin.wasm"),
            65536,
        )?)?))
    } else {
        None
    };
    Ok(m.commands
        .into_iter()
        .map(|c| Transform {
            id: c.id,
            title: c.title,
            aliases: c.aliases,
            action: c.action,
            wasm: wasm.clone(),
        })
        .collect())
}
pub fn registry(root: Option<&Path>) -> Vec<Transform> {
    let mut commands: Vec<_> = [
        ("camel", "camelCase · 驼峰命名"),
        ("snake", "snake_case · 下划线"),
        ("base64", "Base64 编码"),
        ("url", "URL 编码"),
        ("sha256", "SHA-256 摘要"),
        ("timestamp", "时间戳转换 · Unix 秒/毫秒"),
        ("calc", "计算器"),
        ("json", "JSON 格式化"),
        ("compact", "JSON 压缩"),
        ("decode", "URL 解码"),
    ]
    .into_iter()
    .map(|(a, t)| Transform {
        id: format!("possu.text.{a}"),
        title: t.into(),
        aliases: if a == "timestamp" {
            vec![a.into(), "ts".into(), "时间戳".into()]
        } else {
            vec![a.into()]
        },
        action: a.into(),
        wasm: None,
    })
    .collect();
    if let Some(entries) = root
        .filter(|p| p.symlink_metadata().is_ok_and(|m| m.is_dir()))
        .and_then(|p| p.read_dir().ok())
    {
        let mut dirs: Vec<_> = entries.flatten().take(32).map(|e| e.path()).collect();
        dirs.sort();
        for path in dirs {
            if let Ok(extra) = package(&path)
                && !extra.iter().any(|c| commands.iter().any(|x| x.id == c.id))
            {
                commands.extend(extra)
            }
        }
    }
    commands
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn text() {
        let all = registry(None);
        for (c, want) in all.iter().zip([
            "helloWorld",
            "hello_world",
            "aGVsbG9fd29ybGQ=",
            "hello_world",
        ]) {
            assert_eq!(c.run("hello_world").unwrap(), want)
        }
        assert_eq!(all[3].run("中 +").unwrap(), "%E4%B8%AD%20%2B");
        assert_eq!(
            package(Path::new("../../examples/uppercase")).unwrap()[0]
                .run("Hi")
                .unwrap(),
            "HI"
        );
    }
    #[test]
    fn timestamp_aliases() {
        let tools = registry(None);
        let tool = tools.iter().find(|c| c.matches("ts")).unwrap();
        assert!(tool.matches("时间戳") && tool.matches("Timestamp"));
        assert_eq!(
            tool.run("1700000000123").unwrap(),
            format!("{}.123", tool.run("1700000000").unwrap())
        );
        assert!(tool.run("invalid").is_err());
        assert_eq!(
            tool.run(" 2023-11-15T06:13:20.123+08:00 ").unwrap(),
            "1700000000"
        );
        assert!(tool.run("2023-02-29").is_err());
    }
    #[test]
    fn sandbox() {
        let sample = include_str!("../../../examples/wasm/plugin.wat");
        let load = |s: &str| Sandbox::load(&wat::parse_str(s).unwrap());
        assert_eq!(load(sample).unwrap().run("好").unwrap(), "好!");
        for bad in [
            sample.replace("1 1", "5 5"),
            sample.replace("(module", "(module (import \"x\" \"y\" (func))"),
            sample.replace("i32.add", "i32.add (loop br 0)"),
            sample.replace("i32.const 1 i32.add", "i32.const 65537 i32.add"),
        ] {
            assert!(load(&bad).and_then(|s| s.run("")).is_err())
        }
    }
}
