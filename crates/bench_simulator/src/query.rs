//! Carries large simulator query results separately from the control packet.
use bench_types::snapshot::CommandError;
use bench_wire::channel::ControlChannel;
use bench_wire::ipc::{QueryData, QueryReply, SimToMain, MAX_QUERY_BYTES};
use bench_workpiece::shm::map::{create_memfd, seal_size};
use std::fs::File;
use std::os::fd::AsRawFd;
use std::os::unix::fs::FileExt;

const INLINE_BYTES: usize = 64 * 1024;

pub(crate) fn reply(channel: &ControlChannel, id: u64, json: Result<String, CommandError>) {
    let mut file = None;
    let result = json.and_then(|json| {
        if json.len() < INLINE_BYTES {
            return Ok(QueryData::Inline(json));
        }
        if json.len() > MAX_QUERY_BYTES {
            return Err(CommandError::new("query.too_large", "the query response exceeds the size limit"));
        }
        let fd = create_memfd("smoothie-bench-query", json.len()).map_err(transfer_error)?;
        seal_size(&fd).map_err(transfer_error)?;
        let buffer = File::from(fd);
        buffer.write_all_at(json.as_bytes(), 0).map_err(transfer_error)?;
        file = Some(buffer);
        Ok(QueryData::File { bytes: json.len() as u32 })
    });
    let fd = file.as_ref().map(AsRawFd::as_raw_fd);
    let _ = channel.try_send_with_fds(id, &SimToMain::QueryReply(QueryReply { result }), fd.as_slice());
}

fn transfer_error(error: impl std::fmt::Display) -> CommandError {
    CommandError::new("query.transfer", error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use bench_wire::channel::Received;
    use std::os::fd::FromRawFd;

    #[test]
    #[allow(unsafe_code)]
    fn transfers_large_query_with_one_descriptor() {
        let (sender, receiver) = ControlChannel::pair().unwrap();
        let expected = format!("\"{}\"", "value".repeat(100_000));
        reply(&sender, 7, Ok(expected.clone()));
        let Received::Message { header, message: SimToMain::QueryReply(reply), fds } =
            receiver.recv::<SimToMain>(1000)
        else {
            panic!("expected query reply");
        };
        assert_eq!(header.request_id, 7);
        let [fd] = fds.as_slice() else { panic!("expected one file descriptor") };
        // SAFETY: the receiver owns this descriptor, and the raw integer has no destructor.
        let file = unsafe { File::from_raw_fd(*fd) };
        let QueryData::File { bytes } = reply.result.unwrap() else { panic!("expected file") };
        let mut body = vec![0; bytes as usize];
        file.read_exact_at(&mut body, 0).unwrap();
        assert_eq!(body, expected.as_bytes());
    }
}
