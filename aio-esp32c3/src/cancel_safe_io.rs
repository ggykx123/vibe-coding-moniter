#![allow(unused)]

use embedded_io_async::{Error, ErrorType, Read, Write};
// type Cipher = embedded_tls::Aes128GcmSha256;
// type Socket = FromFutures<TcpStream>;

// tls.read
// let mut stored = None;
// while true {
//     let fut = match stored.take() {
//         Some(v) => v,
//         None => tls.read_buffered(),
//         // cannot borrow `tls` as mutable more than once at a time
//         // `tls` was mutably borrowed here in the previous iteration of the loop
//     };
//     // select!(fut, timeout);
//     // do something
//     stored = Some(fut);
// }

// todo!()

//  Write + ErrorType
struct CancelSafeIo<W> {
    writer: W,
}
impl<W: ErrorType> ErrorType for CancelSafeIo<W> {
    type Error = <W as ErrorType>::Error;
}
impl<W: ErrorType + Write> Write for CancelSafeIo<W> {
    async fn write(&mut self, buf: &[u8]) -> Result<usize, Self::Error> {
        self.writer.write(buf).await
    }
    async fn flush(&mut self) -> Result<(), Self::Error> {
        self.writer.flush().await
    }
}
// static READ_BUF_MUTEX = Mutex

// impl Read for CancelSafeTls<'_> {
//     async fn read(&mut self, buf: &mut [u8]) -> Result<usize, Self::Error> {
//         // 如何让 connection_runner 去读东西回来？
//         // 相当于，需要维护一个这样的“东西”。可以向 connection_runner 发送自己的“需求”，大概就是发送 &mut buf。让 connection_runner 帮助自己填充这个 buf。
//         Ok(self.1.read(buf).await)
//     }
// }
impl<W: ErrorType> CancelSafeIo<W> {
    fn create(
        reader: W,
        writer: W,
    ) -> (
        Self,
        impl Future<Output = Result<(), <W as ErrorType>::Error>>,
    ) {
        (Self { writer }, async move { loop {} })
    }
}
// // 为了让它 cancel safe，我们有如下设想：搞出一个 conn_runner 持续 read，在函数退出前 select(conn_runner , task)  ，这样的话确保 conn_runner 和这个 Socket 以及整个 task 一起销毁。// 主要就是保证 read 操作不要被 cancel
// impl<'a> CancelSafeTls<'a> {
//     fn create(
//         tls: &'a mut TlsConnection<'a, Socket, Cipher>,
//         pipe: &'a mut pipe::Pipe<CriticalSectionRawMutex, 32>,
//     ) -> (Self, impl Future<Output = Result<(), TlsError>> + 'a) {
//         let (mut reader, writer) = tls.split();
//         let (p_reader, p_writer) = pipe.split();
//         (Self(writer, p_reader), async move {
//             // inside connection_runner
//             loop {
//                 // 等待锁住
//                 let mut read_buffer = reader.read_buffered().await?;
//                 // peek一下，然后存进去
//                 // 解锁
//                 // let n = p_writer.write(read_buffer.peek_all()).await;
//                 // read_buffer.pop(n);
//             }
//         })
//     }
// }
