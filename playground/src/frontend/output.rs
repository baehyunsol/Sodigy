use crate::{Error, Session, SessionId};
use iced::{Element, Task};
use iced::widget::Column;

pub struct Context {
    session_dir: String,

    // If the id and session are different, it'll update the session.
    // The id is updated by the parent.
    session_id: Option<SessionId>,
    session: Option<Session>,

    curr_tab: Tab,
    tick_count: usize,
}

pub enum Message {
    Tick,
}

pub enum Tab {
    Compile,
    Run,
    Bytecode,
    Rust,
}

pub fn boot(session_dir: &str) -> Context {
    Context {
        session_dir: session_dir.to_string(),
        session_id: None,
        session: None,
        curr_tab: Tab::Compile,
        tick_count: 0,
    }
}

pub fn update(context: &mut Context, message: Message) -> Task<Message> {
    match try_update(context, message) {
        Ok(task) => task,
        Err(e) => todo!(),
    }
}

fn try_update(context: &mut Context, message: Message) -> Result<Task<Message>, Error> {
    match message {
        Message::Tick => {
            context.tick_count += 1;

            // The session view is updated every 0.8 seconds.
            if context.tick_count % 8 == 0 && let Some(session_id) = context.session_id {
                if let Some(session) = &context.session && session.compile_result.is_some() {
                    // It's already complete!
                } else {
                    context.session = Some(session_id.load(&context.session_dir)?);
                }
            }
        },
    }

    Ok(Task::none())
}

pub fn view<'a>(context: &Context) -> Element<'a, Message> {
    let tab = match &context.curr_tab {
        Tab::Compile => render_compile_tab(context),
        Tab::Run => render_run_tab(context),
        Tab::Bytecode => render_bytecode_tab(context),
        Tab::Rust => render_rust_tab(context),
    };

    Column::from_vec(vec![
        render_tabs(context),
        tab,
    ]).into()
}

