// SPDX-License-Identifier: GPL-3.0-only

//! The screenshot picker in tablet mode: the picture of the screen, a little smaller than the
//! screen itself, and below it a bar with large buttons that never covers any of it.

use std::collections::HashMap;

use cosmic::Element;
use cosmic::iced::core::text::{Ellipsize, EllipsizeHeightLimit, Wrapping};
use cosmic::iced::{Alignment, Background, ContentFit, Length, Size};
use cosmic::theme;
use cosmic::widget::{button, column, container, icon, image, row, space, text};
use cosmic_client_toolkit::toplevel_info::ToplevelInfo;
use wayland_protocols::ext::foreign_toplevel_list::v1::client::ext_foreign_toplevel_handle_v1::ExtForeignToplevelHandleV1;

use super::rectangle_selection::DragState;
use super::region::{Edit, MARGIN, Region};
use super::screenshot::WindowGrid;
use crate::config::screenshot::ImageSaveLocation;
use crate::fl;
use crate::screenshot::{Choice, Msg, Rect, ScreenshotImage};

const BUTTON_WIDTH: f32 = 108.0;
const BUTTON_HEIGHT: f32 = 64.0;
/// Between the bar and the edge of the screen, where the home gesture starts.
const BAR_MARGIN: f32 = 28.0;
/// Between the preview of a window and the border that marks it.
const PREVIEW_PADDING: f32 = 5.0;
const TITLE_HEIGHT: f32 = 36.0;

pub struct Picker<'a> {
    pub choice: &'a Choice,
    /// Name of the screen that this is shown on
    pub output: &'a str,
    pub image: Option<&'a ScreenshotImage>,
    pub screen: Rect,
    pub can_capture_desktop: bool,
    pub windows: &'a [ToplevelInfo],
    pub selected_window: Option<&'a ExtForeignToplevelHandleV1>,
    pub previews: &'a HashMap<ExtForeignToplevelHandleV1, image::Handle>,
    /// The part to start with when "Region" is tapped
    pub rectangle: Rect,
}

pub fn view(picker: Picker<'_>) -> Element<'_, Msg> {
    let ready = match picker.choice {
        Choice::Output(_) => true,
        Choice::Rectangle(rect, _) => rect.dimensions().is_some(),
        Choice::Window => picker.selected_window.is_some(),
    };
    let bar = bar(&picker, ready);

    let content: Element<'_, Msg> = match (picker.choice, picker.image) {
        (Choice::Window, _) => windows(&picker),
        (_, None) => space::vertical().into(),
        (Choice::Rectangle(rect, _), Some(image)) => Region::new(
            image,
            picker.screen,
            Some(*rect),
            Edit::Frame(Box::new(|rect| {
                Msg::Choice(Choice::Rectangle(rect, DragState::None))
            })),
        )
        .into(),
        (Choice::Output(name), Some(image)) => Region::new(
            image,
            picker.screen,
            (name == picker.output).then_some(picker.screen),
            Edit::Tap(Msg::Choice(Choice::Output(picker.output.to_string()))),
        )
        .into(),
    };

    container(
        column::with_children([
            container(content)
                .width(Length::Fill)
                .height(Length::Fill)
                .into(),
            bar,
        ])
        .align_x(Alignment::Center),
    )
    .padding([0.0, 0.0, BAR_MARGIN, 0.0])
    .width(Length::Fill)
    .height(Length::Fill)
    .class(theme::Container::custom(|theme| {
        let background = theme.cosmic().background(false);
        container::Style {
            background: Some(Background::Color(background.base.into())),
            text_color: Some(background.on.into()),
            ..Default::default()
        }
    }))
    .into()
}

fn bar<'a>(picker: &Picker<'a>, ready: bool) -> Element<'a, Msg> {
    let spacing = theme::spacing();
    let key = |label: String, icon_name: &'static str, class, on_press| {
        button::custom(
            column::with_children([
                icon::from_name(icon_name).size(24).icon().into(),
                text::caption(label).wrapping(Wrapping::None).into(),
            ])
            .spacing(4)
            .width(Length::Fill)
            .align_x(Alignment::Center),
        )
        .padding([8, 4])
        .width(Length::FillPortion(1))
        .height(Length::Fixed(BUTTON_HEIGHT))
        .class(class)
        .on_press_maybe(on_press)
        .into()
    };
    let choice = |chosen| {
        if chosen {
            theme::Button::Standard
        } else {
            theme::Button::Icon
        }
    };
    let save = |location| ready.then_some(Msg::CaptureWithLocation(location));

    container(
        row::with_children([
            key(
                fl!("whole-screen"),
                "screenshot-screen-symbolic",
                choice(matches!(picker.choice, Choice::Output(_))),
                picker
                    .can_capture_desktop
                    .then(|| Msg::Choice(Choice::Output(picker.output.to_string()))),
            ),
            key(
                fl!("region"),
                "screenshot-selection-symbolic",
                choice(matches!(picker.choice, Choice::Rectangle(..))),
                picker
                    .can_capture_desktop
                    .then(|| Msg::Choice(Choice::Rectangle(picker.rectangle, DragState::None))),
            ),
            key(
                fl!("window"),
                "screenshot-window-symbolic",
                choice(matches!(picker.choice, Choice::Window)),
                Some(Msg::Choice(Choice::Window)),
            ),
            space::horizontal()
                .width(Length::Fixed(f32::from(spacing.space_m)))
                .into(),
            key(
                fl!("copy"),
                "edit-copy-symbolic",
                theme::Button::Icon,
                save(ImageSaveLocation::Clipboard),
            ),
            key(
                fl!("save"),
                "document-save-symbolic",
                theme::Button::Suggested,
                save(ImageSaveLocation::Pictures),
            ),
            key(
                fl!("cancel"),
                "window-close-symbolic",
                theme::Button::Icon,
                Some(Msg::Cancel),
            ),
        ])
        .spacing(spacing.space_xxs)
        .align_y(Alignment::Center),
    )
    .padding(spacing.space_xxs)
    .max_width(BUTTON_WIDTH * 6.0 + 100.0)
    .class(theme::Container::custom(|theme| {
        let cosmic = theme.cosmic();
        let component = &cosmic.background(false).component;
        container::Style {
            background: Some(Background::Color(component.base.into())),
            text_color: Some(component.on.into()),
            icon_color: Some(component.on.into()),
            border: cosmic::iced::Border {
                radius: cosmic.corner_radii.radius_m.into(),
                ..Default::default()
            },
            ..Default::default()
        }
    }))
    .into()
}

/// All windows of the screen. A tap chooses one, and the bar says what to do with it.
fn windows<'a>(picker: &Picker<'a>) -> Element<'a, Msg> {
    let (windows, previews, selected) = (picker.windows, picker.previews, picker.selected_window);
    if windows.is_empty() {
        return container(text::title4(fl!("no-windows")))
            .center(Length::Fill)
            .into();
    }

    let gap = f32::from(theme::spacing().space_s);
    let screen = Size::new(
        (picker.screen.right - picker.screen.left) as f32,
        (picker.screen.bottom - picker.screen.top) as f32,
    );
    container(cosmic::iced::widget::responsive(move |available| {
        let grid = WindowGrid::new(windows.len(), available, gap);
        column::with_children(windows.chunks(grid.columns).map(|windows| {
            row::with_children(windows.iter().map(|window| {
                let title = if window.title.is_empty() {
                    &window.app_id
                } else {
                    &window.title
                };
                // The button is as large as the preview, so that its border lies around the window
                let place = Size::new(
                    grid.cell.width - 2.0 * PREVIEW_PADDING,
                    grid.cell.height - 2.0 * PREVIEW_PADDING - TITLE_HEIGHT,
                );
                let (preview, size): (Element<'_, Msg>, _) =
                    match previews.get(&window.foreign_toplevel) {
                        Some(handle) => (
                            image::Image::new(handle.clone())
                                .width(Length::Fill)
                                .height(Length::Fill)
                                .into(),
                            match handle {
                                image::Handle::Rgba { width, height, .. } => {
                                    Size::new(*width as f32, *height as f32)
                                }
                                _ => place,
                            },
                        ),
                        None => (
                            container(space::vertical())
                                .width(Length::Fill)
                                .height(Length::Fill)
                                .class(theme::Container::Card)
                                .into(),
                            screen,
                        ),
                    };
                let size = ContentFit::Contain.fit(size, place);
                container(
                    column::with_children([
                        button::custom(preview)
                            .width(Length::Fixed(size.width + 2.0 * PREVIEW_PADDING))
                            .height(Length::Fixed(size.height + 2.0 * PREVIEW_PADDING))
                            .padding(PREVIEW_PADDING)
                            .class(theme::Button::Image)
                            .selected(selected == Some(&window.foreign_toplevel))
                            .on_press(Msg::WindowSelected(window.foreign_toplevel.clone()))
                            .into(),
                        container(
                            text::body(title)
                                .wrapping(Wrapping::None)
                                .ellipsize(Ellipsize::End(EllipsizeHeightLimit::Lines(1))),
                        )
                        .center_y(Length::Fixed(TITLE_HEIGHT))
                        .into(),
                    ])
                    .align_x(Alignment::Center),
                )
                .center_x(Length::Fixed(grid.cell.width))
                .center_y(Length::Fixed(grid.cell.height))
                .into()
            }))
            .spacing(grid.gap)
            .into()
        }))
        .width(Length::Fill)
        .spacing(grid.gap)
        .align_x(Alignment::Center)
        .into()
    }))
    .padding(MARGIN)
    .into()
}
