use super::text_editor_style;
use crate::Error;
use iced::{Element, Size, Task};
use iced::keyboard::{Key, Modifiers, key::Named as NamedKey};
use iced::widget::{Column, Row};
use iced::widget::text_editor::{
    Action as TextEditorAction,
    Binding,
    Content as TextEditorContent,
    KeyPress,
    TextEditor,
};

pub struct Context {
    length_limit: usize,
    curr_tab: Tab,
    code_editor_content: TextEditorContent,
    pub window_size: Size,
    zoom: f32,
}

pub enum Message {
    Tick,
    KeyPressed { key: Key, modifiers: Modifiers },
    EditCode(TextEditorAction),
    UpdateSession,
}

enum Tab {
    Input,
    View,
}

pub fn boot(length_limit: usize, window_size: Size) -> Context {
    Context {
        length_limit,
        curr_tab: Tab::Input,
        code_editor_content: TextEditorContent::new(),
        window_size,
        zoom: 1.0,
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
        Message::Tick => {},
        Message::KeyPressed { key, modifiers } => match (key.as_ref(), modifiers.control(), modifiers.alt(), modifiers.shift()) {
            _ => todo!(),
        },
    }
}

pub fn view<'a>(context: &'a Context) -> Element<'a, Message> {
    let tab = match &context.curr_tab {
        Tab::Input => render_input_tab(context),
        Tab::View => render_view_tab(context),
    };

    Column::from_vec(vec![
        render_tabs(context),
        tab,
    ]).into()
}

fn render_tabs<'a>(context: &Context) -> Element<'a, Message> {
    Row::from_vec(vec![]).into()  // TODO
}

fn render_input_tab<'a>(context: &'a Context) -> Element<'a, Message> {
    TextEditor::new(&context.code_editor_content)
        .size(context.zoom * 14.0)
        .on_action(Message::EditCode)
        .key_binding(|key_press| {
            let KeyPress { key, modifiers, .. } = &key_press;

            match (key.as_ref(), modifiers.control()) {
                (Key::Named(NamedKey::Enter), true) => Some(Binding::Sequence(vec![Binding::Unfocus, Binding::Custom(Message::UpdateSession)])),
                _ => Binding::from_key_press(key_press),
            }
        })
        .style(move |_, status| text_editor_style(status, context.zoom))
        .into()
}

fn render_view_tab<'a>(context: &Context) -> Element<'a, Message> {
    todo!()
}

