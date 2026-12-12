use super::{black, gray, set_bg, white};
use iced::{Background, Element, Size};
use iced::border::{Border, Radius};
use iced::widget::{Container, Row, Scrollable, text};
use iced::widget::button::{Button, Status as ButtonStatus, Style as ButtonStyle};

pub trait SPTab: Copy + Eq {
    fn all_tabs() -> &'static [Self];
    fn name(&self) -> &'static str;
}

pub trait TabMessage {
    type Tab;

    fn open_tab(tab: Self::Tab) -> Self;
}

pub fn render_tabs<'a, 'b, Tab: SPTab + 'static, Message: Clone + TabMessage<Tab=Tab> + 'b>(curr_tab: Tab, has_popup: bool, zoom: f32, window_size: Size) -> Element<'b, Message> {
    let tabs: Vec<Element<Message>> = Tab::all_tabs().iter().map(
        |tab| tab_button(tab.name(), *tab, *tab == curr_tab, has_popup, zoom).into()
    ).collect();

    Container::new(
        Scrollable::new(
            Row::from_vec(tabs)
                .padding(8.0 * zoom)
                .spacing(8.0 * zoom)
        )
            .horizontal()
    )
        .width(window_size.width)
        .style(|_| set_bg(gray(0.3)))
        .into()
}

fn tab_button<'a, 'b, Tab: SPTab, Message: TabMessage<Tab=Tab> + 'b>(title: &'a str, tab: Tab, is_selected: bool, has_popup: bool, zoom: f32) -> Button<'b, Message> {
    let mut button = Button::new(
        text!("{title}")
            .color(if is_selected { black() } else { white() })
            .size(12.0 * zoom)
    )
        .width(if is_selected { 160.0 * zoom } else { 80.0 * zoom })
        .height(30.0 * zoom)
        .padding(6.0 * zoom)
        .on_press(Message::open_tab(tab))
        .style(
            move |_, status| ButtonStyle {
                background: Some(Background::Color(match status {
                    ButtonStatus::Hovered => gray(0.6),
                    _ if is_selected => white(),
                    _ => black(),
                })),
                text_color: white(),
                border: Border {
                    color: white(),
                    width: 0.0,
                    radius: Radius::new(30.0 * zoom),
                },
                shadow: Default::default(),
                snap: false,
            }
        );

    if has_popup {
        button = button.on_press_maybe(None);
    }

    button
}

