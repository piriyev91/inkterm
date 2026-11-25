//! The Settings file writer (P-3): one worker thread runs the writes of the window in
//! submission order, so the fsyncs and the comment-preserving edit stay off the main thread.
//!
//! The window submits a [`WriteJob`] (its change and the text it last showed). The worker runs
//! it and posts the [`Completed`] result to the event loop; the window applies that result on
//! the main thread (`SettingsWindow::write_done`): the model, the reload hand-off (which tells
//! the watcher the bytes, so the own write is skipped), the preview end of a drag and the
//! banner. One worker and a FIFO channel keep the writes in order: the last value wins.
//!
//! [`Writer::Inline`] runs each write on the calling thread at once. The debug self-test uses it
//! (its checks read the file straight after a control fires); the app never does.

use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::thread::JoinHandle;
use std::time::Duration;

use inkterm_config::settings::{WriteDone, WriteJob};

/// How long a text field or a toggle, or a colour-panel pick, waits after its last change
/// before it is written (FR-SET-4). A slider release is written at once.
pub(crate) const DEBOUNCE: Duration = Duration::from_millis(250);

/// How long [`Writer::shutdown`] waits for the queued writes at quit.
pub(crate) const SHUTDOWN_WAIT: Duration = Duration::from_secs(3);

/// What the window must do with a finished write besides the model update.
#[derive(Debug, Clone, PartialEq)]
pub struct Tag {
    /// The write ends a drag: its preview ends with it (`PreviewEnd`).
    pub ends_drag: bool,
    /// The rows showed messages when the write was submitted.
    pub had_messages: bool,
    /// The colour-panel pick the write came from (its sequence number); 0 for a slider release.
    pub seq: u64,
}

/// Whether the completion of a drag write ends the preview (F3): not when a newer colour pick
/// was made after it (it is staged or in flight), since that pick's own write ends the preview.
pub(crate) fn ends_preview(tag: &Tag, latest_pick: u64) -> bool {
    tag.ends_drag && (tag.seq == 0 || tag.seq == latest_pick)
}

/// A finished write, delivered to the main thread as `UserEvent::SettingsWrote`.
#[derive(Debug, Clone, PartialEq)]
pub struct Completed {
    pub tag: Tag,
    pub done: WriteDone,
}

/// Posts a completion to the event loop (from the worker thread).
pub type Post = Box<dyn Fn(Completed) + Send>;

/// The work of one queued write: the model's job, or a stand-in (tests).
pub(crate) type Run = Box<dyn FnOnce() -> WriteDone + Send>;

pub(crate) enum Msg {
    Job { key: String, tag: Tag, run: Run },
    Stop,
}

/// Runs one write. A panic in it becomes a failed completion (F2): the window settles it like
/// a refused write, and the worker goes on with the next job.
fn execute(key: String, tag: Tag, run: Run) -> Completed {
    let done = std::panic::catch_unwind(std::panic::AssertUnwindSafe(run)).unwrap_or_else(|_| {
        tracing::error!("settings: a config write panicked; reported as failed");
        WriteDone::failed(key, "the write failed unexpectedly".to_owned())
    });
    Completed { tag, done }
}

/// Runs the window's writes: on the worker thread, or inline.
pub(crate) enum Writer {
    Thread {
        tx: Sender<Msg>,
        exited: mpsc::Receiver<()>,
        handle: Option<JoinHandle<()>>,
    },
    Inline,
}

impl Writer {
    /// Starts the worker. Without a thread (the spawn fails) the writes run inline.
    pub(crate) fn thread(post: Post) -> Self {
        let (tx, rx) = mpsc::channel::<Msg>();
        let (exit_tx, exited) = mpsc::channel::<()>();
        let spawned = std::thread::Builder::new()
            .name("inkterm-settings-writer".to_owned())
            .spawn(move || {
                while let Ok(msg) = rx.recv() {
                    match msg {
                        Msg::Job { key, tag, run } => post(execute(key, tag, run)),
                        Msg::Stop => break,
                    }
                }
                let _ = exit_tx.send(());
            });
        match spawned {
            Ok(handle) => Self::Thread {
                tx,
                exited,
                handle: Some(handle),
            },
            Err(e) => {
                tracing::warn!("settings: cannot start the writer thread: {e}; writing inline");
                Self::Inline
            }
        }
    }

    /// Queues `job`. `Some` is the finished write when it ran inline; a queued write comes back
    /// later through the post.
    pub(crate) fn submit(&self, job: WriteJob, tag: Tag) -> Option<Completed> {
        let key = job.key();
        self.queue(key, tag, Box::new(move || job.run()))
    }

    /// Queues `run` for `key` (see [`Self::submit`]).
    pub(crate) fn queue(&self, key: String, tag: Tag, run: Run) -> Option<Completed> {
        match self {
            Self::Thread { tx, .. } => match tx.send(Msg::Job { key, tag, run }) {
                // The worker is gone: the write still happens, here.
                Err(mpsc::SendError(Msg::Job { key, tag, run })) => Some(execute(key, tag, run)),
                Ok(()) | Err(mpsc::SendError(Msg::Stop)) => None,
            },
            Self::Inline => Some(execute(key, tag, run)),
        }
    }

    /// Stops the worker after the queued writes, waiting at most `wait`. True when it finished.
    pub(crate) fn shutdown(&mut self, wait: Duration) -> bool {
        let Self::Thread { tx, exited, handle } = self else {
            return true;
        };
        let _ = tx.send(Msg::Stop);
        let finished = match exited.recv_timeout(wait) {
            Ok(()) | Err(RecvTimeoutError::Disconnected) => true,
            Err(RecvTimeoutError::Timeout) => false,
        };
        if finished && let Some(h) = handle.take() {
            let _ = h.join();
        }
        if !finished {
            tracing::warn!("settings: the writer did not finish in time");
        }
        finished
    }
}

impl Drop for Writer {
    fn drop(&mut self) {
        let _ = self.shutdown(SHUTDOWN_WAIT);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use inkterm_config::Config;
    use inkterm_config::schema::Val;
    use inkterm_config::settings::Settings;
    use inkterm_config::store::{Change, Policy};
    use std::cell::RefCell;
    use std::os::unix::fs::MetadataExt as _;
    use std::path::PathBuf;
    use std::rc::Rc;

    const START: &str = "[lamp]\nbrightness = 0.5\n";

    /// The reloads of a model: the bytes handed over and whether the load was good.
    type Reloads = Rc<RefCell<Vec<(Vec<u8>, bool)>>>;

    /// A model on a temp file holding `START`, its reloads collected in the returned list.
    fn model_with(dir: &tempfile::TempDir) -> (PathBuf, Settings, Reloads) {
        let path = dir.path().join("inkterm.toml");
        std::fs::write(&path, START).unwrap();
        let uid = std::fs::metadata(dir.path()).unwrap().uid();
        let seen = Rc::new(RefCell::new(Vec::new()));
        let sink = Rc::clone(&seen);
        let s = Settings::new(
            path.clone(),
            Policy { uid },
            Config::default(),
            Box::new(move |r, b| sink.borrow_mut().push((b.to_vec(), r.is_ok()))),
        );
        (path, s, seen)
    }

    fn model() -> (tempfile::TempDir, PathBuf, Settings) {
        let dir = tempfile::tempdir().unwrap();
        let (path, s, _) = model_with(&dir);
        (dir, path, s)
    }

    fn brightness(v: f32) -> Change {
        Change::set("lamp.brightness", Val::Float(v))
    }

    fn tag() -> Tag {
        Tag {
            ends_drag: false,
            had_messages: false,
            seq: 0,
        }
    }

    /// A worker whose completions go to a channel the test reads.
    fn thread_writer() -> (Writer, mpsc::Receiver<Completed>) {
        let (ctx, crx) = mpsc::channel();
        let w = Writer::thread(Box::new(move |c| {
            let _ = ctx.send(c);
        }));
        assert!(
            matches!(w, Writer::Thread { .. }),
            "the worker thread starts"
        );
        (w, crx)
    }

    #[test]
    fn queued_writes_run_in_order_and_the_last_one_wins() {
        let (_dir, path, s) = model();
        let (mut w, crx) = thread_writer();
        // Three writes of one key, all prepared on the text the window showed.
        for v in [0.6, 0.7, 0.8] {
            let job = s.begin(&brightness(v), None).expect("editable");
            assert!(
                w.submit(job, tag()).is_none(),
                "a queued write is not inline"
            );
        }
        let mut got = Vec::new();
        for _ in 0..3 {
            let c = crx
                .recv_timeout(Duration::from_secs(10))
                .expect("a completion");
            got.push(c);
        }
        // Completions arrive in submission order, each one a successful write.
        let keys: Vec<&str> = got.iter().map(|c| c.done.key()).collect();
        assert_eq!(keys, ["lamp.brightness"; 3]);
        // The file holds the last value.
        assert!(
            std::fs::read_to_string(&path)
                .unwrap()
                .contains("brightness = 0.8")
        );
        assert!(w.shutdown(Duration::from_secs(10)));
    }

    #[test]
    fn shutdown_flushes_the_queued_writes() {
        // Quit: the writes queued before the stop are all written, nothing is dropped.
        let (_dir, path, s) = model();
        let (mut w, _crx) = thread_writer();
        for v in [0.1, 0.2, 0.3] {
            let job = s.begin(&brightness(v), None).expect("editable");
            w.submit(job, tag());
        }
        assert!(w.shutdown(Duration::from_secs(10)));
        assert!(
            std::fs::read_to_string(&path)
                .unwrap()
                .contains("brightness = 0.3")
        );
        // A stopped worker takes no more jobs of its own: the write still happens, inline.
        let job = s.begin(&brightness(0.4), None).expect("editable");
        let c = w.submit(job, tag()).expect("inline after the stop");
        assert_eq!(c.done.key(), "lamp.brightness");
        assert!(
            std::fs::read_to_string(&path)
                .unwrap()
                .contains("brightness = 0.4")
        );
    }

    #[test]
    fn a_completion_carries_the_reload_result_and_the_written_bytes() {
        // The window applies the completion on the main thread: the reload gets the bytes that
        // were written, so the watcher can skip its own write by hash.
        let dir = tempfile::tempdir().unwrap();
        let (path, mut s, reloads) = model_with(&dir);
        let (mut w, crx) = thread_writer();
        let job = s.begin(&brightness(0.9), None).expect("editable");
        w.submit(job, tag());
        let c = crx
            .recv_timeout(Duration::from_secs(10))
            .expect("a completion");
        assert!(s.finish(c.done).written);
        let seen = reloads.borrow();
        assert_eq!(seen.len(), 1, "one reload for the write");
        assert!(seen[0].1, "the reload is a good load");
        assert_eq!(
            seen[0].0,
            std::fs::read(&path).unwrap(),
            "the bytes written"
        );
        assert!(w.shutdown(Duration::from_secs(10)));
    }

    #[test]
    fn a_failed_write_comes_back_as_an_error_and_is_not_reloaded() {
        // The file turns into text the store refuses between the job and its run: the completion
        // carries the error, the file is left as it is and nothing is reloaded.
        let dir = tempfile::tempdir().unwrap();
        let (path, mut s, reloads) = model_with(&dir);
        let (mut w, crx) = thread_writer();
        let job = s.begin(&brightness(0.9), None).expect("editable");
        std::fs::write(&path, "[lamp\nbrightness = \n").unwrap();
        w.submit(job, tag());
        let c = crx
            .recv_timeout(Duration::from_secs(10))
            .expect("a completion");
        let out = s.finish(c.done);
        assert!(!out.written);
        assert!(out.error.is_some_and(|e| !e.is_empty()));
        assert!(reloads.borrow().is_empty());
        assert_eq!(
            std::fs::read_to_string(&path).unwrap(),
            "[lamp\nbrightness = \n"
        );
        assert!(w.shutdown(Duration::from_secs(10)));
    }

    #[test]
    fn the_inline_writer_completes_at_once() {
        let (_dir, path, mut s) = model();
        let w = Writer::Inline;
        let job = s.begin(&brightness(0.25), None).expect("editable");
        let c = w.submit(job, tag()).expect("the write is done");
        assert!(s.finish(c.done).written);
        assert!(
            std::fs::read_to_string(&path)
                .unwrap()
                .contains("brightness = 0.25")
        );
    }

    #[test]
    fn a_panicking_write_is_reported_as_failed_and_the_worker_goes_on() {
        // F2: the panic becomes a failed completion (the error path clears the preview and the
        // dragging state), and the next job still runs on the same worker.
        let dir = tempfile::tempdir().unwrap();
        let (path, mut s, reloads) = model_with(&dir);
        let (mut w, crx) = thread_writer();
        let run: Run = Box::new(|| panic!("boom"));
        assert!(w.queue("lamp.brightness".to_owned(), tag(), run).is_none());
        let c = crx
            .recv_timeout(Duration::from_secs(10))
            .expect("a completion");
        assert_eq!(c.done.key(), "lamp.brightness");
        let out = s.finish(c.done);
        assert!(!out.written);
        assert!(out.error.is_some_and(|e| !e.is_empty()));
        assert!(reloads.borrow().is_empty());
        let job = s.begin(&brightness(0.7), None).expect("editable");
        w.submit(job, tag());
        let c = crx
            .recv_timeout(Duration::from_secs(10))
            .expect("a completion after the panic");
        assert!(s.finish(c.done).written);
        assert!(
            std::fs::read_to_string(&path)
                .unwrap()
                .contains("brightness = 0.7")
        );
        assert!(w.shutdown(Duration::from_secs(10)));
    }

    #[test]
    fn shutdown_twice_is_idempotent() {
        // F1: the app calls the shutdown from quit and again from the exit hook.
        let (_dir, _path, _s) = model();
        let (mut w, _crx) = thread_writer();
        assert!(w.shutdown(Duration::from_secs(10)));
        assert!(
            w.shutdown(Duration::from_secs(10)),
            "the second call returns at once"
        );
    }

    #[test]
    fn a_superseded_colour_pick_does_not_end_the_preview() {
        // F3: a pick's write that finishes after a newer pick was made keeps the preview.
        let pick = |seq| Tag {
            ends_drag: true,
            had_messages: false,
            seq,
        };
        assert!(
            ends_preview(&pick(3), 3),
            "the latest pick ends the preview"
        );
        assert!(!ends_preview(&pick(3), 4), "a newer pick keeps it");
        assert!(ends_preview(&pick(0), 4), "a slider release ends it");
        let plain = Tag {
            ends_drag: false,
            had_messages: false,
            seq: 0,
        };
        assert!(
            !ends_preview(&plain, 4),
            "a write outside a drag never ends one"
        );
    }
}
