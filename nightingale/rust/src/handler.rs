//! How calls from Dart are run.

#[cfg(not(target_family = "wasm"))]
pub use threads::*;
#[cfg(target_family = "wasm")]
pub use web::*;

#[cfg(not(target_family = "wasm"))]
mod threads {
    /// On threads of their own, as flutter_rust_bridge does without this
    pub type Handler =
        flutter_rust_bridge::DefaultHandler<flutter_rust_bridge::for_generated::SimpleThreadPool>;

    pub fn new() -> Handler {
        flutter_rust_bridge::DefaultHandler::new_simple(Default::default())
    }
}

/// In a browser, one after the other on the only thread. flutter_rust_bridge would have
/// workers, which need a nightly Rust, and headers from the server that not every one can
/// send.
#[cfg(target_family = "wasm")]
mod web {
    use flutter_rust_bridge::for_generated::{
        BaseCodec, Executor, NoOpErrorListener, SimpleExecutor, SimpleHandler, TaskContext,
        TaskInfo, TaskRetFutTrait, TransferClosure,
    };
    use flutter_rust_bridge::{BaseThreadPool, SimpleAsyncRuntime};
    use std::future::Future;

    pub type Handler = SimpleHandler<OneThread, NoOpErrorListener>;

    pub fn new() -> Handler {
        let inner = SimpleExecutor::new(NoOpErrorListener, NoThreads, SimpleAsyncRuntime);
        SimpleHandler::new(OneThread(inner), NoOpErrorListener)
    }

    pub struct NoThreads;

    impl BaseThreadPool for NoThreads {
        fn execute(&self, _: TransferClosure<wasm_bindgen::JsValue>) {
            unreachable!("OneThread runs everything itself.")
        }
    }

    pub struct OneThread(SimpleExecutor<NoOpErrorListener, NoThreads, SimpleAsyncRuntime>);

    impl Executor for OneThread {
        fn execute_normal<Rust2DartCodec, TaskFn>(&self, task_info: TaskInfo, task: TaskFn)
        where
            TaskFn: FnOnce(TaskContext) -> Result<Rust2DartCodec::Message, Rust2DartCodec::Message>
                + Send
                + 'static,
            Rust2DartCodec: BaseCodec,
        {
            let later = move |context| async move { task(context) };
            self.0
                .execute_async::<Rust2DartCodec, _, _>(task_info, later)
        }

        fn execute_sync<Rust2DartCodec, SyncTaskFn>(
            &self,
            task_info: TaskInfo,
            sync_task: SyncTaskFn,
        ) -> Rust2DartCodec::Message
        where
            SyncTaskFn: FnOnce() -> Result<Rust2DartCodec::Message, Rust2DartCodec::Message>,
            Rust2DartCodec: BaseCodec,
        {
            (self.0).execute_sync::<Rust2DartCodec, _>(task_info, sync_task)
        }

        fn execute_async<Rust2DartCodec, TaskFn, TaskRetFut>(
            &self,
            task_info: TaskInfo,
            task: TaskFn,
        ) where
            TaskFn: FnOnce(TaskContext) -> TaskRetFut + Send + 'static,
            TaskRetFut: Future<Output = Result<Rust2DartCodec::Message, Rust2DartCodec::Message>>
                + TaskRetFutTrait,
            Rust2DartCodec: BaseCodec,
        {
            self.0
                .execute_async::<Rust2DartCodec, _, _>(task_info, task)
        }
    }
}
