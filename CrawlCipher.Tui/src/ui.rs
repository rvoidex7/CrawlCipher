//! UI rendering for CrawlCipher Terminal using Ratatui.
//! Pure view layer: takes FFI data from the Native Engine and renders to terminal.

use ratatui::{
    layout::{Constraint, Layout, Rect, Direction as LayoutDirection, Alignment},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Borders, Paragraph, Clear},
    Frame,
};
use std::collections::HashMap;

use crate::ffi::{NativeEngine, CellInfo, SimulationState, PlayerState};
use crate::stellar::profile::ProfileStats;
use crate::config::AppConfig;
use crate::background::BackgroundPattern;


// ===== Main Render Function =====

#[derive(Clone, Copy)]
pub struct MoveIndicators {
    pub distance: i32,
    pub costs: Option<[i32; 8]>,
}

pub fn move_indicator_costs(last_direction: i32, c45: i32, c90: i32, csharp: i32) -> [i32; 8] {
    let mut costs = [0; 8];
    for d in 0..8usize {
        let diff = (d as i32 - last_direction).abs();
        costs[d] = match diff.min(8 - diff) {
            0 => 0,
            1 => c45,
            2 => c90,
            _ => csharp,
        };
    }
    costs
}

#[cfg(test)]
mod tests {
    use super::move_indicator_costs;

    #[test]
    fn indicator_costs_follow_shortest_turn() {
        assert_eq!(move_indicator_costs(0, 2, 5, 12), [0, 2, 5, 12, 12, 12, 5, 2]);
        assert_eq!(move_indicator_costs(7, 2, 5, 12), [2, 5, 12, 12, 12, 5, 2, 0]);
    }

    #[test]
    fn view_origin_clamps_when_grid_smaller_than_view() {
        assert_eq!(super::view_origin(5, 5, 40, 30, 10, 20, true), (0, 0));
        assert_eq!(super::view_origin(50, 25, 40, 30, 87, 50, true), (30, 10));
        assert_eq!(super::view_origin(100, 60, 40, 30, 87, 50, true), (47, 20));
        assert_eq!(super::view_origin(5, 5, 40, 30, 10, 20, false), (5, 10));
        // Full-world view stays at origin even when focus is on the far wall:
        // no 1-cell crop of the opposite edge.
        assert_eq!(super::view_origin(29, 29, 30, 30, 30, 30, true), (0, 0));
    }

    #[test]
    fn freeform_origin_wraps_single_world_with_focus_centered() {
        let (vx, vy) = super::view_origin(29, 29, 30, 30, 30, 30, false);
        assert_eq!((vx, vy), (14, 14));
        let cols: Vec<i32> = (0..30).map(|cx| super::world_coord(vx, cx, 30, false)).collect();
        assert_eq!(cols, (14..30).chain(0..14).collect::<Vec<i32>>());
        assert_eq!(cols.iter().filter(|&&w| w == 0).count(), 1);
        assert_eq!(super::world_coord(14, 15, 30, false), 29); // focused column centered
    }

    #[test]
    fn both_modes_center_content_box() {
        let area = ratatui::layout::Rect { x: 0, y: 0, width: 80, height: 40 };
        let rect = super::centered_content_rect(area, 30, 30);
        assert_eq!((rect.x, rect.y, rect.width, rect.height), (9, 4, 62, 32));
    }

    #[test]
    fn world_bounds_hide_out_of_range_rulers_and_background() {
        assert!(super::in_world_x(0, 87));
        assert!(super::in_world_x(86, 87));
        assert!(!super::in_world_x(-1, 87));
        assert!(!super::in_world_x(87, 87));
        assert!(super::in_world_y(49, 50));
        assert!(!super::in_world_y(-1, 50));
        assert!(!super::in_world_y(50, 50));
    }

    #[test]
    fn goto_coord_parses_excel_style_and_roundtrips() {
        assert_eq!(super::parse_coord("A0", 30, 30), Some((0, 0)));
        assert_eq!(super::parse_coord("AD29", 30, 30), Some((29, 29)));
        assert_eq!(super::parse_coord("AAA999", 1000, 1000), Some((702, 999)));
        assert_eq!(super::parse_coord("AD29", 30, 30).map(|(x, y)| (super::to_excel_col(x), y)), Some(("AD".to_string(), 29)));
        assert_eq!(super::parse_coord("AE0", 30, 30), None);
        assert_eq!(super::parse_coord("?", 30, 30), None);
    }

    #[test]
    fn mouse_cell_maps_to_exact_world_cell() {
        let state = super::SimulationState {
            player_count: 1, grid_width: 30, grid_height: 30, local_player_id: 0,
            simulation_state: 1, timestamp: 0, enable_walls: 1, current_wave: 0,
            match_time_seconds: 0, portal_x: 0, portal_y: 0, portal_state: 0,
            extraction_countdown: 0,
        };
        let size = ratatui::layout::Rect { x: 0, y: 0, width: 80, height: 24 };
        // grid_rect = (11, 5); grid_view(15,15) -> view=(0,6)
        assert_eq!(super::screen_to_world(17, 7, size, &state, 15.0, 15, false), Some((3, 8)));
        assert_eq!(super::screen_to_world(18, 7, size, &state, 15.0, 15, false), Some((3, 8)));
        assert_eq!(super::screen_to_world(10, 7, size, &state, 15.0, 15, false), None);
    }

    #[test]
    fn size_notice_renders_at_bottom_right() {
        let mut term = ratatui::Terminal::new(ratatui::backend::TestBackend::new(20, 5)).unwrap();
        term.draw(|f| super::render_size_notice(f, (20, 5))).unwrap();
        let buf = term.backend().buffer();
        let row: String = (0..20).map(|x| buf.get(x, 4).symbol()).collect();
        assert_eq!(row.trim(), "20x5");
    }
}

pub fn render(
    frame: &mut Frame,
    state: &SimulationState,
    player: &PlayerState,
    all_players: &HashMap<i32, PlayerState>,
    game: &NativeEngine,
    show_grid: bool,
    cam_x: f64,
    cam_y: i32,
    indicators: Option<MoveIndicators>,
    profile_stats: &Option<ProfileStats>,
    config: &AppConfig,
    background: &BackgroundPattern,
    show_inventory: bool,
    inventory_index: usize,
    energy_body_indicator: bool,
    cursor: Option<(i32, i32)>,
) {
    let size = frame.size();

    // Check aspect ratio to determine layout mode
    if size.width > 120 {
        render_horizontal_layout(frame, size, state, player, all_players, game, show_grid, cam_x, cam_y, indicators, background, show_inventory, inventory_index, energy_body_indicator, cursor);
    } else {
        render_vertical_layout(frame, size, state, player, all_players, game, show_grid, cam_x, cam_y, indicators, background, show_inventory, inventory_index, energy_body_indicator, cursor);
    }

    // Boss Warning
    for wave in &config.expedition.boss_waves {
        let diff = wave.trigger_time_seconds - state.match_time_seconds;
        // Show warning if 10s or less before trigger, AND we haven't passed this wave yet
        if diff >= 0 && diff <= 10 && state.current_wave < wave.wave_number {
             render_boss_warning(frame, size, wave.wave_number, &wave.boss_type, diff, wave.multiplier);
             break; // Only show one warning
        }
    }

    // Render Pause Overlay if paused
    if state.simulation_state == 2 { // 2 = Paused
        render_pause_overlay(frame, size, profile_stats);
    } else if state.simulation_state == 3 { // 3 = GameOver
        let hash = game.get_replay_hash();
        render_game_over_overlay(frame, size, state, player, &hash);
    }
}

/// Transient terminal-size readout drawn in the bottom-right corner.
pub fn render_size_notice(frame: &mut Frame, size: (u16, u16)) {
    let text = format!(" {}x{} ", size.0, size.1);
    let w = text.len() as u16;
    let area = frame.size();
    let rect = Rect {
        x: area.x + area.width.saturating_sub(w),
        y: area.y + area.height.saturating_sub(1),
        width: w.min(area.width),
        height: 1,
    };
    frame.render_widget(Clear, rect);
    frame.render_widget(
        Paragraph::new(text).style(Style::default().bg(Color::Yellow).fg(Color::Black)),
        rect,
    );
}

// ===== Horizontal Layout (Landscape) =====
// Left Sidebar (Ultra-Compact) + Right Game Grid

fn centered_content_rect(area: Rect, grid_w: i32, grid_h: i32) -> Rect {
    let row_header_w = grid_h.max(0).to_string().len().max(1) as u16;
    let content_w = row_header_w + (grid_w.max(0) as u16) * 2;
    let content_h = 2 + grid_h.max(0) as u16;

    // Center each axis independently. When an axis doesn't fit, use full space on
    // that axis (origin stays area.x/y) so shrinking never snaps the other axis.
    let w = content_w.min(area.width);
    let h = content_h.min(area.height);
    let x = if content_w <= area.width { area.x + (area.width - content_w) / 2 } else { area.x };
    let y = if content_h <= area.height { area.y + (area.height - content_h) / 2 } else { area.y };
    Rect { x, y, width: w, height: h }
}

fn render_horizontal_layout(
    frame: &mut Frame,
    area: Rect,
    state: &SimulationState,
    player: &PlayerState,
    all_players: &HashMap<i32, PlayerState>,
    game: &NativeEngine,
    show_grid: bool,
    cam_x: f64,
    cam_y: i32,
    indicators: Option<MoveIndicators>,
    background: &BackgroundPattern,
    show_inventory: bool,
    inventory_index: usize,
    energy_body_indicator: bool,
    cursor: Option<(i32, i32)>,
) {
    let inv_width = if show_inventory { 30 } else { 0 }; // Reduced width for single list

    let chunks = Layout::default()
        .direction(LayoutDirection::Horizontal)
        .constraints([
            Constraint::Length(4), // Ultra-thin: Border(1) + Content(2) + Border(1)
            Constraint::Min(0),     // Game Grid (Remaining space)
            Constraint::Length(inv_width), // Inventory
        ])
        .split(area);

    render_compact_sidebar(frame, chunks[0], state, player);
    let grid_area = centered_content_rect(chunks[1], state.grid_width, state.grid_height);
    render_game_grid(frame, grid_area, state, player, all_players, game, show_grid, cam_x, cam_y, indicators, background, energy_body_indicator, cursor);

    if show_inventory {
        let backpack = game.get_backpack(player.id);
        let grouped = crate::inventory_ui::group_backpack(&backpack);
        let count = grouped.len();
        let valid_index = if count == 0 { 0 } else { inventory_index.min(count - 1) };
        crate::inventory_ui::render_inventory(frame, chunks[2], &grouped, valid_index);
    }
}

// ===== Vertical Layout (Portrait) =====
// Top Status Bar (Full labels) + Bottom Game Grid

fn render_vertical_layout(
    frame: &mut Frame,
    area: Rect,
    state: &SimulationState,
    player: &PlayerState,
    all_players: &HashMap<i32, PlayerState>,
    game: &NativeEngine,
    show_grid: bool,
    cam_x: f64,
    cam_y: i32,
    indicators: Option<MoveIndicators>,
    background: &BackgroundPattern,
    show_inventory: bool,
    inventory_index: usize,
    energy_body_indicator: bool,
    cursor: Option<(i32, i32)>,
) {
    let inv_height = if show_inventory { 8 } else { 0 }; // Reduced height for single list

    let chunks = Layout::default()
        .direction(LayoutDirection::Vertical)
        .constraints([
            Constraint::Length(3),  // Top Status Bar (Compact)
            Constraint::Min(0),     // Game Grid (Remaining space)
            Constraint::Length(inv_height), // Inventory Bottom Panel
        ])
        .split(area);

    render_top_statusbar_content(frame, chunks[0], state, player);
    let grid_area = centered_content_rect(chunks[1], state.grid_width, state.grid_height);
    render_game_grid(frame, grid_area, state, player, all_players, game, show_grid, cam_x, cam_y, indicators, background, energy_body_indicator, cursor);

    if show_inventory {
        let backpack = game.get_backpack(player.id);
        let grouped = crate::inventory_ui::group_backpack(&backpack);
        let count = grouped.len();
        let valid_index = if count == 0 { 0 } else { inventory_index.min(count - 1) };
        crate::inventory_ui::render_inventory(frame, chunks[2], &grouped, valid_index);
    }
}

// ===== Component: Top Status Bar (Vertical Layout) =====

fn render_top_statusbar_content(frame: &mut Frame, area: Rect, state: &SimulationState, player: &PlayerState) {
    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(Style::default().fg(Color::DarkGray));
    let inner = block.inner(area);
    frame.render_widget(block, area);

    // Energy Bar (Horizontal, Left)
    // Style: "██ ██ ██" + "++ ++" (Bonus)
    let max_energy = player.max_energy.max(1) as usize;
    let energy_val = player.energy as usize;
    let bonus_energy = player.bonus_energy as usize;
    let energy_color = if player.energy <= 2 { Color::Red } else if player.energy <= 4 { Color::Yellow } else { Color::Green };

    let mut energy_line = Line::default();

    // Normal Energy
    for i in 0..max_energy {
        if i > 0 { energy_line.spans.push(Span::raw(" ")); }
        if i < energy_val {
            energy_line.spans.push(Span::styled("██", Style::default().fg(energy_color)));
        } else {
            energy_line.spans.push(Span::styled("░░", Style::default().fg(energy_color)));
        }
    }

    // Bonus Energy
    if bonus_energy > 0 {
        energy_line.spans.push(Span::raw("  ")); // Separator
        for i in 0..bonus_energy {
            if i > 0 { energy_line.spans.push(Span::raw(" ")); }
            energy_line.spans.push(Span::styled("++", Style::default().fg(Color::Cyan).add_modifier(Modifier::BOLD)));
        }
    }

    // Status Indicators
    if player.is_autopilot == 1 {
        energy_line.spans.push(Span::raw("  "));
        energy_line.spans.push(Span::styled("[AUTOPILOT]", Style::default().fg(Color::LightGreen).add_modifier(Modifier::BOLD)));
    } else if player.is_idle == 1 {
        energy_line.spans.push(Span::raw("  "));
        energy_line.spans.push(Span::styled("[IDLE]", Style::default().fg(Color::Yellow).add_modifier(Modifier::BOLD)));
    }

    // Stats (Right side)
    let stats = format!("Score: {}  Kills: {}  Wave: {}  Time: {:02}:{:02}",
        player.score, player.kills, state.current_wave,
        state.match_time_seconds / 60, state.match_time_seconds % 60);

    // Label removed as requested ("üst panel iken 'Energy: []' yapısını kaldıralım")
    let left_text = energy_line;
    let right_text = Span::raw(stats);

    let chunks = Layout::default()
        .direction(LayoutDirection::Horizontal)
        .constraints([Constraint::Percentage(50), Constraint::Percentage(50)])
        .split(inner);

    frame.render_widget(Paragraph::new(left_text).alignment(Alignment::Left), chunks[0]);
    frame.render_widget(Paragraph::new(right_text).alignment(Alignment::Right), chunks[1]);
}

// ===== Component: Ultra-Compact Side Bar (Horizontal Layout) =====

fn render_compact_sidebar(frame: &mut Frame, area: Rect, state: &SimulationState, player: &PlayerState) {
    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(Style::default().fg(Color::DarkGray)); // Unified DarkGray border color
    let inner = block.inner(area);
    frame.render_widget(block, area);

    // Layout:
    // Top section: Vertical Energy Bar
    // Middle section: Stats

    let chunks = Layout::default()
        .direction(LayoutDirection::Vertical)
        .constraints([
            Constraint::Length((player.max_energy + 2) as u16), // Height = MaxEnergy + padding
            Constraint::Min(0),     // Stats
        ])
        .split(inner);

    // 1. Vertical Energy Bar (Single Column)
    // Style:
    // ++ (Bonus)
    // ██
    // ██

    let max_energy = player.max_energy.max(1) as usize;
    let energy_val = player.energy as usize;
    let bonus_energy = player.bonus_energy as usize;
    let energy_color = if player.energy <= 2 { Color::Red } else if player.energy <= 4 { Color::Yellow } else { Color::Green };

    let mut energy_lines = Vec::new();
    // Header "E"
    energy_lines.push(Line::from(Span::styled("E", Style::default().fg(Color::Gray))));

    // Bonus on Top
    for _ in 0..bonus_energy {
        energy_lines.push(Line::from(Span::styled("++", Style::default().fg(Color::Cyan).add_modifier(Modifier::BOLD))));
    }

    // Normal from Top (High) to Bottom (Low)
    for i in (0..max_energy).rev() {
        let symbol = if i < energy_val { "██" } else { "░░" };
        energy_lines.push(Line::from(Span::styled(symbol, Style::default().fg(energy_color))));
    }

    if player.is_autopilot == 1 {
        energy_lines.push(Line::from(""));
        energy_lines.push(Line::from(Span::styled("AU", Style::default().fg(Color::LightGreen).add_modifier(Modifier::BOLD))));
        energy_lines.push(Line::from(Span::styled("TO", Style::default().fg(Color::LightGreen).add_modifier(Modifier::BOLD))));
    } else if player.is_idle == 1 {
        energy_lines.push(Line::from(""));
        energy_lines.push(Line::from(Span::styled("ID", Style::default().fg(Color::Yellow).add_modifier(Modifier::BOLD))));
        energy_lines.push(Line::from(Span::styled("LE", Style::default().fg(Color::Yellow).add_modifier(Modifier::BOLD))));
    }

    frame.render_widget(Paragraph::new(energy_lines).alignment(Alignment::Left), chunks[0]);

    // 2. Stats (Vertical Stack)
    let stats_lines = vec![
        Line::from(""),
        Line::from(Span::styled("S", Style::default().fg(Color::Gray))),
        Line::from(Span::raw(format!("{}", player.score))),
        Line::from(""),
        Line::from(Span::styled("K", Style::default().fg(Color::Gray))),
        Line::from(Span::raw(format!("{}", player.kills))),
        Line::from(""),
        Line::from(Span::styled("P", Style::default().fg(Color::Gray))),
        Line::from(Span::raw(format!("{}", state.player_count))),
    ];

    frame.render_widget(Paragraph::new(stats_lines).alignment(Alignment::Left), chunks[1]);
}

// ===== Game Grid (Maximized) =====

fn to_excel_col(n: i32) -> String {
    let mut n = n;
    let mut s = String::new();
    loop {
        let rem = (n % 26) as u8;
        s.push((b'A' + rem) as char);
        n = n / 26 - 1;
        if n < 0 { break; }
    }
    s.chars().rev().collect()
}

pub fn parse_coord(text: &str, grid_w: i32, grid_h: i32) -> Option<(i32, i32)> {
    let s = text.trim();
    let split = s.find(|c: char| c.is_ascii_digit())?;
    let (letters, digits) = s.split_at(split);
    if letters.is_empty()
        || !letters.chars().all(|c| c.is_ascii_uppercase())
        || digits.is_empty()
        || !digits.chars().all(|c| c.is_ascii_digit())
    {
        return None;
    }
    let mut col = 0i32;
    for c in letters.chars() {
        col = col * 26 + (c as u8 - b'A' + 1) as i32;
    }
    let row: i32 = digits.parse().ok()?;
    let col = col - 1;
    if col >= grid_w || row >= grid_h { return None; }
    Some((col, row))
}

fn view_origin(
    cam_x: i32,
    cam_y: i32,
    view_w: i32,
    view_h: i32,
    grid_w: i32,
    grid_h: i32,
    walls: bool,
) -> (i32, i32) {
    if !walls {
        // Toroidal: single world, rotated so the focused cell stays centered.
        return (
            (cam_x - view_w / 2).rem_euclid(grid_w.max(1)),
            (cam_y - view_h / 2).rem_euclid(grid_h.max(1)),
        );
    }
    (
        (cam_x - view_w / 2).clamp(0, (grid_w - view_w).max(0)),
        (cam_y - view_h / 2).clamp(0, (grid_h - view_h).max(0)),
    )
}

fn world_coord(view: i32, offset: i32, size: i32, walls: bool) -> i32 {
    let c = view + offset;
    if walls { c } else { c.rem_euclid(size.max(1)) }
}

struct GridView {
    grid_rect: Rect,
    view_x: i32,
    view_y: i32,
    view_w: i32,
    view_h: i32,
    char_offset: i32,
    walls: bool,
}

fn grid_view(area: Rect, state: &SimulationState, cam_x: f64, cam_y: i32) -> Option<GridView> {
    if state.grid_width <= 0 || state.grid_height <= 0 { return None; }
    let row_header_w = state.grid_height.max(0).to_string().len().max(1) as u16;
    let grid_rect = Rect {
        x: area.x + row_header_w,
        y: area.y + 2,
        width: area.width.saturating_sub(row_header_w),
        height: area.height.saturating_sub(2),
    };
    if grid_rect.width < 2 || grid_rect.height < 1 { return None; }
    let cam_x_int = cam_x.floor() as i32;
    let char_offset = (cam_x.fract() * 2.0).round() as i32;
    let walls = state.enable_walls != 0;
    let view_w = ((grid_rect.width / 2) as i32 + 1).min(state.grid_width);
    let view_h = (grid_rect.height as i32).min(state.grid_height);
    if view_w <= 0 || view_h <= 0 { return None; }
    let (view_x, view_y) = view_origin(
        cam_x_int, cam_y, view_w, view_h, state.grid_width, state.grid_height, walls,
    );
    Some(GridView { grid_rect, view_x, view_y, view_w, view_h, char_offset, walls })
}

/// Centered grid block for the current terminal size and layout mode.
pub fn grid_area(size: Rect, state: &SimulationState, show_inventory: bool) -> Rect {
    let area = if size.width > 120 {
        let inv_width = if show_inventory { 30 } else { 0 };
        Layout::default()
            .direction(LayoutDirection::Horizontal)
            .constraints([Constraint::Length(4), Constraint::Min(0), Constraint::Length(inv_width)])
            .split(size)[1]
    } else {
        let inv_height = if show_inventory { 8 } else { 0 };
        Layout::default()
            .direction(LayoutDirection::Vertical)
            .constraints([Constraint::Length(3), Constraint::Min(0), Constraint::Length(inv_height)])
            .split(size)[1]
    };
    centered_content_rect(area, state.grid_width, state.grid_height)
}

/// Terminal cell -> world cell under the play grid.
pub fn screen_to_world(
    col: u16, row: u16, size: Rect, state: &SimulationState,
    cam_x: f64, cam_y: i32, show_inventory: bool,
) -> Option<(i32, i32)> {
    let g = grid_view(grid_area(size, state, show_inventory), state, cam_x, cam_y)?;
    let dx = col as i32 - g.grid_rect.x as i32 + g.char_offset;
    let cx = dx / 2;
    let cy = row as i32 - g.grid_rect.y as i32;
    if dx < 0 || cx >= g.view_w || cy < 0 || cy >= g.view_h { return None; }
    let wx = world_coord(g.view_x, cx, state.grid_width, g.walls);
    let wy = world_coord(g.view_y, cy, state.grid_height, g.walls);
    if in_world_x(wx, state.grid_width) && in_world_y(wy, state.grid_height) {
        Some((wx, wy))
    } else {
        None
    }
}

/// Small go-to / free-cursor helper window.
pub fn render_nav_helper(frame: &mut Frame, text: &str, cursor: (i32, i32)) {
    let area = frame.size();
    let width = (text.len() as u16 + 20).clamp(26, area.width);
    let height = 5.min(area.height);
    let rect = Rect {
        x: area.x,
        y: area.y + area.height.saturating_sub(height),
        width,
        height,
    };
    frame.render_widget(Clear, rect);
    let lines = vec![
        Line::from(format!(" Go to: {}{}", to_excel_col(cursor.0), cursor.1)),
        Line::from(vec![
            Span::styled(
                " > ",
                Style::default().fg(Color::Black).bg(Color::Red).add_modifier(Modifier::BOLD),
            ),
            Span::raw(text),
        ]),
        Line::from(" Enter: go | Esc: snake"),
    ];
    frame.render_widget(
        Paragraph::new(lines).block(Block::default().borders(Borders::ALL).border_style(Style::default().fg(Color::DarkGray))),
        rect,
    );
}

fn in_world_x(world_x: i32, grid_w: i32) -> bool {
    world_x >= 0 && world_x < grid_w
}

fn in_world_y(world_y: i32, grid_h: i32) -> bool {
    world_y >= 0 && world_y < grid_h
}

fn render_game_grid(
    frame: &mut Frame,
    area: Rect,
    state: &SimulationState,
    player: &PlayerState,
    all_players: &HashMap<i32, PlayerState>,
    game: &NativeEngine,
    show_grid: bool,
    cam_x: f64,
    cam_y: i32,
    indicators: Option<MoveIndicators>,
    background: &BackgroundPattern,
    energy_body_indicator: bool,
    cursor: Option<(i32, i32)>,
) {
    let _ = player;

    let Some(g) = grid_view(area, state, cam_x, cam_y) else { return; };
    let row_header_w = state.grid_height.max(0).to_string().len().max(1) as u16;
    let grid_rect = g.grid_rect;
    let char_offset = g.char_offset;
    let walls = g.walls;
    let view_x = g.view_x;
    let view_y = g.view_y;
    let view_w = g.view_w;
    let view_h = g.view_h;

    let buffer_size = (view_w * view_h) as usize;
    if buffer_size == 0 { return; }
    
    let mut cells = vec![CellInfo::default(); buffer_size];
    let cells_read = game.get_grid_cells(&mut cells, view_x, view_y, view_w, view_h);

    if cells_read <= 0 { return; }

    let buf = frame.buffer_mut();

    // RENDER HEADERS
    let header_style = Style::default().fg(Color::Black).bg(Color::DarkGray);
    let focus_style = Style::default().fg(Color::Black).bg(Color::Red).add_modifier(Modifier::BOLD);

    // 1. Top Column Headers (Split format)
    for cx in 0..view_w {
        let world_x = world_coord(view_x, cx, state.grid_width, walls);
        if !in_world_x(world_x, state.grid_width) { continue; }
        let col_str = to_excel_col(world_x);
        
        // Apply sub-grid char offset to header position
        let base_x = grid_rect.x as i32 + (cx as i32) * 2 - char_offset;

        // Skip/Clip logic similar to grid cells
        if base_x < grid_rect.x as i32 {
             if base_x + 1 < grid_rect.x as i32 { continue; }
        }
        let screen_x = if base_x < 0 { 0 } else { base_x as u16 };

        if screen_x + 1 >= area.x + area.width { break; }
        
        // Highlight if focused column
        let style = if world_x == player.focused_x { focus_style } else { header_style };

        // Split logic: Last char on bottom, rest on top
        let (top, bottom) = if col_str.len() > 1 {
            let split_idx = col_str.len() - 1;
            (&col_str[..split_idx], &col_str[split_idx..])
        } else {
            ("", col_str.as_str())
        };

        // Top Line (y)
        let top_text = format!("{:^2}", top); 
        buf.set_string(screen_x, area.y, top_text, style);

        // Bottom Line (y+1)
        let bottom_text = format!("{:^2}", bottom);
        buf.set_string(screen_x, area.y + 1, bottom_text, style);
    }

    // 2. Left Row Headers (0, 1 ... 99)
    for cy in 0..view_h {
        let world_y = world_coord(view_y, cy, state.grid_height, walls);
        if !in_world_y(world_y, state.grid_height) { continue; }
        let row_str = format!("{:>width$}", world_y, width = row_header_w as usize);
        
        let screen_y = grid_rect.y + (cy as u16);
        if screen_y >= area.y + area.height { break; }
        
        // Highlight if focused row
        let style = if world_y == player.focused_y { focus_style } else { header_style };

        buf.set_string(area.x, screen_y, row_str, style);
    }

    // Corner (drawn last so overflow covers the ruler without shifting it):
    // side by side when it fits one line, else 2 lines; if a line still doesn't
    // fit, it grows right over the ruler characters.
    let cw = row_header_w as usize;
    let col_str = to_excel_col(player.focused_x.max(0));
    let row_num = player.focused_y.max(0).to_string();
    let combined = format!("{}{}", col_str, row_num);
    if combined.chars().count() <= cw {
        buf.set_string(area.x, area.y, format!("{:^width$}", combined, width = cw), focus_style);
        buf.set_string(area.x, area.y + 1, " ".repeat(cw), focus_style);
    } else {
        buf.set_string(area.x, area.y, format!("{:^width$}", col_str, width = cw), focus_style);
        buf.set_string(area.x, area.y + 1, format!("{:^width$}", row_num, width = cw), focus_style);
    }

    // RENDER GRID CELLS
    for idx in 0..cells_read as usize {
        let cx = (idx % view_w as usize) as u16;
        let cy = (idx / view_w as usize) as u16;

        let base_x = grid_rect.x as i32 + (cx as i32) * 2 - char_offset;
        let screen_y = grid_rect.y + cy;

        if base_x < grid_rect.x as i32 {
            if base_x + 1 < grid_rect.x as i32 { continue; }
        }

        let screen_x = if base_x < 0 { 0 } else { base_x as u16 };

        if screen_x + 1 >= grid_rect.x + grid_rect.width || screen_y >= grid_rect.y + grid_rect.height {
            continue;
        }

        let world_x = world_coord(view_x, cx as i32, state.grid_width, walls);
        let world_y = world_coord(view_y, cy as i32, state.grid_height, walls);
        if !in_world_x(world_x, state.grid_width) || !in_world_y(world_y, state.grid_height) {
            continue;
        }
        let cell = &cells[idx];
        
        // --- Resolving Cell Style (Background + Entity) ---

        // 1. Determine Background (High-Res Sampling: 2 chars per grid cell)
        // We calculate world_x * 2 to sample two distinct characters from the background pattern
        let (mut bg_color, bg_left_char, bg_right_char) = if background.width == 0 {
             // Checkerboard fallback
             let is_even = (world_x + world_y).rem_euclid(2) == 0;
             let c = if show_grid {
                 if is_even { Color::Rgb(8, 8, 8) } else { Color::Rgb(18, 18, 18) }
             } else {
                 Color::Reset
             };
             (c, ' ', ' ')
        } else {
             // Sample 2 distinct characters horizontally to avoid stretching
             let c1 = background.get_char(world_x * 2, world_y);
             let c2 = background.get_char(world_x * 2 + 1, world_y);

             // Check for smart block in either half (simplified: if either is block, whole cell is block-colored)
             // Or strictly sample? If c1 is block, it's block color.
             // The user wants '█' to act as BG color.
             // If both are block, solid color.
             // If mixed, it's tricky. Let's assume block texture is coarse (2-wide) or we just take the first one?
             // Actually, if we want high-res text, we should just print c1 and c2.
             // UNLESS it is '█'.

             if c1 == '█' {
                 (Color::Rgb(30, 30, 30), ' ', ' ')
             } else {
                 (Color::Reset, c1, c2)
             }
        };

        // 2. Determine Entity Symbol & Color
        let (mut symbol_str, mut fg_color, custom_bg_color) = resolve_entity_style(cell, all_players, energy_body_indicator);

        // 3. Occlusion / Layering Logic
        if cell.cell_type == 0 {
             // No entity: Show background chars directly
             symbol_str = format!("{}{}", bg_left_char, bg_right_char);
             if background.is_procedural {
                 fg_color = Color::Rgb(0, 80, 0); // Dark Green for Matrix Vibe
             } else {
                 fg_color = Color::Rgb(30, 30, 30); // Dark Gray for TXT Backgrounds
             }
        } else {
            // Entity exists.
            // If background was '█', preserve the BG color!
            // If background was normal char, standard behavior (entity occludes).
            // BUT: User says "food, snail... geldiğinde o arkaplan rengini bozuyor."
            // This implies that for ANY background pattern, the background COLOR/Texture should persist if possible?
            // "o gridlik o arkaplanın rengini bozuyor" -> It spoils the background color of that grid cell.

            // If the background has a specific color (from █ or checkerboard), we should use it as the BG for the entity.

            // Check if we derived a specific BG color
            // If bg_color is Reset or Black, maybe we shouldn't force it unless it's the Smart Block color.
            // Let's assume the resolved `bg_color` is authoritative.

            // symbol_str is the entity symbol (e.g. "()", "**").
            // We just print it with the derived bg_color.

            // NOTE: If the entity has its own BG preference (like Agent Body sometimes?), we might need to check.
            // But usually entities just have FG color.

            // Special Case: Text Art Backgrounds usually have Black BG.
            // If we are on top of a text-art char, we probably want to occlude it with the entity's BG?
            // Or render the entity with Black BG?

            // User: "o gridlik o arkaplanın rengini bozuyor"
            // This strongly suggests they are using the '█' blocks to paint a "floor", and when an item spawns, it effectively "erases" the floor color.
            // So, we MUST preserve `bg_color`.
        }

        // Final Render String
        // Ensure 2-char width
        // If symbol_str is 1 char (e.g. from bg), padding added above.
        // If symbol_str is 2 chars (e.g. "()"), use as is.
        let final_sym = format!("{:2.2}", symbol_str); // Truncate/Pad to 2

        if let Some(custom_bg) = custom_bg_color {
            bg_color = custom_bg;
        }

        let style = Style::default().fg(fg_color).bg(bg_color);
        buf.set_string(screen_x, screen_y, final_sym, style);
    }

    // Render Portal Overlay
    if state.portal_state > 0 {
        let px = state.portal_x;
        let py = state.portal_y;

        let lx = px - view_x;
        let ly = py - view_y;

        if lx >= 0 && lx < view_w && ly >= 0 && ly < view_h {
            let base_x = grid_rect.x as i32 + (lx as i32) * 2 - char_offset;
            let screen_y = grid_rect.y + ly as u16;

            if base_x >= grid_rect.x as i32 && (base_x as u16 + 1) < grid_rect.x + grid_rect.width && screen_y < grid_rect.y + grid_rect.height {
                let symbol = if state.portal_state == 2 { "◉◉" } else { "()" };
                let color = if state.portal_state == 2 { Color::Green } else { Color::Blue };
                buf.set_string(base_x as u16, screen_y, symbol, Style::default().fg(color).add_modifier(Modifier::BOLD));

                if state.extraction_countdown >= 0 {
                     buf.set_string(base_x as u16, screen_y.saturating_sub(1), format!("{}", state.extraction_countdown / 10), Style::default().fg(Color::White));
                }
            }
        }
    }

    // Render Valid Move Ghosts (-)
    if let Some(indicators) = indicators {
        let ghost_style = Style::default().fg(Color::DarkGray);
        let head_x = player.x;
        let head_y = player.y;

        let deltas = [
            (0, -1), (1, -1), (1, 0), (1, 1),
            (0, 1), (-1, 1), (-1, 0), (-1, -1)
        ];

        for d in 0..8usize {
            if (player.valid_moves_mask >> d) & 1 == 0 { continue; }

            let (dx, dy) = deltas[d as usize];
            let tx = head_x + dx * indicators.distance;
            let ty = head_y + dy * indicators.distance;

            let lx = tx - view_x;
            let ly = ty - view_y;

            if lx >= 0 && lx < view_w && ly >= 0 && ly < view_h {
                let base_x = grid_rect.x as i32 + (lx as i32) * 2 - char_offset;
                let screen_y = grid_rect.y + ly as u16;

                if base_x >= grid_rect.x as i32 && (base_x as u16 + 1) < grid_rect.x + grid_rect.width && screen_y < grid_rect.y + grid_rect.height {
                    let idx = (ly * view_w + lx) as usize;
                    if idx < cells.len() && cells[idx].cell_type == 0 {
                        let sym = match indicators.costs {
                            Some(costs) => format!("{:>2}", costs[d].min(99)),
                            None => match d {
                                1 | 2 | 3 => "- ".to_string(),
                                _ => " -".to_string(),
                            },
                        };
                        buf.set_string(base_x as u16, screen_y, sym, ghost_style);
                    }
                }
            }
        }
    }

    // Free cursor marker (drawn last so it stays visible over entities)
    if let Some((cursor_x, cursor_y)) = cursor {
        let (lx, ly) = if walls {
            (cursor_x - view_x, cursor_y - view_y)
        } else {
            (
                (cursor_x - view_x).rem_euclid(state.grid_width),
                (cursor_y - view_y).rem_euclid(state.grid_height),
            )
        };
        if lx >= 0 && lx < view_w && ly >= 0 && ly < view_h {
            let base_x = grid_rect.x as i32 + lx * 2 - char_offset;
            let screen_y = grid_rect.y + ly as u16;
            if base_x >= grid_rect.x as i32
                && (base_x as u16 + 1) < grid_rect.x + grid_rect.width
                && screen_y < grid_rect.y + grid_rect.height
            {
                buf.set_string(
                    base_x as u16, screen_y, "><",
                    Style::default().fg(Color::Black).bg(Color::Cyan).add_modifier(Modifier::BOLD),
                );
            }
        }
    }
}

fn resolve_entity_style(cell: &CellInfo, all_players: &HashMap<i32, PlayerState>, energy_body_indicator: bool) -> (String, Color, Option<Color>) {
    match cell.cell_type {
            0 => ("".to_string(), Color::Reset, None), // Handled by BG logic
            4 => ("██".to_string(), Color::DarkGray, None), // Wall
            5 => ("()".to_string(), Color::Red, None), // Food
            6 => ("**".to_string(), Color::White, None), // Obstacle/Other
            1 | 2 | 3 | 7 => {
                let p_color = if let Some(p) = all_players.get(&cell.player_id) {
                    Color::Rgb(p.color_r, p.color_g, p.color_b)
                } else { Color::Magenta };

                let (r, g, b) = if let Color::Rgb(cr, cg, cb) = p_color { (cr, cg, cb) } else { (255, 0, 255) };
                
                let extra_data = cell.extra_data;
                let is_powered_raw = (extra_data & 0xFF) == 1;
                let weapon_type = extra_data >> 8;

                let is_powered_visual = if !energy_body_indicator { true } else { is_powered_raw };

                let final_color = if is_powered_visual {
                     p_color
                } else {
                     Color::Rgb(r.saturating_sub(100), g.saturating_sub(100), b.saturating_sub(100))
                };

                let sym = match weapon_type {
                    4 => " A",
                    5 => " P",
                    6 => " C",
                    1 | 2 | 3 => " W",
                    _ => if is_powered_visual { "██" } else { "▒▒" }
                };

                let render_color = if cell.cell_type == 7 { Color::Yellow } else { final_color };

                if weapon_type > 0 {
                    // For weapons, text is black, background is the snake segment color
                    (sym.to_string(), Color::Black, Some(render_color))
                } else {
                    (sym.to_string(), render_color, None)
                }
            },
            8 => {
                 let dir = cell.extra_data;
                 let sym = match dir {
                     0 | 4 => "||", 2 | 6 => "==", 1 | 5 => "//", 3 | 7 => "\\\\", _ => "??",
                 };
                 (sym.to_string(), Color::Yellow, None)
            },
            9 => ("▒▒".to_string(), Color::White, None), // Ghost Segment
            10 => {
                let p_color = if let Some(p) = all_players.get(&cell.player_id) {
                    Color::Rgb(p.color_r, p.color_g, p.color_b)
                } else { Color::Cyan };

                let dist = cell.extra_data;
                if dist > 0 {
                    (format!("{:>2}", dist.min(99)), p_color, None)
                } else {
                    ("}{".to_string(), p_color, None)
                }
            },
            12 => {
                let p_color = if let Some(p) = all_players.get(&cell.player_id) {
                    Color::Rgb(p.color_r, p.color_g, p.color_b)
                } else { Color::Cyan };
                (" +".to_string(), p_color, None)
            },
            11 => { // Snail
                let dir = cell.extra_data;
                let sym = match dir {
                    0 => "¡@", 1 => "@/", 2 => "@-", 3 => "@\\",
                    4 => "@!", 5 => "/@", 6 => "-@", 7 => "\\@",
                    _ => "@@",
                };
                (sym.to_string(), Color::LightGreen, None)
            },
            _ => ("  ".to_string(), Color::Reset, None),
        }
}

// ===== Pause Overlay =====

fn render_pause_overlay(frame: &mut Frame, area: Rect, profile_stats: &Option<ProfileStats>) {
    let block = Block::default().borders(Borders::ALL).style(Style::default().bg(Color::DarkGray).fg(Color::White));
    let area = centered_rect(60, 60, area); // Slightly taller for stats
    frame.render_widget(Clear, area);
    frame.render_widget(block, area);

    let inner = area.inner(&ratatui::layout::Margin { vertical: 1, horizontal: 2 });

    let mut lines = vec![
        Line::from(Span::styled("PAUSED", Style::default().add_modifier(Modifier::BOLD).fg(Color::Yellow))),
        Line::from(""),
        Line::from("Controls:"),
        Line::from("  Arrows        : Move"),
        Line::from("  SPACE         : Fire"),
        Line::from("  F             : Strike (Lunge)"),
        Line::from("  P             : Toggle Autopilot"),
        Line::from("  A / Z         : Focus Head/Tail"),
        Line::from("  I             : Inventory"),
        Line::from("  ESC           : Resume"),
        Line::from("  M             : Return to Main Menu"),
        Line::from("  Ctrl+Q        : Quit Simulation"),
        Line::from(""),
    ];

    if let Some(stats) = profile_stats {
        lines.push(Line::from(Span::styled("PLAYER PROFILE (Stellar)", Style::default().add_modifier(Modifier::BOLD).fg(Color::Cyan))));
        lines.push(Line::from(format!("  Lifetime Kills: {}", stats.total_kills)));
        lines.push(Line::from(format!("  Matches Played: {}", stats.matches_played)));
        lines.push(Line::from(format!("  Max Length:     {}", stats.max_length)));
        lines.push(Line::from(format!("  Rank Points:    {}", stats.rank_points)));
        lines.push(Line::from(""));
    }

    lines.push(Line::from(Span::styled("Press ESC to Resume", Style::default().add_modifier(Modifier::ITALIC))));

    let paragraph = Paragraph::new(lines)
        .alignment(Alignment::Center)
        .block(Block::default().borders(Borders::NONE));

    frame.render_widget(paragraph, inner);
}

fn render_boss_warning(frame: &mut Frame, area: Rect, wave_num: i32, boss_type: &str, countdown: i32, multiplier: f32) {
    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(Style::default().fg(Color::Red))
        .style(Style::default().bg(Color::Black)); // Transparent-ish background? No, black to pop

    let area = centered_rect(50, 20, area);
    frame.render_widget(Clear, area);
    frame.render_widget(block, area);

    let inner = area.inner(&ratatui::layout::Margin { vertical: 1, horizontal: 2 });

    let lines = vec![
        Line::from(Span::styled(format!("⚠️  BOSS WAVE #{}  ⚠️", wave_num), Style::default().fg(Color::Red).add_modifier(Modifier::BOLD | Modifier::SLOW_BLINK))),
        Line::from(""),
        Line::from(Span::styled(format!("\"{}\" APPROACHING", boss_type.to_uppercase().replace("_", " ")), Style::default().fg(Color::Yellow))),
        Line::from(""),
        Line::from(format!("Spawning in {}...", countdown)),
        Line::from(""),
        Line::from(Span::styled(format!("Multiplier increasing to {:.1}x", multiplier), Style::default().fg(Color::Cyan))),
    ];

    let paragraph = Paragraph::new(lines)
        .alignment(Alignment::Center)
        .block(Block::default().borders(Borders::NONE));

    frame.render_widget(paragraph, inner);
}

fn render_game_over_overlay(frame: &mut Frame, area: Rect, state: &SimulationState, player: &PlayerState, replay_hash: &str) {
    let bg_color = if state.extraction_countdown == 0 { Color::Green } else { Color::Red };
    let block = Block::default().borders(Borders::ALL).style(Style::default().bg(bg_color).fg(Color::White));

    let area = centered_rect(60, 60, area); // Increased height for hash
    frame.render_widget(Clear, area);
    frame.render_widget(block, area);

    let inner = area.inner(&ratatui::layout::Margin { vertical: 1, horizontal: 2 });

    let title = if state.extraction_countdown == 0 { "EXTRACTION SUCCESS!" } else { "GAME OVER" };

    let lines = vec![
        Line::from(Span::styled(title, Style::default().add_modifier(Modifier::BOLD).fg(Color::White))),
        Line::from(""),
        Line::from(format!("Final Score: {}", player.score)),
        Line::from(format!("Wave Reached: {}", state.current_wave)),
        Line::from(format!("Survival Time: {}:{:02}", state.match_time_seconds / 60, state.match_time_seconds % 60)),
        Line::from(""),
        Line::from(Span::styled("Proof of Gameplay (Hash):", Style::default().add_modifier(Modifier::UNDERLINED))),
        Line::from(Span::styled(format!("{:.16}...", replay_hash), Style::default().fg(Color::Yellow))), // Truncate for UI
        Line::from(""),
        Line::from("Press R to Restart"),
        Line::from("Press M to Main Menu"),
        Line::from("Press Ctrl+Q to Quit"),
    ];

    let paragraph = Paragraph::new(lines)
        .alignment(Alignment::Center)
        .block(Block::default().borders(Borders::NONE));

    frame.render_widget(paragraph, inner);
}

fn centered_rect(percent_x: u16, percent_y: u16, r: Rect) -> Rect {
    let popup_layout = Layout::default()
        .direction(LayoutDirection::Vertical)
        .constraints([
            Constraint::Percentage((100 - percent_y) / 2),
            Constraint::Percentage(percent_y),
            Constraint::Percentage((100 - percent_y) / 2),
        ])
        .split(r);

    Layout::default()
        .direction(LayoutDirection::Horizontal)
        .constraints([
            Constraint::Percentage((100 - percent_x) / 2),
            Constraint::Percentage(percent_x),
            Constraint::Percentage((100 - percent_x) / 2),
        ])
        .split(popup_layout[1])[1]
}
