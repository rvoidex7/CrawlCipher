mod ffi;
mod input;
mod ui;
mod inventory_ui;
mod stellar;
mod config;
mod menu_ui;
mod background;
mod splash_screen_1;
mod splash_screen_2;

use stellar::{entropy, profile, session, profile::ProfileStats};

use menu_ui::{MenuUI, MenuState, MenuAction, render_menu};
use background::BackgroundPattern;
use anyhow::Result;
use clap::Parser;
use crossterm::{
    event::{self, Event, KeyCode, KeyEvent, KeyModifiers, KeyEventKind, MouseEventKind, EnableMouseCapture, DisableMouseCapture},
    execute,
    terminal::{disable_raw_mode, enable_raw_mode, EnterAlternateScreen, LeaveAlternateScreen},
};
use ratatui::{backend::CrosstermBackend, Terminal};
use std::{
    collections::HashMap,
    io::stdout,
    panic::{catch_unwind, AssertUnwindSafe},
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};

use ffi::NativeEngine;
use input::InputHandler;

static STOP_REQUESTED: AtomicBool = AtomicBool::new(false);

/// CrawlCipher - Terminal-based tactical agent simulation
#[derive(Parser, Debug)]
#[command(author, version, about, long_about = None)]
struct Args {
    /// Enable sandbox mode with custom parameters
    #[arg(long)]
    sandbox: bool,

    /// Grid width
    #[arg(long, default_value = "87")]
    grid_width: i32,

    /// Grid height
    #[arg(long, default_value = "50")]
    grid_height: i32,

    /// Maximum energy
    #[arg(long, default_value = "7")]
    energy_max: i32,

    /// Number of bots
    #[arg(long, default_value = "0")]
    bots: i32,

    /// Enable walls (true/false)
    #[arg(long, default_value = "true", action = clap::ArgAction::Set)]
    walls: bool,

    /// Food count
    #[arg(long, default_value = "10")]
    food_count: i32,

    /// Game tick rate in milliseconds (higher is slower)
    #[arg(long, default_value = "150")]
    simulation_speed: u64,

    /// Show grid background (checkerboard)
    #[arg(long, default_value = "true", action = clap::ArgAction::Set)]
    grid_visible: bool,

    /// Energy gain per step
    #[arg(long, default_value = "1")]
    energy_gain: i32,

    /// Cost for 45 degree turn
    #[arg(long, default_value = "2")]
    turn_cost_45: i32,

    /// Cost for 90 degree turn
    #[arg(long, default_value = "5")]
    turn_cost_90: i32,

    /// Cost for >90 degree turn (sharp)
    #[arg(long, default_value = "12")]
    turn_cost_sharp: i32,

    // Strike Settings
    #[arg(long, default_value = "2")]
    strike_start: i32,

    #[arg(long, default_value = "4")]
    strike_end_offset: i32,

    #[arg(long, default_value = "87")]
    strike_max_savings: i32,

    #[arg(long, default_value = "3")]
    initial_length: i32,

    /// Show ghost trail of previous position after Strike (debug)
    #[arg(long, default_value = "false", action = clap::ArgAction::Set)]
    show_ghost_trail: bool,

    /// Show valid move indicators (-)
    #[arg(long, default_value = "false", action = clap::ArgAction::Set)]
    show_move_indicators: bool,

    /// Distance from head for valid move indicators
    #[arg(long, default_value = "2")]
    move_indicator_distance: i32,

    /// Show energy cost number on valid move indicators
    #[arg(long, default_value = "false", action = clap::ArgAction::Set)]
    show_move_indicator_cost: bool,

    /// Snail Speed Divisor (1 = same as agent, 2 = half speed, etc.)
    #[arg(long, default_value = "2")]
    snail_speed: i32,

    /// Snail Score Reward
    #[arg(long, default_value = "50")]
    snail_score: i32,

    /// Snail Energy Reward
    #[arg(long, default_value = "5")]
    snail_energy: i32,

    /// Snail Count (Number of snails on map)
    #[arg(long, default_value = "2")]
    snail_count: i32,

    /// Enable Bonus Energy Overflow Mechanic
    #[arg(long, default_value = "true", action = clap::ArgAction::Set)]
    bonus_mechanic: bool,

    /// Show predicted body position for Strike
    #[arg(long, default_value = "false", action = clap::ArgAction::Set)]
    show_strike_body: bool,

    /// Energy gain per tick while idle (manual mode)
    #[arg(long, default_value = "2")]
    idle_gain: i32,

    /// Give unlimited items for testing
    #[arg(long, default_value = "false", action = clap::ArgAction::Set)]
    unlimited_items: bool,

    /// Show energy drain on body segments
    #[arg(long, default_value = "false", action = clap::ArgAction::Set)]
    energy_body_indicator: bool,
}

struct TerminalGuard;

impl Drop for TerminalGuard {
    fn drop(&mut self) {
        let _ = disable_raw_mode();
        let _ = execute!(stdout(), LeaveAlternateScreen, DisableMouseCapture);
    }
}

fn emit_signal(kind: &str, value: &str) {
    use std::io::Write;
    let mut out = stdout();
    let _ = write!(out, "\x1b]CC;{kind}={value}\x07");
    let _ = out.flush();
}

fn note_size_change(
    size: (u16, u16),
    last_size: &mut Option<(u16, u16)>,
    until: &mut Instant,
) {
    if *last_size != Some(size) {
        *last_size = Some(size);
        *until = Instant::now() + Duration::from_secs(3);
    }
}

#[tokio::main]
async fn main() -> Result<()> {
    #[cfg(target_os = "android")]
    let args = Args::parse_from(["crawlcipher"]);
    #[cfg(not(target_os = "android"))]
    let args = Args::parse();

    // Load Config
    let config = config::load_config("expedition_config.json").unwrap_or_default();

    // Initial Setup
    // Initialize terminal
    enable_raw_mode()?;
    let _guard = TerminalGuard;
    let mut stdout = stdout();
    execute!(stdout, EnterAlternateScreen, EnableMouseCapture)?;

    let backend = CrosstermBackend::new(stdout);
    let mut terminal = Terminal::new(backend)?;

    // Play cinematics
    emit_signal("P", "0");
    emit_signal("U", "splash");
    let _ = splash_screen_2::run(&mut terminal);
    let _ = splash_screen_1::run(&mut terminal);

    let mut menu = MenuUI::new();
    let mut menu_input_handler = input::InputHandler::new();
    let mut menu_input_timer = std::time::Instant::now();
    let mut last_term_size: Option<(u16, u16)> = None;
    let mut size_notice_until = Instant::now();

    // OUTER APP LOOP
    'app_loop: loop {
    if STOP_REQUESTED.load(Ordering::Relaxed) {
        break 'app_loop;
    }
    emit_signal("P", "0");
    emit_signal("U", "menu");

    // Reset menu to main state on app restart
    // Get real terminal size FIRST so grid dimensions are correct before placing snake
    let first_term_size = terminal.size()?;
    menu.update_layout(first_term_size.width, first_term_size.height);
    menu.state = MenuState::MainMenu;
    menu.update_items_for_state();
    menu.reset_snake();
    menu.place_snake_at_first_item();

    // MAIN MENU LOOP
    'menu_loop: loop {
        // 1. Update grid dimensions FIRST (real terminal size, before any snake movement)
        if matches!(menu.state, MenuState::MainMenu | MenuState::BlockchainMenu | MenuState::SettingsHelpMenu | MenuState::BackgroundsMenu | MenuState::MissionSelect) {
            let term_size = terminal.size()?;
            menu.update_layout(term_size.width, term_size.height);
        }

        // 2. Tick snake physics
        if matches!(menu.state, MenuState::MainMenu | MenuState::BlockchainMenu | MenuState::SettingsHelpMenu | MenuState::BackgroundsMenu | MenuState::MissionSelect) {
            menu.tick();

            // 3. Check if a dash action completed
            if let Some(action) = menu.poll_dash_action() {
                match action {
                    MenuAction::MenuBlockchainPlay => {
                        menu.state = MenuState::BlockchainMenu;
                        menu.update_items_for_state();
                        menu.reset_snake();
                        menu.place_snake_at_first_item();
                    }
                    MenuAction::MenuOfflinePlay => {
                        menu.secret_key.clear();
                        menu.nickname = "GHOST".to_string();
                        menu.state = MenuState::MissionSelect;
                        menu.mission_selection = 0;
                        menu.update_items_for_state();
                        menu.reset_snake();
                        menu.place_snake_at_first_item();
                    }
                    MenuAction::MenuLanP2PPlay => {
                        // Coming Soon (do nothing or show a message later)
                    }
                    MenuAction::MenuSettingsHelp => {
                        menu.state = MenuState::SettingsHelpMenu;
                        menu.update_items_for_state();
                        menu.reset_snake();
                        menu.place_snake_at_first_item();
                    }
                    MenuAction::ExitTerminal => {
                        break 'app_loop;
                    }
                    MenuAction::BlockchainStart => {
                        if !menu.secret_key.is_empty() {
                            menu.state = MenuState::MissionSelect;
                            menu.update_items_for_state();
                            menu.reset_snake();
                            menu.place_snake_at_first_item();
                        } else {
                            menu.state = MenuState::CredentialsInput;
                            menu.cred_stage = 0;
                            menu.error_msg = None;
                        }
                    }
                    MenuAction::StartExpedition => { menu.mission_selection = 0; break 'menu_loop; }
                    MenuAction::StartPuzzle1 => { menu.mission_selection = 1; break 'menu_loop; }
                    MenuAction::StartPuzzle2 => { menu.mission_selection = 2; break 'menu_loop; }
                    MenuAction::StartPuzzle3 => { menu.mission_selection = 3; break 'menu_loop; }
                    MenuAction::BlockchainManageCreds => {
                        menu.state = MenuState::CredentialsInput;
                        menu.cred_stage = 0;
                        menu.error_msg = None;
                    }
                    MenuAction::SettingsBackgrounds => {
                        menu.state = MenuState::BackgroundsMenu;
                        menu.update_items_for_state();
                        menu.reset_snake();
                        menu.place_snake_at_first_item();
                    }
                    MenuAction::SettingsHelpManual => {
                        menu.state = MenuState::HelpManual;
                    }
                    MenuAction::BackToMainMenu => {
                        menu.state = MenuState::MainMenu;
                        menu.update_items_for_state();
                        menu.reset_snake();
                        menu.place_snake_at_first_item();
                    }
                    MenuAction::BackgroundSelect(idx) => {
                        menu.selected_bg_index = idx;
                        menu.custom_bg_loaded = false;
                        menu.reload_background();
                    }
                    MenuAction::BackgroundCustom => {
                        menu.state = MenuState::CustomBackgroundInput;
                        menu.error_msg = None;
                        menu.custom_bg_path.clear();
                    }
                    MenuAction::BackToSettings => {
                        menu.state = MenuState::SettingsHelpMenu;
                        menu.update_items_for_state();
                        menu.reset_snake();
                        menu.place_snake_at_first_item();
                    }
                }
            }
        }

        terminal.draw(|f| {
            let sz = (f.size().width, f.size().height);
            note_size_change(sz, &mut last_term_size, &mut size_notice_until);
            render_menu(f, f.size(), &menu);
            if Instant::now() < size_notice_until {
                ui::render_size_notice(f, sz);
            }
        })?;

        let start_frame = std::time::Instant::now();
        let frame_duration = Duration::from_millis(16); // ~60fps for smooth animation

        loop {
            if STOP_REQUESTED.load(Ordering::Relaxed) {
                break 'app_loop;
            }
            let elapsed = start_frame.elapsed();
            if elapsed >= frame_duration {
                break;
            }
            let timeout = frame_duration - elapsed;

            if event::poll(timeout)? {
                // Drain all available events
                while event::poll(Duration::from_millis(0))? {
                    let ev = event::read()?;
                    if menu.handle_event(ev, &mut menu_input_handler) == Some(false) {
                        break 'app_loop;
                    }
                } // end while (draining events)
            } // end if event::poll
        } // end loop waiting for frame_duration

        // Resolve the accumulated direction for MainMenu every 50ms window
        // This provides a "chording" window for the user to press e.g., Up+Right together
        if matches!(menu.state, MenuState::MainMenu | MenuState::BackgroundsMenu | MenuState::BlockchainMenu | MenuState::SettingsHelpMenu | MenuState::MissionSelect) && menu_input_timer.elapsed() >= Duration::from_millis(50) {
            if let Some(dir) = menu_input_handler.resolve_direction() {
                menu.mouse_focus_active = false;
                menu.snake.set_direction(dir);
            }
            menu_input_timer = std::time::Instant::now();
        }
    }

    // Determine Seed & Profile based on Mode
    let is_offline = menu.secret_key.is_empty();

    let seed;
    let profile_stats;

    if !is_offline {
        // Online Mode: Smart Contract Session Lock first, THEN derive the seed from the
        // ledger closed right after the lock. This is the "seed committed before play"
        // property — the seed must not be knowable (let alone re-rollable) before the lock
        // transaction lands on-chain.
        // Since we are inside tui now, printing is bad.
        // We should render a loading screen. For MVP we just wait.
        let loadout_items = vec!["PISTOL_1".to_string(), "RIFLE_1".to_string(), "LASER_1".to_string()];

        // Temporarily leave raw mode to print contract output clearly
        let _ = crossterm::terminal::disable_raw_mode();

        let lock_result = session::lock_session(&menu.secret_key, loadout_items).await;
        if let Err(e) = &lock_result {
            eprintln!("Failed to lock session assets: {}", e);
            tokio::time::sleep(Duration::from_secs(2)).await;
        }

        // Derive the seed from the ledger sequence right after the lock (sequence = lock_seq + 1),
        // polling briefly if it hasn't closed yet. Falls back to the legacy "latest ledger"
        // entropy (and finally a constant) if the lock, the contract read, or the ledger fetch
        // are unavailable — e.g. stellar-cli missing/demo mode — so local/offline-CLI
        // development keeps working without crashing.
        seed = 'derive_seed: {
            if lock_result.is_ok() {
                if let Ok(Some(lock_seq)) = session::get_lock_seq(&menu.secret_key).await {
                    let target_seq = lock_seq + 1;
                    const MAX_POLL_ATTEMPTS: u32 = 8;
                    for attempt in 0..MAX_POLL_ATTEMPTS {
                        if attempt > 0 {
                            // Stellar ledgers close roughly every 5-6s; wait for the next one.
                            tokio::time::sleep(Duration::from_secs(2)).await;
                        }
                        if let Ok(hash) = entropy::fetch_ledger_hash_by_sequence(target_seq).await {
                            break 'derive_seed entropy::hash_to_seed(&hash);
                        }
                    }
                }
            }

            // Fallback: legacy "latest ledger" entropy.
            match entropy::fetch_latest_ledger_hash().await {
                Ok(hash) => entropy::hash_to_seed(&hash),
                Err(_) => 12345,
            }
        };

        let _ = crossterm::terminal::enable_raw_mode();

        // Validate Public Key if possible or just use dummy account
        let account_id = std::env::var("STELLAR_ACCOUNT_ID").unwrap_or("GAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAWHF".to_string());
        profile_stats = profile::fetch_profile(&account_id).await.ok();
    } else {
        // Offline Mode
        seed = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or(std::time::Duration::from_secs(0))
            .as_millis() as i64;
        profile_stats = None;
    }

    // Load Background
    let mut bg = BackgroundPattern::new();
    bg.set_seed(seed);
    
    if menu.custom_bg_loaded {
        let _ = bg.load_from_file(&menu.custom_bg_path);
    } else if menu.selected_bg_index < menu.embedded_bgs.len() {
        let selected_bg = &menu.embedded_bgs[menu.selected_bg_index];
        if selected_bg == "PROCEDURAL_CRYPTO" {
            bg.enable_procedural();
        } else {
            bg.load_from_embedded(selected_bg);
        }
    }

    // Create the Proprietary Engine simulation instance via FFI with full configuration
    // Apply overrides from config if present, else use CLI/Defaults
    let initial_len = if config.expedition.spawn.initial_snake_length > 0 { config.expedition.spawn.initial_snake_length } else { args.initial_length };
    let initial_bots = if config.expedition.spawn.initial_bot_count > 0 { config.expedition.spawn.initial_bot_count } else { args.bots };

    // Explicitly seed the simulation with fetched entropy for deterministic verification
    let simulation = NativeEngine::new(
        seed,
        &menu.nickname,
        args.grid_width,
        args.grid_height,
        args.food_count,
        args.walls,
        args.energy_max,
        args.energy_gain,
        args.turn_cost_45,
        args.turn_cost_90,
        args.turn_cost_sharp,
    );

    // Configure Strike & Length
    simulation.process_input(8, 9, args.strike_start);
    simulation.process_input(8, 10, args.strike_end_offset);
    simulation.process_input(8, 11, args.strike_max_savings);
    simulation.process_input(8, 12, initial_len);
    simulation.process_input(8, 13, if args.show_ghost_trail { 1 } else { 0 });
    simulation.process_input(8, 14, args.snail_speed);
    simulation.process_input(8, 15, args.snail_score);
    simulation.process_input(8, 16, args.snail_energy);
    simulation.process_input(8, 17, if args.bonus_mechanic { 1 } else { 0 });
    simulation.process_input(8, 18, args.snail_count);
    simulation.process_input(8, 19, if args.show_strike_body { 1 } else { 0 });
    simulation.process_input(8, 21, args.idle_gain);
    simulation.process_input(8, 22, if args.unlimited_items { 1 } else { 0 });

    let (mode, puzzle_id) = match menu.mission_selection {
        0 => ("Expedition", ""),
        1 => ("Puzzle", "The Narrow Path"),
        2 => ("Puzzle", "Laser Gate"),
        3 => ("Puzzle", "Prism Chamber"),
        _ => ("Expedition", "")
    };
    simulation.set_game_mode(mode, puzzle_id);

    // Note: the online-mode Smart Contract Session Lock now happens earlier, as part of
    // seed derivation above (lock -> get_lock_seq -> ledger fetch -> seed), so the seed is
    // provably committed before the engine is constructed.

    // Start simulation with bots
    simulation.process_input(5, initial_bots, 0);

    // Input handler for 8-directional combo detection
    let mut input_handler = InputHandler::new();

    // Simulation loop
    let tick_rate = Duration::from_millis(args.simulation_speed);
    let mut last_tick = Instant::now();

    // Camera Smoothing Variables (f64 for precision)
    let mut state = simulation.get_simulation_state();
    let mut last_phase = -1;
    let mut player = simulation.get_player_state(state.local_player_id);
    let mut camera_x = player.focused_x as f64;
    let mut camera_y = player.focused_y as f64;

    // Inventory State
    let mut show_inventory = false;
    let mut inventory_index = 0;

    // Free navigation cursor + mouse drag anchor (col, row, camera_x, camera_y)
    let mut cursor: Option<(i32, i32)> = None;
    let mut goto_text = String::new();
    let mut drag_anchor: Option<(u16, u16, f64, f64)> = None;

    let mut availability_cells = vec![
        ffi::CellInfo::default();
        (state.grid_width * state.grid_height) as usize
    ];
    let mut last_availability = String::new();

    'sim_loop: loop {
        if STOP_REQUESTED.load(Ordering::Relaxed) {
            break 'app_loop;
        }
        // Poll for input events (10ms timeout serves as render loop pace)
        if event::poll(Duration::from_millis(10))? {
            while event::poll(Duration::from_millis(0))? {
                match event::read()? {
                    Event::Mouse(m)
                        if !show_inventory && state.simulation_state != 2 && state.simulation_state != 3 =>
                    {
                        match m.kind {
                            MouseEventKind::Down(_) => {
                                cursor = ui::screen_to_world(
                                    m.column, m.row, terminal.size()?, &state,
                                    camera_x, camera_y.round() as i32, show_inventory,
                                );
                                drag_anchor = cursor.map(|_| (m.column, m.row, camera_x, camera_y));
                                goto_text.clear();
                            }
                            MouseEventKind::Drag(_) => {
                                if let (Some((c0, r0, cam0_x, cam0_y)), Some(grabbed)) = (drag_anchor, cursor) {
                                    let dx = (m.column as i32 - c0 as i32) / 2;
                                    let dy = m.row as i32 - r0 as i32;
                                    let gw = state.grid_width as f64;
                                    let gh = state.grid_height as f64;
                                    camera_x = cam0_x - dx as f64;
                                    camera_y = cam0_y - dy as f64;
                                    if args.walls {
                                        camera_x = camera_x.clamp(0.0, (gw - 1.0).max(0.0));
                                        camera_y = camera_y.clamp(0.0, (gh - 1.0).max(0.0));
                                    } else if gw > 0.0 && gh > 0.0 {
                                        camera_x = camera_x.rem_euclid(gw);
                                        camera_y = camera_y.rem_euclid(gh);
                                    }
                                    cursor = Some(grabbed);
                                }
                            }
                            MouseEventKind::Up(_) => { drag_anchor = None; }
                            _ => {}
                        }
                    }
                    Event::Key(key) => {
                if key.kind == KeyEventKind::Release {
                    continue;
                }

                // Complete quit from anywhere
                if key.modifiers.contains(KeyModifiers::CONTROL) && (key.code == KeyCode::Char('q') || key.code == KeyCode::Char('Q')) {
                    break 'app_loop;
                }
                // Return to main menu from pause/game over, even while cursor is free
                if (state.simulation_state == 2 || state.simulation_state == 3) && (key.code == KeyCode::Char('m') || key.code == KeyCode::Char('M')) {
                    break 'sim_loop;
                }

                if show_inventory {
                    match key.code {
                        KeyCode::Char('i') | KeyCode::Char('I') => {
                            show_inventory = false;
                            emit_signal("U", "playing");
                        }
                        KeyCode::Up => {
                            if inventory_index > 0 { inventory_index -= 1; }
                        }
                        KeyCode::Down => {
                            let count = simulation.get_backpack(player.id).len();
                            if inventory_index < count.saturating_sub(1) { inventory_index += 1; }
                        }
                        KeyCode::Char('a') | KeyCode::Char('A') => {
                            let jump = if key.modifiers.contains(KeyModifiers::SHIFT) { 1 } else { 0 };
                            simulation.process_input(2, jump, 0);
                        }
                        KeyCode::Char('z') | KeyCode::Char('Z') => {
                            let jump = if key.modifiers.contains(KeyModifiers::SHIFT) { 1 } else { 0 };
                            simulation.process_input(3, jump, 0);
                        }
                        KeyCode::Enter => {
                            let backpack = simulation.get_backpack(player.id);
                            let grouped = crate::inventory_ui::group_backpack(&backpack);
                            if let Some(group) = grouped.get(inventory_index) {
                                simulation.equip_item(player.id, &group.first_id, player.focused_segment, 1); // 1 = Right
                            }
                        }
                        KeyCode::Char('u') | KeyCode::Char('U') => {
                            simulation.unequip_item(player.id, player.focused_segment);
                        }
                        _ => {}
                    }
                } else if cursor.is_some() {
                    match key.code {
                        KeyCode::Esc => {
                            cursor = None;
                            drag_anchor = None;
                            goto_text.clear();
                            camera_x = player.focused_x as f64;
                            camera_y = player.focused_y as f64;
                        }
                        KeyCode::Enter => {
                            if let Some(target) = ui::parse_coord(&goto_text, state.grid_width, state.grid_height) {
                                camera_x = target.0 as f64;
                                camera_y = target.1 as f64;
                                cursor = Some(target);
                                goto_text.clear();
                            }
                        }
                        KeyCode::Backspace => { goto_text.pop(); }
                        KeyCode::Char(c) if c.is_ascii_alphabetic() || c.is_ascii_digit() => {
                            if goto_text.len() < 8 {
                                goto_text.push(c.to_ascii_uppercase());
                            }
                        }
                        _ => {}
                    }
                } else {
                    if key.code == KeyCode::Char('i') || key.code == KeyCode::Char('I') {
                        show_inventory = true;
                        emit_signal("U", "inventory");
                        inventory_index = 0;
                        // Reset input handler to stop movement if any pending
                        input_handler.reset();
                    } else if handle_key_event(key, &simulation, &mut input_handler, args.bots) {
                        // Exit requested from within handle_key_event
                        break 'app_loop;
                    }
                }
                    }
                    _ => {}
                }
            }
        }

        // Resolve accumulated inputs before simulation update
        if last_tick.elapsed() >= tick_rate {
            // Only resolve movement if inventory is closed
            if !show_inventory {
                input_handler.resolve_and_send(&simulation);
            }
            simulation.update();
            last_tick = Instant::now();
        }

        // Refresh State
        state = simulation.get_simulation_state();
        if state.simulation_state != last_phase {
            emit_signal("P", &state.simulation_state.to_string());
            last_phase = state.simulation_state;
        }
        player = simulation.get_player_state(state.local_player_id);

        let can_strike = {
            let read = simulation.get_grid_cells(
                &mut availability_cells, 0, 0, state.grid_width, state.grid_height,
            ).min(availability_cells.len() as i32);
            (0..read as usize).any(|i| {
                availability_cells[i].cell_type == 10
                    && availability_cells[i].player_id == player.id
            })
        };
        let availability = format!("{}:{}", player.valid_moves_mask, if can_strike { 1 } else { 0 });
        if availability != last_availability {
            emit_signal("A", &availability);
            last_availability = availability;
        }

        // Smooth Camera Logic
        // Target is free cursor when detached, otherwise player focus
        let active_cursor = if state.simulation_state == 2 || state.simulation_state == 3 {
            None
        } else {
            cursor
        };
        let (target_x, target_y) = match active_cursor {
            Some(_) => (camera_x, camera_y), // camera stays where drag/go-to left it
            None => (player.focused_x as f64, player.focused_y as f64),
        };
        let grid_w = state.grid_width as f64;
        let grid_h = state.grid_height as f64;

        // Handle Wrapping for interpolation
        // If distance > half width, warp the "target" closer (add/sub width)
        let mut adj_target_x = target_x;
        let mut adj_target_y = target_y;

        if !args.walls {
            if (target_x - camera_x).abs() > grid_w / 2.0 {
                if target_x > camera_x { adj_target_x -= grid_w; } else { adj_target_x += grid_w; }
            }
            if (target_y - camera_y).abs() > grid_h / 2.0 {
                if target_y > camera_y { adj_target_y -= grid_h; } else { adj_target_y += grid_h; }
            }
        }

        // Distance check to prevent jitter on single steps
        let dx = adj_target_x - camera_x;
        let dy = adj_target_y - camera_y;
        let dist_sq = dx * dx + dy * dy;

        // Hybrid approach:
        // If distance is small (<= 1.5 units), snap instantly (prevents jitter during normal move).
        // If distance is large (Strike, Jump), use sub-grid Lerp for smoothness.

        if dist_sq <= 2.25 { // 1.5^2
            camera_x = adj_target_x;
            camera_y = adj_target_y;
        } else {
            let lerp = 0.15;
            camera_x += dx * lerp;
            camera_y += dy * lerp;
        }

        // Normalize back to grid range if wrapped
        if !args.walls {
            camera_x = (camera_x + grid_w) % grid_w;
            camera_y = (camera_y + grid_h) % grid_h;
        }

        let mut all_players = HashMap::new();
        // Fetch active players to get their visual properties (colors)
        // Scan a reasonable range of IDs (local + bots usually < 20)
        for i in 0..20 {
            let p = simulation.get_player_state(i);
            if p.id != -1 && p.is_alive != 0 {
                all_players.insert(p.id, p);
            }
        }
        // Ensure local player is included for color lookup even if dead?
        // If dead, they might not be on grid, but good to have.
        all_players.insert(player.id, player);

        let indicators = args.show_move_indicators.then_some(ui::MoveIndicators {
            distance: args.move_indicator_distance.max(1),
            costs: if args.show_move_indicator_cost {
                Some(ui::move_indicator_costs(
                    player.last_direction,
                    args.turn_cost_45,
                    args.turn_cost_90,
                    args.turn_cost_sharp,
                ))
            } else {
                None
            },
        });

        terminal.draw(|f| {
            let sz = (f.size().width, f.size().height);
            note_size_change(sz, &mut last_term_size, &mut size_notice_until);
            ui::render(f, &state, &player, &all_players, &simulation, args.grid_visible, camera_x, camera_y.round() as i32, indicators, &profile_stats, &config, &bg, show_inventory, inventory_index, args.energy_body_indicator, active_cursor);
            if let Some(c) = active_cursor {
                ui::render_nav_helper(f, &goto_text, c);
            }
            if Instant::now() < size_notice_until {
                ui::render_size_notice(f, sz);
            }
        })?;
    }

    // Handle Simulation Complete - Submit Profile & Session Unlock
    let final_state = simulation.get_simulation_state();
    if final_state.simulation_state == 3 || final_state.portal_state == 2 { // Simulation Complete or Extract
        let final_player = simulation.get_player_state(final_state.local_player_id);

        let new_stats = ProfileStats {
            total_kills: profile_stats.as_ref().map(|s| s.total_kills).unwrap_or(0) + final_player.kills as i64,
            max_length: profile_stats.as_ref().map(|s| s.max_length).unwrap_or(0).max(final_player.body_length as i64),
            matches_played: profile_stats.as_ref().map(|s| s.matches_played).unwrap_or(0) + 1,
            rank_points: profile_stats.as_ref().map(|s| s.rank_points).unwrap_or(0) + final_player.score as i64 / 10,
        };

        if !menu.secret_key.is_empty() {
            // Disable raw mode so terminal output is readable
            crossterm::terminal::disable_raw_mode().unwrap_or_default();

            let simulation_hash = simulation.get_replay_hash();

            // 1. Unlock Session
            if let Err(e) = session::unlock_session(&menu.secret_key, &simulation_hash).await {
                eprintln!("Failed to unlock session: {}", e);
            }
            tokio::time::sleep(Duration::from_millis(500)).await;

            // 2. Update Profile
            match profile::update_profile(&menu.secret_key, &new_stats).await {
                Ok(_) => {}, // Success
                Err(_) => {}, // Error
            }
            tokio::time::sleep(Duration::from_secs(2)).await;

            // Re-enable raw mode before looping back to main menu
            crossterm::terminal::enable_raw_mode().unwrap_or_default();
        }
    }

    // End of app_loop iteration, clears terminal and resets to main menu
    let _ = terminal.clear();
    }

    // Cleanup terminal
    disable_raw_mode()?;
    execute!(terminal.backend_mut(), LeaveAlternateScreen, DisableMouseCapture)?;
    terminal.show_cursor()?;

    Ok(())
}

#[no_mangle]
pub extern "C" fn crawlcipher_run() -> i32 {
    match catch_unwind(AssertUnwindSafe(main)) {
        Ok(Ok(())) => 0,
        Ok(Err(error)) => {
            eprintln!("CrawlCipher TUI failed: {error}");
            1
        }
        Err(_) => 1,
    }
}

#[no_mangle]
pub extern "C" fn crawlcipher_reset_stop() {
    STOP_REQUESTED.store(false, Ordering::Relaxed);
}

#[no_mangle]
pub extern "C" fn crawlcipher_request_stop() {
    STOP_REQUESTED.store(true, Ordering::Relaxed);
}

fn handle_key_event(
    key: KeyEvent,
    simulation: &NativeEngine,
    input_handler: &mut InputHandler,
    bot_count: i32,
) -> bool {
    match key.code {
        // Exit is handled directly in main loop now to break 'app_loop
        KeyCode::Char('q') | KeyCode::Char('Q')
            if key.modifiers.contains(KeyModifiers::CONTROL) =>
        {
            return true; // Still returns true, handled appropriately
        }

        // Restart
        KeyCode::Char('r') | KeyCode::Char('R') => {
            simulation.process_input(5, bot_count, 0);
            input_handler.reset();
        }

        // Arrow keys - accumulate for this frame
        KeyCode::Up => input_handler.handle_key_direction(0, -1),
        KeyCode::Down => input_handler.handle_key_direction(0, 1),
        KeyCode::Left => input_handler.handle_key_direction(-1, 0),
        KeyCode::Right => input_handler.handle_key_direction(1, 0),

        // Focus: A = towards head, Z = towards tail
        KeyCode::Char('a') | KeyCode::Char('A') => {
            let jump = if key.modifiers.contains(KeyModifiers::SHIFT) { 1 } else { 0 };
            simulation.process_input(2, jump, 0);
        }
        KeyCode::Char('z') | KeyCode::Char('Z') => {
            let jump = if key.modifiers.contains(KeyModifiers::SHIFT) { 1 } else { 0 };
            simulation.process_input(3, jump, 0);
        }

        // Fire weapon
        KeyCode::Char(' ') => simulation.process_input(1, 0, 0),

        // Dash/Slingshot
        KeyCode::Char('f') | KeyCode::Char('F') => simulation.process_input(4, 0, 0),

        // Autopilot Toggle
        KeyCode::Char('p') | KeyCode::Char('P') => simulation.process_input(9, 0, 0),

        // Pause / Resume
        KeyCode::Esc => simulation.process_input(7, 0, 0),

        _ => {}
    }

    false
}