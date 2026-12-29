use super::*;
#[cfg(feature = "visual-test")]
use possu_platform::process::Memory;
use possu_platform::process::{self, Counters};
use std::{collections::BTreeMap, sync::mpsc, time::Duration};
#[derive(Default)]
pub(crate) struct Resources {
    pub(crate) stop: Option<mpsc::Sender<()>>,
    sample: Option<Sample>,
    epoch: u64,
}
struct Sample {
    cpu: Option<f64>,
    rates: Option<(u64, u64)>,
    current: Counters,
    cache: Option<BTreeMap<String, u64>>,
}
fn cache_sizes() -> Option<BTreeMap<String, u64>> {
    let mut sizes = BTreeMap::new();
    if crate::visual() {
        return Some(sizes);
    }
    let files = match fs::read_dir(possu_search::ntfs::location()?) {
        Ok(v) => v,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Some(sizes),
        Err(_) => return None,
    };
    for file in files {
        let file = file.ok()?;
        let name = file.file_name().to_string_lossy().to_ascii_uppercase();
        if name.len() == 5
            && name.ends_with(".IDX")
            && name.as_bytes()[0].is_ascii_uppercase()
            && file.file_type().ok()?.is_file()
        {
            sizes.insert(name[..1].to_owned(), file.metadata().ok()?.len());
        }
    }
    Some(sizes)
}
#[cfg(feature = "visual-test")]
pub(crate) fn demo_sample(s: &mut Launcher) {
    s.resources.sample = Some(Sample {
        current: Counters {
            at: std::time::Instant::now(),
            ticks: None,
            uptime: Some(8078),
            io: None,
            memory: Some(Memory {
                private_ws: Some(19400000),
                total_ws: 44900000,
                peak_ws: 49900000,
                commit: 26000000,
            }),
        },
        cpu: Some(0.6),
        rates: Some((128000000, 4404000)),
        cache: Some(BTreeMap::from([
            ("C".into(), 7549747),
            ("D".into(), 5872026),
            ("E".into(), 1258291),
        ])),
    });
}
impl Sample {
    fn new(previous: Option<&Counters>, current: Counters, cores: usize) -> Self {
        let possu_platform::process::Rates { cpu, io: rates } = current.rates(previous, cores);
        Self {
            cpu,
            rates,
            current,
            cache: cache_sizes(),
        }
    }
}
pub(crate) fn mount(s: &mut Launcher, _: &mut Tx) {
    let (stop, rx) = mpsc::channel();
    s.resources.stop = Some(stop);
    s.resources.sample = None;
    s.resources.epoch += 1;
    let epoch = s.resources.epoch;
    let handle = s.handle.clone();
    thread::spawn(move || {
        let cores = thread::available_parallelism().map_or(1, usize::from);
        let mut prev = None;
        loop {
            let current = process::counters();
            let sample = Sample::new(prev.as_ref(), current, cores);
            prev = Some(sample.current);
            handle.update(move |s, _| {
                if s.resources.epoch == epoch && s.resources.stop.is_some() {
                    s.resources.sample = Some(sample);
                }
            });
            if !matches!(
                rx.recv_timeout(Duration::from_secs(1)),
                Err(mpsc::RecvTimeoutError::Timeout)
            ) {
                break;
            }
        }
    });
}
fn bytes(n: u64) -> String {
    let mut value = n as f64;
    for unit in ["B", "KiB", "MiB", "GiB", "TiB"] {
        if value < 1024. || unit == "TiB" {
            return if unit == "B" {
                format!("{n} B")
            } else {
                format!("{value:.1} {unit}")
            };
        }
        value /= 1024.;
    }
    unreachable!()
}
pub(super) fn number(n: usize) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, ch) in digits.chars().enumerate() {
        if i != 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(ch);
    }
    out
}
fn metric(t: Theme, title: &str, value: Option<String>, hint: &str) -> El {
    t.surface()
        .w((PANE_WIDTH - 2. * 10.) / 3.)
        .padding(11.)
        .gap(3.)
        .child(t.small(title))
        .child(label(value.unwrap_or_else(|| "—".into()), 16., 650., t.ink))
        .child(t.small(hint))
}
fn metrics(items: [El; 3]) -> El {
    items
        .into_iter()
        .fold(row().w_full().gap(10.), |r, item| r.child(item))
}
pub(super) fn page(s: &Launcher, t: Theme, pane: El, anim: &animation::State) -> El {
    let sample = s.resources.sample.as_ref();
    let memory = sample.and_then(|v| v.current.memory);
    let rates = sample.and_then(|v| v.rates);
    let uptime = sample
        .and_then(|v| v.current.uptime)
        .map(|n| format!("已运行 {:02}:{:02}:{:02}", n / 3600, n / 60 % 60, n % 60))
        .unwrap_or_default();
    let heading = row()
        .w_full()
        .center_y()
        .child(label(
            "进程与索引资源统计（只读 · 每秒自动刷新）",
            12.,
            600.,
            t.sub,
        ))
        .child(spacer())
        .child(t.small(uptime));
    let process = metrics([
        metric(
            t,
            "CPU 占用",
            sample.and_then(|v| v.cpu).map(|p| format!("{p:.2}%")),
            "占全部逻辑处理器的比例",
        ),
        metric(
            t,
            "当前私有工作集",
            memory.and_then(|m| m.private_ws).map(bytes),
            &memory
                .map(|m| format!("峰值 {} · 总工作集 {}", bytes(m.peak_ws), bytes(m.total_ws)))
                .unwrap_or_default(),
        ),
        metric(
            t,
            "私有提交量",
            memory.map(|m| bytes(m.commit)),
            &rates
                .map(|r| format!("读 {}/s · 写 {}/s", bytes(r.0), bytes(r.1)))
                .unwrap_or_default(),
        ),
    ]);
    let count = s.counts.values().sum::<usize>();
    let cache = sample.and_then(|v| v.cache.as_ref());
    let stats = metrics([
        metric(
            t,
            if s.deferred {
                "首页项目"
            } else {
                "已索引项目"
            },
            Some(number(count)),
            &format!(
                "{} 个位置 · {}",
                s.counts.len(),
                if s.index_asleep {
                    "已释放，显示上次统计"
                } else if s.deferred {
                    "按需加载"
                } else if s.loading {
                    "正在更新"
                } else {
                    "本地索引"
                }
            ),
        ),
        metric(
            t,
            "索引缓存大小",
            cache.map(|c| bytes(c.values().sum())),
            &cache
                .map(|c| format!("{} 个 .idx 快照", c.len()))
                .unwrap_or_else(|| {
                    if sample.is_some() {
                        "无法读取".into()
                    } else {
                        "读取中".into()
                    }
                }),
        ),
        metric(
            t,
            "加载耗时",
            s.scan_ms.map(|ms| format!("{ms} ms")),
            &if s.deferred {
                "首页目录扫描".into()
            } else {
                format!("{} 个卷从缓存恢复", s.restored.len())
            },
        ),
    ]);
    let mut index = t.surface().child(
        anim.row(1, 1, row())
            .w_full()
            .h(36.)
            .px(18.)
            .center_y()
            .fill(t.bg)
            .child(col().w(230.).child(t.small("索引位置")))
            .child(col().w(153.).child(t.small("索引方式")))
            .child(col().w(120.).child(t.small("项目数量")))
            .child(col().w(160.).child(t.small("占比")))
            .child(t.small("缓存大小")),
    );
    let mut rows: Vec<_> = s.counts.iter().collect();
    rows.sort_by_key(|(p, _)| *p);
    for (idx, (path, &n)) in rows.into_iter().enumerate() {
        let drive =
            path.parent().is_none() && path.to_string_lossy().as_bytes().get(1) == Some(&b':');
        let percent = 100. * n as f64 / count.max(1) as f64;
        let size = if drive {
            cache
                .and_then(|c| c.get(&path.to_string_lossy().get(..1)?.to_ascii_uppercase()))
                .copied()
                .map(bytes)
        } else {
            None
        };
        let backend = if s.index_asleep {
            "已释放"
        } else if s.deferred {
            "仅首页"
        } else if s.journal_only.contains(path) {
            "目录 + USN"
        } else if s.ntfs.contains(path) {
            "MFT + USN"
        } else {
            "目录扫描"
        };
        index = index.child(t.rule()).child(
            anim.row(1, idx + 2, row())
                .w_full()
                .h(34.)
                .center_y()
                .px(18.)
                .hover(t.bg)
                .child(
                    row()
                        .w(230.)
                        .center_y()
                        .gap(10.)
                        .child(icon(if drive { &HARD_DRIVE } else { &FOLDER }, 18.).color(t.accent))
                        .child(t.body(path.display().to_string())),
                )
                .child(col().w(153.).child(t.body(backend)))
                .child(col().w(120.).child(t.body(number(n))))
                .child(
                    row()
                        .w(160.)
                        .gap(7.)
                        .center_y()
                        .child(
                            row().w(72.).h(5.).radius(2.).fill(t.line).child(
                                el().w(percent as f32 * 0.72)
                                    .h(5.)
                                    .radius(2.)
                                    .fill(rgb(brand::BRAND)),
                            ),
                        )
                        .child(t.small(format!("{percent:.1}%"))),
                )
                .child(t.body(size.unwrap_or_else(|| "—".into()))),
        );
    }
    if s.counts.is_empty() {
        index = index.child(anim.line(1, 2, t).child(t.small(if s.loading {
            "正在读取索引…"
        } else {
            "暂无已启用的索引位置"
        })));
    }
    pane.child(
        anim.group(
            1,
            col()
                .w_full()
                .gap(9.)
                .child(heading)
                .child(anim.row(1, 0, process))
                .child(anim.row(1, 1, stats))
                .child(index),
        ),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn working_set_counters() {
        let m = process::memory().unwrap();
        assert!(m.total_ws > 0 && m.peak_ws >= m.total_ws && m.commit > 0);
        if let Some(private) = m.private_ws {
            assert!(private <= m.total_ws);
        }
        eprintln!(
            "pid={} private_ws={:?} total_ws={} peak_ws={} commit={}",
            std::process::id(),
            m.private_ws,
            m.total_ws,
            m.peak_ws,
            m.commit
        );
    }
    #[test]
    fn process_rates() {
        let mut before = process::counters();
        assert!(before.memory.is_some() && before.io.is_some() && before.ticks.is_some());
        before.io = Some((1024, 512));
        before.ticks = Some(0);
        let after = Counters {
            at: before.at + Duration::from_secs(2),
            ticks: Some(10_000_000),
            io: Some((3072, 512)),
            ..before
        };
        let s = Sample::new(Some(&before), after, 4);
        assert_eq!(s.cpu, Some(12.5));
        assert_eq!(s.rates, Some((1024, 0)));
        assert_eq!(bytes(1048576), "1.0 MiB");
        assert_eq!(number(1234567), "1,234,567");
    }
}
