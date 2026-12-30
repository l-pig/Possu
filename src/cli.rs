//! Console entry point. Scan only the explicitly requested directory.
use possu_search::{Filter, Index};
use std::{path::PathBuf, process::ExitCode};

pub fn run() -> ExitCode {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    match args.as_slice() {
        [flag, root, query] if flag == "--search" => {
            let path = PathBuf::from(root);
            let Some(query) = query.to_str() else {
                return ExitCode::FAILURE;
            };
            if let Err(e) = std::fs::read_dir(&path) {
                eprintln!("无法读取目录 {}（{e}）", path.display());
                return ExitCode::FAILURE;
            }
            let mut index = Index::directories(vec![(path, false)], vec![]);
            while index.scanning() {
                index.step();
            }
            let matches = index.find(query, Filter::All, &Default::default(), 0);
            if let Some(error) = matches.error {
                eprintln!("{error}");
                return ExitCode::FAILURE;
            }
            for hit in matches.entries {
                println!("{}", hit.path.display());
            }
        }
        [flag, path] if flag == "--preview" => {
            let path = PathBuf::from(path);
            if !path.is_file() {
                eprintln!("无法读取文件 {}", path.display());
                return ExitCode::FAILURE;
            }
            println!("{}", possu_preview::preview(&path));
        }
        _ => {
            eprintln!("Possu 命令行版\n  possu --search <目录> <搜索词>\n  possu --preview <文件>");
            if !args.is_empty() && args[0] != "--help" {
                return ExitCode::from(2);
            }
        }
    }
    ExitCode::SUCCESS
}
