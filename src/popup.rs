// SPDX-License-Identifier: GPL-3.0-only

//! Popup opened by clicking the applet: one section per component,
//! each with a header, a larger run chart and a color legend.

use cosmic::{
    Action, Element, Theme,
    iced::{Alignment, Length, Rectangle, Size, Vector, core::window, widget::text::Wrapping},
    surface::action::{LiveSettings, app_popup, destroy_popup},
    widget::{Column, Row, button, container, icon, text},
};

use crate::{
    applet::{Message, SystemMonitorApplet, base_background},
    color::Color,
    components::{
        gpu::GpuData,
        run::{SimpleHistoryChart, SuperimposedHistoryChart},
        storage::{self, Drive},
        temp::{self, format_celsius},
    },
    config::{ComponentConfig, CpuView, IoView, PercentView},
    fl,
    views::format_bytes,
};

const POPUP_WIDTH: f32 = 340.0;
const CHART_SIZE: Size = Size {
    width: POPUP_WIDTH,
    height: 44.0,
};

#[allow(clippy::cast_precision_loss)]
fn percent(used: u64, total: u64) -> f64 {
    if total == 0 {
        0.0
    } else {
        used as f64 / total as f64 * 100.0
    }
}

fn cpu_color(vis: &[CpuView]) -> Color {
    match vis.first() {
        Some(
            CpuView::Run { color, .. }
            | CpuView::BarGlobal { color, .. }
            | CpuView::BarCores { color, .. },
        ) => *color,
        None => Color::accent_blue,
    }
}

/// (back, front) colors
fn percent_colors(vis: Option<&PercentView>, default: (Color, Color)) -> (Color, Color) {
    match vis {
        Some(PercentView::Run {
            color_back,
            color_front,
            ..
        }) => (*color_back, *color_front),
        Some(PercentView::Bar {
            color_left,
            color_right,
            ..
        }) => (*color_left, *color_right),
        Some(
            PercentView::RunBack { color, .. }
            | PercentView::RunFront { color, .. }
            | PercentView::BarLeft { color, .. }
            | PercentView::BarRight { color, .. },
        ) => (*color, *color),
        None => default,
    }
}

/// (back, front) colors
fn io_colors(vis: Option<&IoView>, default: (Color, Color)) -> (Color, Color) {
    match vis {
        Some(IoView::Run {
            color_back,
            color_front,
            ..
        }) => (*color_back, *color_front),
        Some(IoView::RunBack { color, .. } | IoView::RunFront { color, .. }) => (*color, *color),
        None => default,
    }
}

fn dim_color(theme: &Theme) -> cosmic::iced::Color {
    let mut color = cosmic::iced::Color::from(theme.cosmic().on_bg_color());
    color.a = 0.6;
    color
}

fn dim_text<'a>(label: impl Into<std::borrow::Cow<'a, str>> + 'a) -> Element<'a, Message> {
    text::caption(label)
        .wrapping(Wrapping::None)
        .class(cosmic::theme::Text::Custom(|theme| {
            cosmic::iced::widget::text::Style {
                color: Some(dim_color(theme)),
                ..Default::default()
            }
        }))
        .into()
}

fn legend<'a>(color: Color, label: String) -> Element<'a, Message> {
    let swatch = container(Column::new())
        .width(10)
        .height(10)
        .style(move |theme: &Theme| container::Style {
            background: Some(cosmic::iced::Color::from(color.as_cosmic_color(theme)).into()),
            border: cosmic::iced::Border {
                radius: 2.0.into(),
                ..Default::default()
            },
            ..container::Style::default()
        });
    Row::new()
        .push(swatch)
        .push(text::caption(label))
        .spacing(6)
        .align_y(Alignment::Center)
        .into()
}

/// Thin horizontal bar filled to `used / total`
fn usage_bar<'a>(used: u64, total: u64, color: Color) -> Element<'a, Message> {
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let filled = (percent(used, total) * 10.0).round().clamp(0.0, 1000.0) as u16;
    let fill = container(Column::new())
        .width(Length::FillPortion(filled.max(1)))
        .height(Length::Fill)
        .style(move |theme: &Theme| container::Style {
            background: Some(cosmic::iced::Color::from(color.as_cosmic_color(theme)).into()),
            border: cosmic::iced::Border {
                radius: 2.0.into(),
                ..Default::default()
            },
            ..container::Style::default()
        });
    let rest = container(Column::new())
        .width(Length::FillPortion((1000 - filled).max(1)))
        .height(Length::Fill);
    container(Row::new().push(fill).push(rest))
        .width(Length::Fill)
        .height(5)
        .style(base_background)
        .into()
}

fn drive_row<'a>(drive: &Drive, color: Color) -> Element<'a, Message> {
    let label = format!("{} ({})", drive.model, drive.name);
    let usage = match drive.used {
        Some(used) => format!("{} / {}", format_bytes(used), format_bytes(drive.size)),
        None => format_bytes(drive.size),
    };
    let mut details = Row::new()
        .push(text::caption(usage).wrapping(Wrapping::None))
        .spacing(6);
    if let Some(celsius) = drive.temp {
        details = details
            .push(dim_text("·"))
            .push(dim_text(format_celsius(celsius)));
    }
    // The name gets the space that is left and wraps, so the details always fit
    let mut column = Column::new()
        .push(
            Row::new()
                .push(text::caption(label).width(Length::Fill))
                .push(details)
                .spacing(8),
        )
        .spacing(3);
    if let Some(used) = drive.used {
        column = column.push(usage_bar(used, drive.size, color));
    }
    column.into()
}

const PANEL_ICON: &[u8] = include_bytes!("../res/panel-icon-symbolic.svg");
const ARROW_DOWN: &[u8] = include_bytes!("../res/arrow-down-symbolic.svg");
const ARROW_UP: &[u8] = include_bytes!("../res/arrow-up-symbolic.svg");

impl SystemMonitorApplet {
    /// Icon shown when no components are configured, toggles the popup
    pub fn icon_button(&'_ self) -> Element<'_, Message> {
        let icon = cosmic::widget::icon::from_svg_bytes(PANEL_ICON).symbolic(true);
        let button = self
            .core
            .applet
            .icon_button_from_handle(icon)
            .on_press_with_rectangle(self.toggle_popup());

        let button = self.core.applet.applet_tooltip(
            button,
            crate::fl!("system-monitor"),
            self.popup.is_some(),
            Message::Surface,
            None,
        );

        // Shrink back when emptying the components config
        self.core.applet.autosize_window(button).into()
    }

    pub fn toggle_popup(&'_ self) -> impl Fn(Vector, Rectangle) -> Message + '_ {
        let have_popup = self.popup;
        move |offset, bounds| {
            if let Some(id) = have_popup {
                Message::Surface(destroy_popup(id))
            } else {
                Message::Surface(app_popup::<SystemMonitorApplet>(
                    |_| LiveSettings::default(),
                    #[allow(clippy::cast_possible_truncation)]
                    move |state: &mut SystemMonitorApplet| {
                        let new_id = window::Id::unique();
                        state.popup = Some(new_id);
                        state.cpu_temp = state.cpu_sensor.as_deref().and_then(temp::read_celsius);
                        state.drives = storage::drives(&state.disks);

                        let mut popup_settings = state.core.applet.get_popup_settings(
                            state.core.main_window_id().unwrap(),
                            new_id,
                            None,
                            None,
                            None,
                        );
                        popup_settings.positioner.anchor_rect = Rectangle {
                            x: (bounds.x - offset.x) as i32,
                            y: (bounds.y - offset.y) as i32,
                            width: bounds.width as i32,
                            height: bounds.height as i32,
                        };
                        popup_settings
                    },
                    Some(Box::new(|state: &SystemMonitorApplet| {
                        Element::from(state.core.applet.popup_container(state.popup_view()))
                            .map(Action::App)
                    })),
                ))
            }
        }
    }

    fn section<'e>(
        &self,
        key: String,
        title: String,
        value: String,
        temp: Option<f32>,
        chart: Element<'e, Message>,
        legends: Vec<Element<'e, Message>>,
    ) -> Element<'e, Message> {
        let collapsed = !self.popup_expanded.contains(&key);
        let arrow = icon::from_svg_bytes(if collapsed { ARROW_DOWN } else { ARROW_UP })
            .symbolic(true)
            .icon()
            .size(16);
        let mut name = Row::new()
            .push(text::heading(title))
            .spacing(8)
            .align_y(Alignment::Center);
        if let Some(celsius) = temp {
            name = name.push(dim_text(format_celsius(celsius)));
        }
        let header = Row::new()
            .push(container(name).width(Length::Fill))
            .push(text::heading(value).wrapping(Wrapping::None))
            .push(arrow)
            .spacing(8)
            .align_y(Alignment::Center);
        let header = button::custom(header)
            .class(cosmic::theme::Button::Text)
            .padding([4, 6])
            .width(Length::Fill)
            .on_press(Message::ToggleExpanded(key));

        let mut column = Column::new().push(header).spacing(4).width(POPUP_WIDTH);
        if !collapsed {
            let chart = container(chart)
                .width(CHART_SIZE.width)
                .height(CHART_SIZE.height)
                .style(base_background);
            column = column
                .push(chart)
                .push(Column::with_children(legends).spacing(2));
        }
        column.into()
    }

    pub fn popup_view(&'_ self) -> Element<'_, Message> {
        let (mut cpu, mut mem, mut net, mut disk, mut gpu) = (None, None, None, None, None);
        for component in &self.config.components {
            match component {
                ComponentConfig::Cpu(vis) => cpu = Some(cpu_color(vis)),
                ComponentConfig::Mem(vis) => {
                    mem = Some(percent_colors(
                        vis.first(),
                        (Color::accent_green, Color::accent_purple),
                    ));
                }
                ComponentConfig::Net(vis) => {
                    net = Some(io_colors(
                        vis.first(),
                        (Color::accent_red, Color::accent_yellow),
                    ));
                }
                ComponentConfig::Disk(vis) => {
                    disk = Some(io_colors(
                        vis.first(),
                        (Color::accent_orange, Color::accent_pink),
                    ));
                }
                ComponentConfig::Gpu(vis) => {
                    gpu = Some(percent_colors(
                        vis.first(),
                        (Color::accent_warm_grey, Color::accent_indigo),
                    ));
                }
            }
        }

        let mut sections = vec![
            self.cpu_section(cpu.unwrap_or(Color::accent_blue)),
            self.mem_section(mem.unwrap_or((Color::accent_green, Color::accent_purple))),
            self.disk_section(disk.unwrap_or((Color::accent_orange, Color::accent_pink))),
            self.net_section(net.unwrap_or((Color::accent_red, Color::accent_yellow))),
        ];
        let gpu = gpu.unwrap_or((Color::accent_warm_grey, Color::accent_indigo));
        sections.extend(
            self.gpus
                .data()
                .into_iter()
                .enumerate()
                .map(|(idx, data)| self.gpu_section(idx, data, gpu)),
        );

        Column::with_children(sections)
            .spacing(8)
            .padding(12)
            .into()
    }

    fn cpu_section(&'_ self, color: Color) -> Element<'_, Message> {
        let usage = self.sys.global_cpu_usage();
        self.section(
            "cpu".into(),
            fl!("cpu"),
            format!("{usage:.1}%"),
            self.cpu_temp,
            SimpleHistoryChart::new(&self.global_cpu, 100.0, color).into(),
            vec![legend(
                color,
                fl!("cpu-usage", threads = self.sys.cpus().len()),
            )],
        )
    }

    fn mem_section(&'_ self, (back, front): (Color, Color)) -> Element<'_, Message> {
        let (ram_used, ram_total) = (self.sys.used_memory(), self.sys.total_memory());
        let (swap_used, swap_total) = (self.sys.used_swap(), self.sys.total_swap());
        let swap_label = if swap_total == 0 {
            fl!("swap-unavailable")
        } else {
            fl!(
                "swap-usage",
                used = format_bytes(swap_used),
                total = format_bytes(swap_total)
            )
        };
        self.section(
            "mem".into(),
            fl!("memory"),
            format!("{:.1}%", percent(ram_used, ram_total)),
            None,
            SuperimposedHistoryChart::new(
                &self.swap, swap_total, &front, &self.ram, ram_total, &back,
            )
            .into(),
            vec![
                legend(
                    back,
                    fl!(
                        "ram-usage",
                        used = format_bytes(ram_used),
                        total = format_bytes(ram_total)
                    ),
                ),
                legend(front, swap_label),
            ],
        )
    }

    /// Histories hold bytes per tick, convert the latest to bytes per second
    fn rate(history: &crate::history::History, interval_ms: u64) -> u64 {
        let last = history.iter().last().copied().unwrap_or(0);
        last.saturating_mul(1000) / interval_ms.max(1)
    }

    fn net_section(&'_ self, (back, front): (Color, Color)) -> Element<'_, Message> {
        let interval = self.config.sampling.net.update_interval;
        let down = Self::rate(&self.download, interval);
        let up = Self::rate(&self.upload, interval);
        self.section(
            "net".into(),
            fl!("network"),
            format!("↓ {}/s  ↑ {}/s", format_bytes(down), format_bytes(up)),
            None,
            SuperimposedHistoryChart::new_linked(&self.upload, &front, &self.download, &back)
                .into(),
            vec![
                legend(back, fl!("download-rate", rate = format_bytes(down))),
                legend(front, fl!("upload-rate", rate = format_bytes(up))),
            ],
        )
    }

    fn disk_section(&'_ self, (back, front): (Color, Color)) -> Element<'_, Message> {
        let interval = self.config.sampling.disk.update_interval;
        let read = Self::rate(&self.disk_read, interval);
        let write = Self::rate(&self.disk_write, interval);

        let mut rows = vec![
            legend(back, fl!("read-rate", rate = format_bytes(read))),
            legend(front, fl!("write-rate", rate = format_bytes(write))),
        ];
        if !self.drives.is_empty() {
            let total: u64 = self.drives.iter().map(|d| d.size).sum();
            rows.push(
                Row::new()
                    .push(container(text::caption_heading(fl!("drives"))).width(Length::Fill))
                    .push(text::caption(fl!(
                        "drives-total",
                        size = format_bytes(total)
                    )))
                    .padding(cosmic::iced::padding::top(6.0))
                    .into(),
            );
            let (mounted, others): (Vec<&Drive>, Vec<&Drive>) =
                self.drives.iter().partition(|d| d.used.is_some());
            for (key, label, drives) in [
                (
                    "disk-mounted",
                    fl!("drives-mounted", count = mounted.len()),
                    mounted,
                ),
                (
                    "disk-others",
                    fl!("drives-not-mounted", count = others.len()),
                    others,
                ),
            ] {
                if drives.is_empty() {
                    continue;
                }
                let expanded = self.popup_expanded.contains(key);
                let arrow = icon::from_svg_bytes(if expanded { ARROW_UP } else { ARROW_DOWN })
                    .symbolic(true)
                    .icon()
                    .size(14);
                let toggle = Row::new()
                    .push(container(text::caption(label)).width(Length::Fill))
                    .push(arrow)
                    .align_y(Alignment::Center);
                rows.push(
                    button::custom(toggle)
                        .class(cosmic::theme::Button::Text)
                        .padding([2, 0])
                        .width(Length::Fill)
                        .on_press(Message::ToggleExpanded(key.into()))
                        .into(),
                );
                if expanded {
                    rows.extend(drives.into_iter().map(|drive| drive_row(drive, back)));
                }
            }
        }
        let hottest = self
            .drives
            .iter()
            .filter(|d| d.used.is_some())
            .filter_map(|d| d.temp)
            .reduce(f32::max);
        self.section(
            "disk".into(),
            fl!("disk"),
            fl!(
                "disk-summary",
                read = format_bytes(read),
                write = format_bytes(write)
            ),
            hottest,
            SuperimposedHistoryChart::new_linked(&self.disk_write, &front, &self.disk_read, &back)
                .into(),
            rows,
        )
    }

    fn gpu_section(
        &'_ self,
        idx: usize,
        data: GpuData,
        (back, front): (Color, Color),
    ) -> Element<'_, Message> {
        let title = if self.gpus.num_gpus() > 1 {
            fl!("gpu-numbered", index = idx)
        } else {
            fl!("gpu")
        };
        self.section(
            format!("gpu{idx}"),
            title,
            format!("{}%", data.usage),
            data.temp,
            SuperimposedHistoryChart::new(
                &self.vram[idx],
                data.total_vram,
                &front,
                &self.gpu_usage[idx],
                100,
                &back,
            )
            .into(),
            vec![
                legend(back, fl!("gpu-usage", usage = data.usage)),
                legend(
                    front,
                    fl!(
                        "gpu-vram",
                        used = format_bytes(data.used_vram),
                        total = format_bytes(data.total_vram),
                        percent = format!("{:.1}", percent(data.used_vram, data.total_vram))
                    ),
                ),
            ],
        )
    }
}
