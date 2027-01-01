// Bounded latest-view scheduler. Workers keep their renderer on their own
// thread (including the WinRT apartment). Changing the view cancels outdated
// queued/in-flight jobs; only results still requested by the UI are accepted.
use super::*;
use std::{
    collections::{HashMap, HashSet, VecDeque},
    hash::Hash,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Condvar, Mutex,
    },
};
type Token = Arc<AtomicBool>;
type Done<K, V> = (K, Token, Result<V>);
struct State<K> {
    active: HashMap<K, Token>,
    queue: VecDeque<(K, Token)>,
    stop: bool,
}
pub(super) struct TilePool<K: Copy + Eq + Hash, V> {
    state: Arc<(Mutex<State<K>>, Condvar)>,
    rx: Receiver<Done<K, V>>,
}
impl<K: Copy + Eq + Hash + Send + 'static, V: Send + 'static> TilePool<K, V> {
    pub fn new<R: 'static>(
        workers: usize,
        ctx: &egui::Context,
        init: impl Fn() -> Result<R> + Send + Sync + 'static,
        render: impl Fn(&R, K, &AtomicBool) -> Result<V> + Send + Sync + 'static,
    ) -> Self {
        let state = Arc::new((
            Mutex::new(State {
                active: HashMap::new(),
                queue: VecDeque::new(),
                stop: false,
            }),
            Condvar::new(),
        ));
        let (tx, rx) = mpsc::channel();
        let (init, render) = (Arc::new(init), Arc::new(render));
        for _ in 0..workers.clamp(1, 3) {
            let (state, tx, ctx, init, render) = (
                state.clone(),
                tx.clone(),
                ctx.clone(),
                init.clone(),
                render.clone(),
            );
            thread::spawn(move || {
                // Lazy initialization avoids opening additional documents until
                // the first missing visible tile actually needs refinement.
                let mut renderer: Option<Result<R>> = None;
                loop {
                    let (key, token) = {
                        let (lock, wake) = &*state;
                        let mut s = lock.lock().unwrap();
                        loop {
                            if s.stop {
                                return;
                            }
                            if let Some(job) = s.queue.pop_front() {
                                break job;
                            }
                            s = wake.wait(s).unwrap();
                        }
                    };
                    if token.load(Ordering::Relaxed) {
                        continue;
                    }
                    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        let r = renderer.get_or_insert_with(|| init());
                        match r {
                            Ok(r) => render(r, key, &token),
                            Err(e) => Err(anyhow!("{e:#}")),
                        }
                    }))
                    .unwrap_or_else(|_| Err(anyhow!("Detail renderer stopped unexpectedly")));
                    if token.load(Ordering::Relaxed) {
                        continue;
                    }
                    if tx.send((key, token, r)).is_err() {
                        return;
                    }
                    ctx.request_repaint();
                }
            });
        }
        Self { state, rx }
    }
    // Missing keys are supplied in priority order (center of viewport first).
    pub fn set(&self, keys: &[K]) {
        let wanted: HashSet<_> = keys.iter().copied().collect();
        let (lock, wake) = &*self.state;
        let mut s = lock.lock().unwrap();
        s.active.retain(|k, t| {
            let keep = wanted.contains(k);
            if !keep {
                t.store(true, Ordering::Relaxed);
            }
            keep
        });
        // Pending jobs can be reprioritized without creating duplicate jobs.
        let queued: HashSet<K> = s.queue.drain(..).map(|(k, _)| k).collect();
        for &key in keys {
            if let Some(t) = s.active.get(&key).cloned() {
                if queued.contains(&key) {
                    s.queue.push_back((key, t));
                }
            } else {
                let token = Arc::new(AtomicBool::new(false));
                s.active.insert(key, token.clone());
                s.queue.push_back((key, token));
            }
        }
        wake.notify_all();
    }
    pub fn poll(&self) -> Vec<(K, Result<V>)> {
        let mut out = Vec::new();
        let mut s = self.state.0.lock().unwrap();
        // Bound GPU uploads per frame to avoid a burst of completed tiles
        // blocking interaction on the main thread.
        for (key, token, value) in self.rx.try_iter().take(8) {
            if s.active.get(&key).is_some_and(|t| Arc::ptr_eq(t, &token)) {
                s.active.remove(&key);
                out.push((key, value));
            }
        }
        out
    }
}
impl<K: Copy + Eq + Hash, V> Drop for TilePool<K, V> {
    fn drop(&mut self) {
        let (lock, wake) = &*self.state;
        let mut s = lock.lock().unwrap();
        s.stop = true;
        for t in s.active.values() {
            t.store(true, Ordering::Relaxed);
        }
        s.queue.clear();
        wake.notify_all();
    }
}
pub(super) fn color_image(im: &image::RgbaImage) -> egui::ColorImage {
    egui::ColorImage::from_rgba_unmultiplied(
        [im.width() as usize, im.height() as usize],
        im.as_raw(),
    )
}
pub(super) fn texture_bytes(t: &egui::TextureHandle) -> usize {
    t.size()[0] * t.size()[1] * 4
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn latest_view_cancels_old_running_work_and_queue() {
        use std::sync::atomic::AtomicUsize;
        let ctx = egui::Context::default();
        let started = Arc::new(AtomicUsize::new(0));
        let s = started.clone();
        let pool = TilePool::new(
            2,
            &ctx,
            || Ok(()),
            move |_, key: &'static str, cancel| {
                s.fetch_add(1, Ordering::Relaxed);
                if key == "old" {
                    for _ in 0..200 {
                        if cancel.load(Ordering::Relaxed) {
                            return Err(anyhow!("cancelled"));
                        }
                        thread::sleep(Duration::from_millis(2));
                    }
                }
                Ok(key)
            },
        );
        pool.set(&["old", "old queued"]);
        let deadline = Instant::now() + Duration::from_secs(2);
        while started.load(Ordering::Relaxed) == 0 && Instant::now() < deadline {
            thread::sleep(Duration::from_millis(1));
        }
        pool.set(&["new", "new2"]);
        let mut done = Vec::new();
        let deadline = Instant::now() + Duration::from_secs(2);
        while done.len() < 2 && Instant::now() < deadline {
            done.extend(pool.poll().into_iter().map(|(k, v)| {
                assert_eq!(k, v.unwrap());
                k
            }));
            thread::sleep(Duration::from_millis(2));
        }
        done.sort();
        assert_eq!(done, ["new", "new2"]);
    }
}
