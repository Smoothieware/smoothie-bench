//! Network console receiver for the pinned x86-64 build. YModem::_inbyte promotes signed
//! char to int. Each valid sequence/complement pair contains a negative byte, so this
//! build can negotiate, reject and cancel, but never opens the destination file.
use super::{Ctx, Reply};
use crate::net::ConsoleId;

struct Receiver<'a> {
    ctx: &'a Ctx,
    id: ConsoleId,
}

impl Receiver<'_> {
    async fn byte(&self, timeout_us: u64) -> Result<Option<u8>, ()> {
        let until = self.ctx.with(|b| {
            let at = b.io.now_us.saturating_add(timeout_us);
            b.wake_at = Some(at);
            at
        });
        self.ctx
            .wait_until(|b| {
                b.io.now_us >= until
                    || b.consoles.get(&self.id).and_then(|c| c.capture.as_ref()).is_none_or(|q| !q.is_empty())
            })
            .await;
        self.ctx.with(|b| {
            b.wake_at = None;
            let queue = b.consoles.get_mut(&self.id).and_then(|c| c.capture.as_mut()).ok_or(())?;
            Ok(queue.pop_front())
        })
    }

    async fn drain(&self) -> Result<(), ()> {
        while self.byte(1_500_000).await?.is_some() {}
        Ok(())
    }

    async fn negotiate(&self, reply: &mut Reply) -> Result<i32, ()> {
        let mut prompt = "C";
        let mut attempts = 0;
        loop {
            if attempts == 16 {
                if prompt != "C" {
                    self.drain().await?;
                    reply.raw("\x18\x18\x18");
                    return Ok(-2);
                }
                prompt = "\x15";
                attempts = 0;
            }
            if !prompt.is_empty() {
                reply.raw(prompt);
            }
            attempts += 1;
            match self.byte(2_000_000).await? {
                Some(24) if self.byte(1_000_000).await? == Some(24) => {
                    self.drain().await?;
                    reply.raw("\x06");
                    return Ok(-1);
                }
                Some(4) => {
                    reply.raw("\x06");
                    prompt = "C";
                    attempts = 0;
                }
                Some(start @ (1 | 2)) => {
                    // The pinned receiver cannot accept this frame. Consume even high
                    // bytes before rejecting so a split tail cannot exhaust retries.
                    let length = if start == 1 { 128 } else { 1024 };
                    let check = if prompt == "C" { 2 } else { 1 };
                    for _ in 0..length + 2 + check {
                        if self.byte(1_000_000).await?.is_none() {
                            break;
                        }
                    }
                    self.drain().await?;
                    reply.raw("\x15");
                    prompt = "";
                    attempts = 0;
                }
                _ => {}
            }
        }
    }
}

pub(super) async fn receive(ctx: &Ctx, id: ConsoleId, verbose: bool, reply: &mut Reply) {
    reply.no_response = !verbose;
    if verbose {
        reply.print("start ymodem transfer\n");
        ctx.sleep_us(2_000_000, false).await;
    }
    ctx.with(|b| {
        if let Some(console) = b.consoles.get_mut(&id) {
            console.capture = Some(Default::default());
        }
    });
    let result = Receiver { ctx, id }.negotiate(reply).await;
    ctx.with(|b| {
        if let Some(console) = b.consoles.get_mut(&id) {
            console.capture = None;
        }
    });
    if let (true, Ok(code)) = (verbose, result) {
        reply.print(format!("download failed with error {code}\n"));
    }
}
