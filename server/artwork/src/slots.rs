use tokio::sync::{Mutex, MutexGuard, Notify, Semaphore, SemaphorePermit};

const MAX_DOWNLOADS: usize = 6;
const MAX_ENCODES: usize = 2;

pub(crate) struct Slots {
    downloads: Semaphore,
    background: Mutex<()>,
    idle: Notify,
    encodes: Semaphore,
}

impl Slots {
    pub fn new() -> Self {
        Self {
            downloads: Semaphore::new(MAX_DOWNLOADS),
            background: Mutex::new(()),
            idle: Notify::new(),
            encodes: Semaphore::new(MAX_ENCODES),
        }
    }

    async fn when_idle(&self) -> MutexGuard<'_, ()> {
        let guard = self.background.lock().await;
        while self.downloads.available_permits() < MAX_DOWNLOADS || self.encodes.available_permits() < MAX_ENCODES {
            self.idle.notified().await;
        }
        guard
    }

    pub async fn process<T>(&self, background: bool, promoted: &Notify, work: impl AsyncFnOnce(SemaphorePermit<'_>) -> T) -> T {
        let _background = if background {
            tokio::select! {
                guard = self.when_idle() => Some(guard),
                () = promoted.notified() => None,
            }
        } else {
            None
        };
        let permit = self.downloads.acquire().await.expect("download slots stay open");
        let result = work(permit).await;
        self.idle.notify_one();
        result
    }

    pub async fn encode(&self, download: SemaphorePermit<'_>) -> SemaphorePermit<'_> {
        let permit = self.encodes.acquire().await.expect("encode slots stay open");
        drop(download);
        permit
    }
}

#[tokio::test]
async fn speculative_work_waits_for_idle_unless_a_viewer_needs_it() {
    let slots = Slots::new();
    let visible = Notify::new();
    let promoted = Notify::new();
    let speculative = Notify::new();
    let finish = Notify::new();
    let current = slots.process(false, &visible, async |download| {
        let _encode = slots.encode(download).await;
        finish.notified().await;
    });
    let requested = slots.process(true, &promoted, async |_| 1);
    let queued = slots.process(true, &speculative, async |_| 2);
    tokio::pin!(current, requested, queued);

    assert!(futures::poll!(&mut current).is_pending());
    assert_eq!(slots.downloads.available_permits(), MAX_DOWNLOADS);
    assert_eq!(slots.encodes.available_permits(), MAX_ENCODES - 1);
    assert!(futures::poll!(&mut requested).is_pending());
    promoted.notify_one();
    assert_eq!(futures::poll!(&mut requested), std::task::Poll::Ready(1));
    assert!(futures::poll!(&mut queued).is_pending());
    finish.notify_one();
    current.await;
    assert_eq!(futures::poll!(&mut queued), std::task::Poll::Ready(2));
}
