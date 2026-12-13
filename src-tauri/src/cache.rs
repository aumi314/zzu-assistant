//! 数据域快照缓存。
//!
//! 桌面端的读命令都是「拉一次远端、渲染一次」，网络一抖就整块白掉。这里按数据域
//! 存一份快照：同一登录会话内短期复用，抓取失败时回退到上一次的旧快照，并为界面
//! 提供每个域最近一次成功抓取的时间，用来显示「数据已过期」之类的角标。

use std::{
    collections::HashMap,
    sync::Mutex,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use serde_json::Value;

/// 单条快照。
struct Entry {
    /// 抓取到的数据。
    value: Value,
    /// 用于判断是否过期。
    fetched_at: Instant,
    /// 抓取时刻（Unix 秒），供界面显示数据新鲜度。
    epoch: u64,
}

/// 数据域缓存本体。
pub struct DataCache {
    inner: Mutex<Inner>,
}

struct Inner {
    entries: HashMap<String, Entry>,
}

impl DataCache {
    /// 新建空缓存。
    #[must_use]
    pub fn new() -> Self {
        Self {
            inner: Mutex::new(Inner {
                entries: HashMap::new(),
            }),
        }
    }

    /// 取未过期快照。
    pub fn fresh(&self, key: &str, ttl: Duration) -> Option<Value> {
        let inner = self.inner.lock().ok()?;
        let entry = inner.entries.get(key)?;
        (entry.fetched_at.elapsed() < ttl).then(|| entry.value.clone())
    }

    /// 取任意时刻的最近快照（断网兜底）。
    pub fn stale(&self, key: &str) -> Option<Value> {
        let inner = self.inner.lock().ok()?;
        inner.entries.get(key).map(|entry| entry.value.clone())
    }

    /// 写入快照。
    pub fn put(&self, key: &str, value: Value) {
        let Ok(mut inner) = self.inner.lock() else {
            return;
        };
        let epoch = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |elapsed| elapsed.as_secs());
        inner.entries.insert(
            key.to_owned(),
            Entry {
                value,
                fetched_at: Instant::now(),
                epoch,
            },
        );
    }

    /// 换账号或退出登录时作废全部快照。
    pub fn invalidate(&self) {
        if let Ok(mut inner) = self.inner.lock() {
            inner.entries.clear();
        }
    }

    /// 每个域最近一次成功抓取的时间（Unix 秒）。
    pub fn stamps(&self) -> HashMap<String, u64> {
        self.inner
            .lock()
            .map(|inner| {
                inner
                    .entries
                    .iter()
                    .map(|(key, entry)| (key.clone(), entry.epoch))
                    .collect()
            })
            .unwrap_or_default()
    }
}

impl Default for DataCache {
    fn default() -> Self {
        Self::new()
    }
}
