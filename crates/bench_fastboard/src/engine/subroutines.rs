//! Subroutines (`CommandShell::subroutines_cmd`): `o NAME sub` starts a definition on the sending console, every
//! following line from it is stored (the command thread rewrites it to `o NAME subdef LINE`) until
//! `o NAME endsub`; `call` runs the lines with their output discarded, `list` prints them, `save` writes
//! `NAME.sub` in the working directory.
use super::config_set::shift_parameter;
use super::{dispatch, Ctx, Reply, Sink, Source};

/// The line the command thread dispatches for `line` from `source`: unchanged, or `o NAME subdef LINE` while that
/// source is defining a subroutine (except `o ...` lines, passed as they are).
pub fn rewrite(b: &super::Board, source: Source, line: &str) -> Option<String> {
    let (_, name) = b.subroutine_defs.iter().find(|(s, _)| *s == source)?;
    if line.len() >= 2 && line.starts_with("o ") {
        return None;
    }
    Some(format!("o {name} subdef {line}"))
}

fn definition(b: &super::Board, source: Source) -> String {
    b.subroutine_defs.iter().find(|(s, _)| *s == source).map(|(_, n)| n.clone()).unwrap_or_default()
}

fn set_definition(b: &mut super::Board, source: Source, name: &str) {
    b.subroutine_defs.retain(|(s, _)| *s != source);
    if !name.is_empty() {
        b.subroutine_defs.push((source, name.to_owned()));
    }
}

/// `o NAME sub|subdef|endsub|call|list|save`.
pub async fn command(ctx: &Ctx, source: Source, args: &str, reply: &mut Reply) {
    let mut params = args.to_owned();
    let name = shift_parameter(&mut params);
    if name.is_empty() {
        reply.print("error:need a number or name\n");
        reply.no_response = true;
        return;
    }
    let cmd = shift_parameter(&mut params);
    if cmd.is_empty() {
        reply.print("error:need one of sub, endsub, call, list or save\n");
        reply.no_response = true;
        return;
    }
    let lines = ctx.with(|b| b.subroutines.get(&name).cloned());
    let undefined = |reply: &mut Reply| {
        reply.print(format!("error: Subroutine {name} is not defined\n"));
        reply.no_response = true;
    };
    match cmd.as_str() {
        "call" => {
            let Some(lines) = lines else { return undefined(reply) };
            for line in lines {
                let mut null = Reply::new(Sink::Null);
                Box::pin(dispatch::dispatch_line(ctx, Source::Internal, &line, &mut null)).await;
            }
        }
        "sub" => ctx.with(|b| {
            if definition(b, source).is_empty() {
                set_definition(b, source, &name);
                b.subroutines.insert(name.clone(), Vec::new());
            } else {
                reply.print(format!("error: Already defining a Subroutine {name}\n"));
                reply.no_response = true;
            }
        }),
        "subdef" => ctx.with(|b| {
            let defining = !definition(b, source).is_empty();
            match b.subroutines.get_mut(&name) {
                Some(l) if defining => {
                    if params.is_empty() {
                        reply.print("ok - empty line discarded\n");
                    } else {
                        l.push(params.clone());
                        reply.print(format!("ok - added line {}\n", l.len()));
                    }
                    reply.no_response = true;
                }
                _ => reply.print(format!("error: Subroutine {name} is not being defined\n")),
            }
        }),
        "endsub" => {
            ctx.with(|b| set_definition(b, source, ""));
            reply.print(format!("ok - ended sub {name}\n"));
            reply.no_response = true;
        }
        "list" => {
            let Some(lines) = lines else { return undefined(reply) };
            for line in lines {
                reply.print(format!("{line}\n"));
            }
        }
        "save" => {
            let Some(lines) = lines else { return undefined(reply) };
            let file = format!("{name}.sub");
            let mut text = format!("o {name} sub\n");
            for line in &lines {
                text.push_str(line);
                text.push('\n');
            }
            text.push_str("o ");
            text.push_str(&name);
            text.push_str(" endsub\n");
            let written = ctx.with(|b| b.sd.resolve_mut(&file)).map(|p| std::fs::write(p, text));
            if let Some(Ok(())) = written {
                reply.print(format!("ok - subroutine saved as {file}\n"));
                reply.no_response = true;
            } else {
                // ENOENT for a path the card refuses, EIO otherwise.
                let errno = if written.is_none() { 2 } else { 5 };
                reply.print(format!("error: could not open file {file}: {errno}\n"));
            }
        }
        _ => {
            reply.print(format!("error: Unknown o command {cmd}\n"));
            reply.no_response = true;
        }
    }
}
