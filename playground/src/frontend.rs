use crate::Error;
use iced::{Element, Event, Font, Size, Subscription, Task};
use iced::keyboard::{Event as KeyboardEvent, Key, Modifiers};
use iced::time::{self, Duration};
use iced::widget::Row;
use iced::window::Event as WindowEvent;

mod input;
mod output;

pub struct Config {
    pub session_dir: String,
    pub length_limit: usize,
}

const DEFAULT_MONO_FONT: Font = Font::with_name("Space Mono");

pub fn run(config: Config) {
    iced::application(move || boot(&config), update, view)
        .font(include_bytes!("../resources/SpaceMono-Bold.ttf"))
        .font(include_bytes!("../resources/SpaceMono-BoldItalic.ttf"))
        .font(include_bytes!("../resources/SpaceMono-Italic.ttf"))
        .font(include_bytes!("../resources/SpaceMono-Regular.ttf"))
        .default_font(DEFAULT_MONO_FONT)
        .subscription(|_| Subscription::batch([
            time::every(Duration::from_millis(100)).map(|_| Message::Tick),
            iced::event::listen().map(|event| match event {
                Event::Keyboard(KeyboardEvent::KeyPressed { key, modifiers, .. }) => Message::KeyPressed { key, modifiers },
                Event::Window(WindowEvent::Opened { size, .. } | WindowEvent::Resized(size)) => Message::WindowResized(size),
                _ => Message::None,
            }),
        ]))
        .run().unwrap();
}

struct Context {
    input_context: input::Context,
    output_context: output::Context,
}

enum Message {
    Tick,
    KeyPressed { key: Key, modifiers: Modifiers },
    WindowResized(Size),
    InputMessage(input::Message),
    OutputMessage(output::Message),
    None,
}

fn boot(config: &Config) -> Context {
    Context {
        input_context: input::boot(config.length_limit),
        output_context: output::boot(&config.session_dir),
    }
}

fn update(context: &mut Context, message: Message) -> Task<Message> {
    todo!()
}

fn view<'a>(context: &'a Context) -> Element<'a, Message> {
    Row::from_vec(vec![
        input::view(&context.input_context).map(Message::InputMessage),
        output::view(&context.output_context).map(Message::OutputMessage),
    ]).into()
}

