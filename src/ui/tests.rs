//! Tests of the window: panels, header, gauges, inline code baseline.
use super::*;
use super::{conversation::*, header::*};

#[cfg(test)]
mod panel_tests {
    use super::*;
    #[test]
    fn custom_strata_profile_shows_mtp_and_vision_switches() {
        let mut app = crate::app_tests::app();
        let mut model = crate::backends::ModelChoice::strata();
        model.key = "strata:custom-profile".into(); model.load_key = "custom-profile.json".into();
        app.store.settings.selected_model = model.key.clone(); app.models = vec![model];
        let ctx = crate::theme::test_context();
        for language in [crate::i18n::Language::Russian, crate::i18n::Language::English] {
            language.activate();
            let output = ctx.run(egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(1000.0,900.0))), ..Default::default() }, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| app.context_size_picker(ui,ctx));
            });
            let labels: Vec<_> = output.shapes.iter().filter_map(|s| match &s.shape {
                egui::Shape::Text(t) => Some(t.galley.job.text.as_str()), _ => None
            }).collect();
            assert!(labels.iter().any(|s| s.starts_with("MTP")), "{labels:?}");
            assert!(labels.iter().any(|s| s.starts_with("Vision")), "{labels:?}");
        }
        crate::i18n::Language::Russian.activate();
    }

    #[test]
    fn transcript_width_centers_messages_reflows_cache_and_persists() {
        let mut app = crate::app_tests::app();
        app.store.settings.transcript_width = 640.0;
        for n in 0..40 {
            app.store.chats[0].messages.push(Message::new(
                "assistant",
                format!("Message {n}\n\n{}", "A paragraph for wrapping. ".repeat(25)),
            ));
        }
        let ctx = crate::theme::test_context();
        let mut time = 0.0;
        let mut frame = |app: &mut App| {
            time += 0.1;
            ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(1400.0, 900.0),
                    )),
                    time: Some(time),
                    ..Default::default()
                },
                |ctx| app.conversation(ctx),
            )
        };
        frame(&mut app);
        let shown = frame(&mut app);
        fn check(shape: &egui::Shape, count: &mut usize) {
            match shape {
                egui::Shape::Vec(shapes) => {
                    for shape in shapes {
                        check(shape, count);
                    }
                }
                egui::Shape::Text(t) if t.galley.job.text.starts_with("Message ") => {
                    let rect = t.galley.rect.translate(t.pos.to_vec2());
                    assert!(
                        rect.left() > 370.0 && rect.right() < 1025.0,
                        "message should stay in centered 640 px column: {rect:?}"
                    );
                    *count += 1;
                }
                _ => {}
            }
        }
        let mut count = 0;
        for shape in &shown.shapes {
            check(&shape.shape, &mut count);
        }
        assert!(count > 0);
        let id = egui::Id::new(("history-geometry", app.store.active));
        app.store.settings.transcript_width = 960.0;
        frame(&mut app);
        let geometry = ctx
            .data(|d| d.get_temp::<crate::history_layout::HistoryLayout>(id))
            .unwrap();
        assert_eq!(geometry.skipped, 0, "width changes must remeasure messages");
        app.persist();
        assert_eq!(
            Store::load(&app.data_file)
                .unwrap()
                .settings
                .transcript_width,
            960.0
        );
        assert_eq!(transcript_width(400.0, 960.0), 400.0);
        assert_eq!(transcript_width(1400.0, 0.0), 1400.0);
        let mut legacy = serde_json::to_value(model::Settings::default()).unwrap();
        legacy.as_object_mut().unwrap().remove("transcript_width");
        assert_eq!(
            serde_json::from_value::<model::Settings>(legacy)
                .unwrap()
                .transcript_width,
            0.0
        );
    }
    #[test]
    fn reply_events_keep_order_across_save_and_retry() {
        use crate::model::ReplyBlock::*;
        use crate::agent_tools::{Action, State};
        let mut app = crate::app_tests::app();
        let ctx = theme::test_context();
        app.store.chats[0].messages.push(Message::new("assistant", String::new()));
        app.start_reply_tracking();
        let tool = |id, state| Event::AgentAction(app.request_id, Action {
            id, state, tool: "read_file".into(), project: String::new(),
            arguments: serde_json::json!({"path":format!("{id}.rs")}),
            result: String::new(), before: None, after: None, image: None,
        });
        for event in [
            Event::Reasoning("ду".into()), Event::Reasoning("маю".into()),
            tool(1, State::Running), tool(1, State::Done),
            Event::Chunk("Нашёл".into()), Event::Chunk("!".into()),
            Event::Reasoning("ещё".into()), tool(2, State::Running),
            tool(2, State::Done), tool(3, State::Done),
            Event::Chunk("\n\nГотово".into()),
        ] { app.tx.send(event).unwrap(); }
        app.poll(&ctx);
        app.persist();
        let mut store = crate::storage::load(&app.data_file).unwrap();
        let m = store.chats[0].messages.last_mut().unwrap();
        let expected = vec![Thinking(0..10), Tools(0..1), Text(0..11), Thinking(10..16),
            Tools(1..3), Text(11..25)];
        assert_eq!(m.reply_blocks().as_ref(), expected.as_slice());
        assert_eq!(m.content, "Нашёл!\n\nГотово");
        assert!(m.agent_actions.iter().all(|a| a.state == State::Done));
        m.regenerate("retry".into());
        assert!(m.reply_blocks().is_empty());
        m.append_text("new");
        m.select_version(0);
        assert_eq!(m.blocks, expected);
        m.select_version(1);
        assert_eq!(m.blocks, [Text(0..3)]);
    }

    #[test]
    fn thinking_cards_expand_independently_without_an_inner_height_limit() {
        let ctx = theme::test_context();
        let long = "line of thought\n".repeat(60);
        let mut time = 0.;
        let mut frame = |click: Option<egui::Pos2>| {
            time += 0.1;
            let mut events = vec![];
            if let Some(pos) = click {
                events.push(egui::Event::PointerMoved(pos));
                for pressed in [true, false] {
                    events.push(egui::Event::PointerButton {
                        pos, pressed, button: egui::PointerButton::Primary, modifiers: egui::Modifiers::NONE,
                    });
                }
            }
            let mut heights = [0.; 2];
            let output = ctx.run(egui::RawInput {
                events, time: Some(time),
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(820., 2600.))),
                ..Default::default()
            }, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    for (i, h) in heights.iter_mut().enumerate() {
                        let before = ui.cursor().top();
                        reasoning_block(ui, egui::Id::new(("thought",i)), &long, false, 17.);
                        *h = ui.cursor().top() - before;
                    }
                });
            });
            let mut labels = std::collections::HashMap::new();
            for item in output.shapes {
                if let egui::Shape::Text(t) = item.shape {
                    labels.entry(t.galley.job.text.clone()).or_insert(t.pos + t.galley.rect.center().to_vec2());
                }
            }
            (labels, heights)
        };
        frame(None);
        let (closed, base) = frame(None);
        frame(Some(closed[tr("Thinking")]));
        let (compact, sizes) = frame(None);
        assert!(sizes[0] > 300. && sizes[0] < 500.);
        assert_eq!(sizes[1], base[1]);
        frame(Some(compact[tr("Expand fully")]));
        let (full, sizes) = frame(None);
        assert!(sizes[0] > 900.);
        assert_eq!(sizes[1], base[1]);
        frame(Some(full[tr("Compact view")]));
        assert!(frame(None).1[0] < 500.);
    }

    #[test]
    fn streaming_coalesces_without_delaying_completion_or_dropping_tokens() {
        for (focused, minimized, expected) in [(true, false, 42), (false, false, 200), (false, true, 500)] {
            let ctx = crate::theme::test_context();
            let (tx, rx) = std::sync::mpsc::channel();
            for predicted_dt in [1./60., 1./144., 1./30.] {
                let mut input = egui::RawInput { focused, predicted_dt, ..Default::default() };
                input.viewports.get_mut(&egui::ViewportId::ROOT).unwrap().minimized = Some(minimized);
                let mut frame = |finish: bool| {
                    let out = ctx.run(input.take(), |ctx| {
                        for _ in 0..16 {
                            crate::service::notify(&tx, ctx, Event::Chunk("test".into()));
                        }
                        if finish { crate::service::notify(&tx, ctx, Event::Done(false)); }
                    });
                    let events = rx.try_iter().collect::<Vec<_>>();
                    assert_eq!(events.iter().filter(|e| matches!(e, Event::Chunk(_))).count(), 16);
                    out.viewport_output[&egui::ViewportId::ROOT].repaint_delay
                };
                frame(false);
                frame(false);
                let delay = frame(false);
                assert_eq!(delay, Duration::from_millis(expected), "{focused} {minimized} {predicted_dt}");
                assert_eq!(frame(true), Duration::ZERO);
            }
        }
    }

    #[test]
    fn explorer_receives_a_native_absolute_chat_directory() {
        let app = crate::app_tests::app();
        let index = app.data_file.parent().unwrap().join("project (x86)/runtime/native-gui/chats.json");
        let dir = crate::storage::ensure_chats_dir(&index).unwrap();
        let encoded = shell_folder(&dir).unwrap();
        assert_eq!(encoded.last(), Some(&0));
        let path = String::from_utf16(&encoded[..encoded.len()-1]).unwrap();
        assert!(!path.contains('/') && !path.starts_with(r"\\?\"));
        assert!(path.ends_with(r"project (x86)\runtime\native-gui\chats"));
        assert_eq!(std::fs::canonicalize(path).unwrap(), std::fs::canonicalize(dir).unwrap());
    }

    #[test]
    fn title_bar_draws_the_chosen_model_icon() {
        let ctx = crate::theme::test_context();
        let mut app = crate::app_tests::app();
        app.store.settings.theme.apply(&ctx);
        for icon in crate::icons::ModelIcon::ALL {
            app.store.settings.model_icon = icon;
            let output = ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(1440.0, 900.0),
                    )),
                    time: Some(0.0),
                    ..Default::default()
                },
                |ctx| app.window_chrome(ctx),
            );
            let shapes = output.shapes.len();
            assert!(shapes > 0, "no shapes drawn for {icon:?}");
        }
    }

    #[test]
    fn title_bar_icon_follows_the_size_setting() {
        let ctx = crate::theme::test_context();
        let mut app = crate::app_tests::app();
        app.store.settings.theme.apply(&ctx);
        app.store.settings.model_icon = crate::icons::ModelIcon::Cube;
        assert_eq!(crate::ui::chrome::title_bar_height(18.0), 42.0);
        assert_eq!(crate::ui::chrome::title_bar_height(48.0), 60.0);
        let mut widths = Vec::new();
        for size in [18.0, 22.0, 30.0, 48.0] {
            app.store.settings.model_icon_size = size;
            let output = ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(1440.0, 900.0),
                    )),
                    time: Some(0.0),
                    ..Default::default()
                },
                |ctx| app.window_chrome(ctx),
            );
            // The title sits right after the icon, so its x position grows
            // with the icon size — measure it instead of raw line extents.
            let mut title_x = f32::MAX;
            for item in &output.shapes {
                if let egui::Shape::Text(t) = &item.shape {
                    if t.galley.job.text.starts_with("loc.ai") {
                        title_x = title_x.min(t.pos.x);
                    }
                }
            }
            assert!(title_x < f32::MAX, "no title drawn at {size} px");
            widths.push(title_x);
        }
        assert!(widths.windows(2).all(|w| w[1] > w[0]), "title must shift right as the icon grows: {widths:?}");
    }

    #[test]
    fn continuous_animation_repaint_budget() {
        for (busy, focused, animations) in [
            (false,true,true), (true,true,true), (true,false,true), (true,true,false)
        ] {
            let ctx = crate::theme::test_context();
            let mut app = crate::app_tests::app();
            app.store.settings.theme.apply(&ctx);
            crate::motion::set_enabled(&ctx, animations);
            app.busy = busy;
            app.store.chats[0].messages.push(Message::new("assistant","Test response".into()));
            let mut delay = Duration::ZERO;
            for frame in 0..24 {
                let output = ctx.run(egui::RawInput {
                    focused,
                    screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1440.,900.))),
                    time: Some(frame as f64 / 30.), ..Default::default()
                }, |ctx| {
                    app.window_chrome(ctx);
                    app.panel_container(ctx, layout::PanelKind::Chats, App::sidebar_contents);
                    app.panel_container(ctx, layout::PanelKind::Inspector, App::inspector_contents);
                    app.header(ctx);
                    app.composer(ctx);
                    app.conversation(ctx);
                    if busy { crate::motion::schedule(ctx, 150); }
                });
                delay = output.viewport_output[&egui::ViewportId::ROOT].repaint_delay;
            }
            println!("busy={busy} focused={focused} animations={animations} delay={delay:?}");
            let minimum = if !busy { 500 } else if !focused { 200 } else if animations { 42 } else { 150 };
            assert!(delay >= Duration::from_millis(minimum), "{delay:?} {:?}",ctx.repaint_causes());
            if busy && focused && animations { assert!(delay < Duration::from_millis(60)); }
        }
    }

    #[test]
    fn density_round_trips_and_changes_spacing_without_changing_font_size() {
        use theme::Density::*;
        let ctx = theme::test_context();
        let mut settings: crate::model::Settings = serde_json::from_str("{}").unwrap();
        assert_eq!(settings.density, Normal);
        let font = settings.font_size;
        for (mode, gap) in [(Compact, 4.), (Comfortable, 12.), (Normal, 8.)] {
            settings.density = mode;
            settings = serde_json::from_value(serde_json::to_value(&settings).unwrap()).unwrap();
            assert_eq!(settings.density, mode);
            settings.density.apply(&ctx);
            assert_eq!(ctx.style().spacing.item_spacing.y, gap);
            assert_eq!(font, settings.font_size);
        }
    }

    #[test]
    fn interface_wheel_scale_handles_notches_high_resolution_and_limits() {
        assert!((interface_wheel_scale(0.85, 120) - 0.90).abs() < 0.0001);
        assert!((interface_wheel_scale(0.85, -240) - 0.75).abs() < 0.0001);
        let mut high_resolution = 0.85;
        for _ in 0..4 {
            high_resolution = interface_wheel_scale(high_resolution, 30);
        }
        assert!((high_resolution - 0.90f32).abs() < 0.0001);
        assert_eq!(interface_wheel_scale(1.50, 120), 1.50);
        assert_eq!(interface_wheel_scale(0.65, -120), 0.65);
        assert_eq!(interface_wheel_scale(1.0, i32::MAX), 1.50);
        assert_eq!(interface_wheel_scale(1.0, i32::MIN), 0.65);
    }
    #[test]
    fn sent_image_opens_on_click_and_escape_preserves_message() {
        let mut app = crate::app_tests::app();
        app.ready = false;
        let file = attachments::from_rgba(320, 200, vec![255; 320 * 200 * 4]).unwrap();
        let mut message = Message::new("user", "Картинка".into());
        message.attachments.push(file);
        app.store.chats[0].messages.push(message);
        let before = serde_json::to_value(&app.store.chats[0]).unwrap();
        let ctx = crate::theme::test_context();
        let mut time = 0.0;
        let mut frame = |app: &mut App, events: Vec<egui::Event>| {
            time += 0.1;
            ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(1200.0, 900.0),
                    )),
                    time: Some(time),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    app.conversation(ctx);
                    app.image_viewer.show(ctx);
                },
            )
        };
        frame(&mut app, vec![]);
        let shown = frame(&mut app, vec![]);
        let texture = app
            .attachment_textures
            .values()
            .find_map(|t| t.as_ref())
            .unwrap()
            .id();
        fn image_position(shape: &egui::Shape, texture: egui::TextureId) -> Option<egui::Pos2> {
            match shape {
                egui::Shape::Vec(shapes) => shapes.iter().find_map(|s| image_position(s, texture)),
                egui::Shape::Mesh(mesh) if mesh.texture_id == texture => {
                    Some(mesh.calc_bounds().center())
                }
                egui::Shape::Rect(rect) if rect.fill_texture_id() == texture => {
                    Some(rect.rect.center())
                }
                _ => None,
            }
        }
        let pos = shown
            .shapes
            .iter()
            .find_map(|s| image_position(&s.shape, texture))
            .expect("sent image preview");
        frame(
            &mut app,
            vec![
                egui::Event::PointerMoved(pos),
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                },
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
        );
        assert!(app.image_viewer.is_open());
        frame(
            &mut app,
            vec![egui::Event::Key {
                key: egui::Key::Escape,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
        );
        assert!(!app.image_viewer.is_open());
        assert_eq!(serde_json::to_value(&app.store.chats[0]).unwrap(), before);
    }
    #[test]
    fn long_history_skips_hidden_markdown_and_invalidates_changed_geometry() {
        let mut app = crate::app_tests::app();
        for n in 0..400 {
            app.store.chats[0].messages.push(Message::new(
                if n % 2 == 0 { "user" } else { "assistant" },
                format!(
                    "Message {n}\n\n**Markdown answer** with text and `inline code`.\n\n{}",
                    "A paragraph to exercise wrapping and layout. ".repeat(5)
                ),
            ));
        }
        let ctx = crate::theme::test_context();
        let mut time = 0.0;
        let mut frame = |app: &mut App, width: f32| {
            time += 0.1;
            let _ = ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(width, 700.0),
                    )),
                    time: Some(time),
                    ..Default::default()
                },
                |ctx| app.conversation(ctx),
            );
        };
        let id = egui::Id::new(("history-geometry", app.store.active));
        frame(&mut app, 1000.0);
        frame(&mut app, 1000.0);
        let warm = std::time::Instant::now();
        for _ in 0..20 {
            frame(&mut app, 1000.0);
        }
        let geometry = ctx
            .data(|d| d.get_temp::<crate::history_layout::HistoryLayout>(id))
            .unwrap();
        eprintln!(
            "400-message history: {} rendered, {} skipped; {:.2} ms/frame (20 warm frames)",
            geometry.rendered,
            geometry.skipped,
            warm.elapsed().as_secs_f64() * 1000.0 / 20.0
        );
        assert!(
            geometry.skipped > 380,
            "hidden messages should not be rebuilt"
        );
        assert!(geometry.rendered < 20);
        app.store.chats[0].messages[0].content = "Updated message with a different height".into();
        frame(&mut app, 1000.0);
        let changed = ctx
            .data(|d| d.get_temp::<crate::history_layout::HistoryLayout>(id))
            .unwrap();
        assert!(
            changed.height(0) < geometry.height(0),
            "changed hidden text must be measured again"
        );
        frame(&mut app, 800.0);
        let resized = ctx
            .data(|d| d.get_temp::<crate::history_layout::HistoryLayout>(id))
            .unwrap();
        assert_eq!(
            resized.skipped, 0,
            "width changes must invalidate cached heights"
        );
        app.find.open = true;
        app.find.query = "Markdown answer".into();
        frame(&mut app, 800.0);
        assert_eq!(
            app.find.count, 399,
            "search must still inspect hidden messages"
        );
    }
    #[test]
    fn autosave_cannot_overwrite_a_newer_explicit_save() {
        let mut app = crate::app_tests::app();
        let ctx = theme::test_context();
        app.persist();
        app.store.chats[0].draft = "snapshot".into();
        app.autosave(&ctx);
        assert!(app.autosave.is_some());
        app.store.chats[0].draft = "newer".into();
        app.persist();
        assert!(app.autosave.is_none());
        assert_eq!(Store::load(&app.data_file).unwrap().chats[0].draft, "newer");
    }

    #[test]
    fn autosave_waits_for_pointer_release_and_then_saves_settings() {
        let mut app = crate::app_tests::app();
        let ctx = crate::theme::test_context();
        app.store.settings.top_p = 0.77;
        app.dirty = true;
        app.last_save = Instant::now() - Duration::from_secs(2);
        for pressed in [true, false] {
            let _ = ctx.run(
                egui::RawInput {
                    events: vec![
                        egui::Event::PointerMoved(egui::pos2(100.0, 100.0)),
                        egui::Event::PointerButton {
                            pos: egui::pos2(100.0, 100.0),
                            button: egui::PointerButton::Primary,
                            pressed,
                            modifiers: egui::Modifiers::NONE,
                        },
                    ],
                    ..Default::default()
                },
                |ctx| app.poll(ctx),
            );
            assert_eq!(app.dirty, pressed);
        }
        let saved = Store::load(&app.data_file).unwrap();
        assert_eq!(saved.settings.top_p, 0.77);
    }
    #[test]
    fn narrow_inspector_metrics_wrap_inside_gutters_in_both_languages() {
        for language in [i18n::Language::Russian, i18n::Language::English] {
            language.activate();
            for width in [186.0, 240.0, 360.0] {
                let ctx = crate::theme::test_context();
                let mut app = crate::app_tests::app();
                language.activate();
                app.resources.ram_used = Some(13.0);
                app.resources.ram_total = Some(31.9);
                app.resources.vram_used = Some(1.2);
                app.resources.vram_total = Some(8.0);
                app.resources.commit_free = Some(21.9);
                app.stats.output_tokens = Some(8192);
                app.stats.prompt_tokens = Some(32768);
                app.stats.tokens_per_s = Some(123.4);
                let output = ctx.run(
                    egui::RawInput {
                        screen_rect: Some(egui::Rect::from_min_size(
                            egui::Pos2::ZERO,
                            egui::vec2(width + 40.0, 1200.0),
                        )),
                        ..Default::default()
                    },
                    |ctx| {
                        egui::CentralPanel::default()
                            .frame(egui::Frame::new().inner_margin(20))
                            .show(ctx, |ui| {
                                ui.spacing_mut().item_spacing.y = 4.0;
                                app.memory_panel(ui);
                                app.generation_statistics(ui);
                                row(
                                    ui,
                                    "Long label that must wrap inside the sidebar",
                                    "123456789 / 987654321 tokens",
                                );
                            });
                    },
                );
                fn check(shape: &egui::Shape, left: f32, right: f32) {
                    match shape {
                        egui::Shape::Vec(shapes) => {
                            for shape in shapes {
                                check(shape, left, right);
                            }
                        }
                        egui::Shape::Text(t) => {
                            let rect = t.galley.rect.translate(t.pos.to_vec2());
                            assert!(
                                rect.left() >= left - 0.5 && rect.right() <= right + 0.5,
                                "text escapes sidebar gutters: {:?}: {}",
                                rect,
                                t.galley.job.text
                            );
                        }
                        _ => {}
                    }
                }
                for shape in &output.shapes {
                    check(&shape.shape, 20.0, width + 20.0);
                }
            }
        }
        i18n::Language::Russian.activate();
    }
    #[test]
    fn emoji_category_keeps_popup_open_and_selection_inserts_into_composer() {
        let mut app = crate::app_tests::app();
        let ctx = crate::theme::test_context();
        let mut time = 0.0;
        let mut frame = |app: &mut App, click: Option<egui::Pos2>| {
            time += 0.1;
            let mut events = Vec::new();
            if let Some(pos) = click {
                events.push(egui::Event::PointerMoved(pos));
                for pressed in [true, false] {
                    events.push(egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: egui::Modifiers::NONE,
                    });
                }
            }
            ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(1200.0, 900.0),
                    )),
                    time: Some(time),
                    events,
                    ..Default::default()
                },
                |ctx| app.composer(ctx),
            )
        };
        fn position(shape: &egui::Shape, text: Option<&str>) -> Option<egui::Pos2> {
            match shape {
                egui::Shape::Vec(shapes) => shapes.iter().find_map(|s| position(s, text)),
                egui::Shape::Text(t) if text == Some(t.galley.job.text.as_str()) => {
                    Some(t.pos + t.galley.rect.center().to_vec2())
                }
                egui::Shape::Circle(c) if text.is_none() && c.radius == 8.0 => Some(c.center),
                _ => None,
            }
        }
        frame(&mut app, None);
        let output = frame(&mut app, None);
        let button = output
            .shapes
            .iter()
            .find_map(|s| position(&s.shape, None))
            .expect("emoji button");
        frame(&mut app, Some(button));
        let output = frame(&mut app, None);
        assert!(egui::Popup::is_any_open(&ctx));
        let category = output
            .shapes
            .iter()
            .find_map(|s| position(&s.shape, Some("Жесты")))
            .expect("gestures category");
        frame(&mut app, Some(category));
        let output = frame(&mut app, None);
        assert!(
            egui::Popup::is_any_open(&ctx),
            "switching categories must not close picker"
        );
        let symbol = output
            .shapes
            .iter()
            .find_map(|s| position(&s.shape, Some("👍")))
            .expect("gesture emoji");
        frame(&mut app, Some(symbol));
        assert_eq!(app.store.chats[0].draft, "👍");
        assert!(!egui::Popup::is_any_open(&ctx));
    }
    #[test]
    fn newly_selected_model_shows_load_while_previous_model_stays_active() {
        i18n::Language::Russian.activate();
        let mut app = crate::app_tests::app();
        let old = app.active_model.as_ref().unwrap().key.clone();
        let mut other = ModelChoice::strata();
        other.key = "lms:pending".into();
        other.label = "Pending model".into();
        app.models.push(other.clone());
        app.select_model(other.key.clone());
        let ctx = crate::theme::test_context();
        let output = ctx.run(Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| app.model_power(ui, ctx));
        });
        assert!(output.shapes.iter().any(
            |s| matches!(&s.shape,egui::Shape::Text(t) if t.galley.job.text=="Загрузить модель")
        ));
        assert_eq!(app.active_model.as_ref().unwrap().key, old);
        assert!(!app.connecting);
    }
    #[test]
    fn reply_footer_shows_real_phase_and_rate_without_fake_processing_speed() {
        i18n::Language::Russian.activate();
        let mut app = crate::app_tests::app();
        let ctx = crate::theme::test_context();
        app.store.chats[0]
            .messages
            .push(Message::new("assistant", String::new()));
        app.start_reply_tracking();
        app.stats.tokens_per_s = Some(24.5);
        let draw = |app: &App| {
            let output = ctx.run(Default::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| app.reply_status(ui));
            });
            output
                .shapes
                .into_iter()
                .filter_map(|s| {
                    if let egui::Shape::Text(t) = s.shape {
                        Some(t.galley.job.text.clone())
                    } else {
                        None
                    }
                })
                .collect::<Vec<_>>()
        };
        let texts = draw(&app);
        assert!(texts.iter().any(|t| t == "Обрабатывает запрос"));
        assert!(texts.iter().any(|t| t == "— t/s"));
        app.tx.send(Event::Chunk("Текст".into())).unwrap();
        app.poll(&ctx);
        let texts = draw(&app);
        assert!(texts.iter().any(|t| t == "Генерирует ответ"));
        assert!(texts.iter().any(|t| t == "24.5 t/s"));
        i18n::Language::English.activate();
        assert!(draw(&app).iter().any(|t| t == "Generating response"));
        app.request_stop();
        assert!(draw(&app).iter().any(|t| t == "Stopping response…"));
        app.tx.send(Event::Done(true)).unwrap();
        app.poll(&ctx);
        assert!(draw(&app).iter().any(|t| t == "Stopped"));
        i18n::Language::Russian.activate();
    }
    #[test]
    fn empty_chat_shows_model_load_timer_and_repaints_once_a_second() {
        let mut app = crate::app_tests::app();
        let ctx = crate::theme::test_context();
        app.connecting = true;
        app.connect_started = Some(Instant::now() - std::time::Duration::from_secs(75));
        let input = || egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1200.0, 900.0))),
            ..Default::default()
        };
        // egui repaints right after the very first frame; judge the second.
        let _ = ctx.run(input(), |ctx| app.conversation(ctx));
        let output = ctx.run(input(), |ctx| app.conversation(ctx));
        let texts: Vec<String> = output
            .shapes
            .into_iter()
            .filter_map(|e| match e.shape {
                egui::Shape::Text(t) => Some(t.galley.job.text.clone()),
                _ => None,
            })
            .collect();
        assert!(texts.iter().any(|t| t == "1:15"), "{texts:?}");
        assert!(texts.iter().any(|t| t == tr("Loading into memory")));
        let repaint = output.viewport_output.values().next().unwrap().repaint_delay;
        assert!(repaint >= std::time::Duration::from_millis(900), "{repaint:?}");
        // Once loaded, the usual empty state returns.
        app.connecting = false;
        let output = ctx.run(Default::default(), |ctx| app.conversation(ctx));
        assert!(!output.shapes.iter().any(|e| matches!(&e.shape, egui::Shape::Text(t) if t.galley.job.text == "1:15")));
    }
    #[test]
    fn english_interface_preserves_chat_data_and_language_survives_reload() {
        let mut app = crate::app_tests::app();
        let ctx = crate::theme::test_context();
        app.store.chats[0].draft = "Русский вопрос 😊".into();
        app.store.chats[0]
            .messages
            .push(Message::new("user", "Мой текст".into()));
        app.store.settings.system_prompt = "Отвечай по-русски".into();
        let original = serde_json::to_value(&app.store.chats).unwrap();
        app.store.settings.language = i18n::Language::English;
        app.store.settings.language.activate();
        app.settings_open = true;
        let output = ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1200.0, 700.0),
                )),
                ..Default::default()
            },
            |ctx| {
                app.composer(ctx);
                egui::CentralPanel::default().show(ctx, |ui| app.inspector_contents(ui, ctx));
            },
        );
        let mut texts = vec![];
        for entry in output.shapes {
            if let egui::Shape::Text(t) = entry.shape {
                texts.push(t.galley.job.text.clone());
            }
        }
        assert!(texts.iter().any(|t| t == "Settings"));
        assert!(texts.iter().any(|t| t == "Interface language"));
        assert!(texts.iter().any(|t| t == "Send"));
        assert_eq!(serde_json::to_value(&app.store.chats).unwrap(), original);
        app.persist();
        let saved = Store::load(&app.data_file).unwrap();
        assert_eq!(saved.settings.language, i18n::Language::English);
        assert_eq!(saved.settings.system_prompt, "Отвечай по-русски");
        i18n::Language::Russian.activate();
    }
    #[test]
    fn composer_actions_have_matching_sizes_and_text_paste_still_works() {
        let ctx = crate::theme::test_context();
        let _ = ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(900.0, 700.0),
                )),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    ui.horizontal(|ui| {
                        let attach =
                            composer_button(ui, ComposerIcon::Attach, Some("Файлы"), true, false)
                                .rect;
                        let send =
                            composer_button(ui, ComposerIcon::Send, Some("Отправить"), false, true)
                                .rect;
                        let stop = composer_button(
                            ui,
                            ComposerIcon::Stop,
                            Some("Остановить"),
                            true,
                            false,
                        )
                        .rect;
                        assert_eq!(attach.height(), 38.0);
                        assert_eq!(send.height(), attach.height());
                        assert_eq!(send.size(), stop.size());
                        assert!(attach.right() < send.left());
                    });
                    let a = composer_button(ui, ComposerIcon::Attach, None, true, false).rect;
                    let b = composer_button(ui, ComposerIcon::Send, None, true, true).rect;
                    assert_eq!(a.size(), b.size());
                });
            },
        );
        let mut app = crate::app_tests::app();
        app.ready = false;
        app.focus_input = true;
        let input = || egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(900.0, 700.0),
            )),
            ..Default::default()
        };
        let _ = ctx.run(input(), |ctx| app.composer(ctx));
        let mut raw = input();
        raw.events
            .push(egui::Event::Paste("Вставленный текст".into()));
        let _ = ctx.run(raw, |ctx| app.composer(ctx));
        assert_eq!(app.store.chats[0].draft, "Вставленный текст");
        assert!(app.store.chats[0].draft_attachments.is_empty());
    }
    #[test]
    fn image_attachment_preview_can_be_removed_without_deleting_source_or_draft() {
        let mut app = crate::app_tests::app();
        app.ready = false;
        let path = std::env::temp_dir().join(format!("lcl-preview-test-{}.png", model::now()));
        image::RgbImage::from_pixel(320, 240, image::Rgb([40u8, 80, 120]))
            .save(&path)
            .unwrap();
        let file = attachments::load(&app.root, &path).unwrap();
        app.store.chats[0].draft = "Вопрос к картинке".into();
        app.store.chats[0].draft_attachments.push(file);
        let ctx = crate::theme::test_context();
        let mut time = 0.0;
        let mut frame = |app: &mut App, events: Vec<egui::Event>| {
            time += 0.1;
            ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(1200.0, 900.0),
                    )),
                    time: Some(time),
                    events,
                    ..Default::default()
                },
                |ctx| app.composer(ctx),
            )
        };
        frame(&mut app, vec![]);
        let shown = frame(&mut app, vec![]);
        assert_eq!(app.attachment_textures.len(), 1);
        assert!(app.attachment_textures.values().all(Option::is_some));
        fn remove_position(shape: &egui::Shape) -> Option<egui::Pos2> {
            match shape {
                egui::Shape::Text(t) if t.galley.job.text == "×" => {
                    Some(t.pos + t.galley.rect.center().to_vec2())
                }
                egui::Shape::Vec(v) => v.iter().find_map(remove_position),
                _ => None,
            }
        }
        let position = shown
            .shapes
            .iter()
            .find_map(|s| remove_position(&s.shape))
            .expect("attachment remove button");
        frame(
            &mut app,
            vec![
                egui::Event::PointerMoved(position),
                egui::Event::PointerButton {
                    pos: position,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                },
                egui::Event::PointerButton {
                    pos: position,
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
        );
        assert!(app.store.chats[0].draft_attachments.is_empty());
        assert_eq!(app.store.chats[0].draft, "Вопрос к картинке");
        assert!(path.exists());
    }
    #[test]
    fn find_counts_formatted_code_and_user_text_and_jumps_to_last_match() {
        let mut app = crate::app_tests::app();
        app.store.chats[0]
            .messages
            .push(Message::new("user", "ПрИвЕт".into()));
        let content = format!(
            "# Заголовок\n\n**привет** и `ПРИВЕТ`.\n\n```text\nПривет\n```\n\n{}\n\nФинальный привет",
            "Длинный абзац для проверки прокрутки.\n\n".repeat(70)
        );
        app.store.chats[0]
            .messages
            .push(Message::new("assistant", content));
        app.find.open = true;
        app.find.query = "привет".into();
        let ctx = crate::theme::test_context();
        let mut time = 0.0;
        let mut frame = |app: &mut App| {
            time += 0.1;
            ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(850.0, 650.0),
                    )),
                    time: Some(time),
                    ..Default::default()
                },
                |ctx| app.conversation(ctx),
            )
        };
        for _ in 0..3 {
            frame(&mut app);
        }
        assert_eq!(
            app.find.count, 5,
            "search should include all visible Markdown text and code, not just the viewport"
        );
        app.find.step(true);
        assert_eq!(app.find.selected, 4);
        frame(&mut app);
        let jumped = frame(&mut app);
        fn has_final(shape: &egui::Shape) -> bool {
            match shape {
                egui::Shape::Text(t) => t.galley.job.text.contains("Финальный"),
                egui::Shape::Vec(v) => v.iter().any(has_final),
                _ => false,
            }
        }
        assert!(
            jumped.shapes.iter().any(|s| has_final(&s.shape)),
            "the final match must be rendered in view after navigation"
        );
        app.find.query = "нет совпадений".into();
        app.find.changed();
        frame(&mut app);
        assert_eq!(app.find.count, 0);
    }
    #[test]
    fn latest_button_returns_to_bottom_and_resumes_following_new_text() {
        i18n::Language::Russian.activate();
        fn button_in(shapes: &[egui::epaint::ClippedShape]) -> Option<egui::Pos2> {
            fn find(shape: &egui::Shape) -> Option<egui::Pos2> {
                match shape {
                    egui::Shape::Text(t)
                        if t.galley.job.text.contains("К последнему сообщению") =>
                    {
                        Some(t.pos + t.galley.rect.center().to_vec2())
                    }
                    egui::Shape::Vec(items) => items.iter().find_map(find),
                    _ => None,
                }
            }
            shapes.iter().find_map(|s| find(&s.shape))
        }
        let mut app = crate::app_tests::app();
        for n in 0..35 {
            app.store.chats[0].messages.push(Message::new(
                "assistant",
                format!("Сообщение {n}\n{}", "Строка ответа.\n".repeat(4)),
            ));
        }
        let ctx = crate::theme::test_context();
        let mut tick = 0.0;
        let mut frame = |app: &mut App, events: Vec<egui::Event>| {
            tick += 0.1;
            ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(850.0, 650.0),
                    )),
                    time: Some(tick),
                    events,
                    ..Default::default()
                },
                |ctx| app.conversation(ctx),
            )
        };
        frame(&mut app, vec![]);
        let initial = frame(&mut app, vec![]);
        assert!(button_in(&initial.shapes).is_none());
        frame(
            &mut app,
            vec![
                egui::Event::PointerMoved(egui::pos2(400.0, 300.0)),
                egui::Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Point,
                    delta: egui::vec2(0.0, 500.0),
                    modifiers: egui::Modifiers::NONE,
                },
            ],
        );
        let scrolled = frame(&mut app, vec![]);
        let position = button_in(&scrolled.shapes).expect("button must appear after scrolling up");
        frame(
            &mut app,
            vec![
                egui::Event::PointerMoved(position),
                egui::Event::PointerButton {
                    pos: position,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                },
                egui::Event::PointerButton {
                    pos: position,
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
        );
        frame(&mut app, vec![]);
        let bottom = frame(&mut app, vec![]);
        assert!(
            button_in(&bottom.shapes).is_none(),
            "button should disappear at bottom"
        );
        app.store.chats[0]
            .messages
            .last_mut()
            .unwrap()
            .content
            .push_str(&"\n\nНовый абзац\n\n".repeat(25));
        frame(&mut app, vec![]);
        let streaming = frame(&mut app, vec![]);
        assert!(
            button_in(&streaming.shapes).is_none(),
            "new text should stay in view after jump"
        );
    }
    #[test]
    fn hiding_a_panel_fades_out_and_keeps_width() {
        let mut app = crate::app_tests::app();
        app.store.layout.chats.width = 300.0;
        let ctx = crate::theme::test_context();
        let mut widths = vec![];
        // Frames 0..6: panel visible and settled.
        for frame in 0..7 {
            let _ = ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(1200.0, 850.0),
                    )),
                    time: Some(frame as f64 / 60.0),
                    ..Default::default()
                },
                |ctx| {
                    app.panel_container(ctx, layout::PanelKind::Chats, App::sidebar_contents);
                    egui::CentralPanel::default().show(ctx, |ui| {
                        ui.label("Chat");
                    });
                },
            );
        }
        // Hide it: the panel must still draw for a few frames while it fades.
        app.store.layout.chats.visible = false;
        let mut drawn_while_hiding = false;
        for frame in 7..13 {
            let _ = ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(1200.0, 850.0),
                    )),
                    time: Some(frame as f64 / 60.0),
                    ..Default::default()
                },
                |ctx| {
                    app.panel_container(ctx, layout::PanelKind::Chats, App::sidebar_contents);
                    egui::CentralPanel::default().show(ctx, |ui| {
                        ui.label("Chat");
                    });
                },
            );
            if app.store.layout.chats.width > 1.0 {
                drawn_while_hiding = true;
            }
            widths.push(app.store.layout.chats.width);
        }
        assert!(
            drawn_while_hiding,
            "panel vanished instantly without a fade: {widths:?}"
        );
        // Show it again: the width returns to the stored value.
        app.store.layout.chats.visible = true;
        for frame in 13..25 {
            let _ = ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(1200.0, 850.0),
                    )),
                    time: Some(frame as f64 / 60.0),
                    ..Default::default()
                },
                |ctx| {
                    app.panel_container(ctx, layout::PanelKind::Chats, App::sidebar_contents);
                    egui::CentralPanel::default().show(ctx, |ui| {
                        ui.label("Chat");
                    });
                },
            );
        }
        assert!(
            (app.store.layout.chats.width - 300.0).abs() < 2.0,
            "width did not settle back: {}",
            app.store.layout.chats.width
        );
    }
    #[test]
    fn docked_panels_do_not_expand_without_a_resize_gesture() {
        let mut app = crate::app_tests::app();
        let ctx = crate::theme::test_context();
        let mut widths = vec![];
        for frame in 0..10 {
            let _ = ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(1200.0, 850.0),
                    )),
                    time: Some(frame as f64 / 60.0),
                    ..Default::default()
                },
                |ctx| {
                    app.panel_container(ctx, layout::PanelKind::Chats, App::sidebar_contents);
                    app.panel_container(ctx, layout::PanelKind::Inspector, App::inspector_contents);
                    egui::CentralPanel::default().show(ctx, |ui| {
                        ui.label("Chat");
                    });
                },
            );
            widths.push((
                app.store.layout.chats.width,
                app.store.layout.inspector.width,
            ));
        }
        assert!(
            (widths[3].0 - widths[9].0).abs() < 2.0 && (widths[3].1 - widths[9].1).abs() < 2.0,
            "panels grew without interaction: {widths:?}"
        );
    }
    #[test]
    fn floating_panel_geometry_stays_stable_across_frames() {
        let mut app = crate::app_tests::app();
        app.store.layout.inspector.dock = layout::Dock::Floating;
        app.store.layout.chats.visible = false;
        let ctx = crate::theme::test_context();
        let mut sizes = vec![];
        for frame in 0..8 {
            let _ = ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(1200.0, 850.0),
                    )),
                    time: Some(frame as f64 / 60.0),
                    ..Default::default()
                },
                |ctx| {
                    app.panel_container(ctx, layout::PanelKind::Inspector, App::inspector_contents);
                    egui::CentralPanel::default().show(ctx, |ui| {
                        ui.label("Chat");
                    });
                },
            );
            sizes.push(app.store.layout.inspector.floating_size);
        }
        let a = sizes[3];
        let b = sizes[7];
        assert!(
            (a[0] - b[0]).abs() < 2.0 && (a[1] - b[1]).abs() < 2.0,
            "floating panel grew each frame: {sizes:?}"
        );
        assert!(b[1] < 900.0, "floating panel exceeds viewport: {b:?}");
    }
    #[test]
    fn resizing_and_reset_do_not_change_chat_data() {
        let mut app = crate::app_tests::app();
        app.store.chats[0].draft = "Черновик".into();
        let id = app.store.active;
        app.store.layout.chats.width = 300.0;
        app.move_panel(layout::PanelKind::Chats, layout::Dock::Right, None);
        app.reset_layout();
        assert_eq!(app.store.layout, layout::Layout::default());
        assert_eq!(app.store.active, id);
        assert_eq!(app.store.chats[0].draft, "Черновик");
    }
}

#[cfg(test)]
mod header_tests {
    use super::*;
    #[test]
    fn context_meter_shortens_numbers_and_warns_by_colour() {
        assert_eq!(compact_tokens(697), "697");
        assert_eq!(compact_tokens(2697), "2.7K");
        assert_eq!(compact_tokens(32768), "32.8K");
        assert_eq!(compact_tokens(262_144), "262K");
        let colors = theme::Theme::Strata.palette();
        let danger = Color32::RED;
        assert_eq!(usage_color(0.1, &colors, danger), colors.green);
        assert_eq!(usage_color(0.75, &colors, danger), colors.accent);
        assert_eq!(usage_color(0.95, &colors, danger), danger);
        assert_eq!(words(1), "1 word");
        assert_eq!(words(23), "23 words");
        assert_eq!(words(11), "11 words");
        assert_eq!(words(105), "105 words");
        assert_eq!(clock_duration(7), "0:07");
        assert_eq!(clock_duration(125), "2:05");
        assert_eq!(clock_duration(3725), "1:02:05");
        // VRAM is judged by what is left free, not by percent.
        assert_eq!(vram_color(6.0, 8.0, &colors, danger), colors.green);
        assert_eq!(vram_color(7.3, 8.0, &colors, danger), colors.accent);
        assert_eq!(vram_color(7.7, 8.0, &colors, danger), danger);
        assert_eq!(vram_color(20.0, 24.0, &colors, danger), colors.green);
    }
}
#[cfg(test)]
mod gauge_fit_tests {
    use super::*;
    #[test]
    fn gauges_narrow_before_any_is_dropped() {
        assert_eq!(gauge_fit(500.0), Some((3, GAUGE_WIDTH)));
        // A little short: all three stay, narrower.
        let (n, w) = gauge_fit(SPEED_WIDTH + 3.0 * (80.0 + GAUGE_GAP)).unwrap();
        assert_eq!(n, 3);
        assert!((w - 80.0).abs() < 0.01);
        // Less room: one goes, the rest widen back.
        let (n, w) = gauge_fit(SPEED_WIDTH + 3.0 * (GAUGE_MIN + GAUGE_GAP) - 1.0).unwrap();
        assert_eq!(n, 2);
        assert!(w > GAUGE_MIN);
        assert_eq!(gauge_fit(SPEED_WIDTH + 10.0), Some((0, GAUGE_WIDTH)));
        assert_eq!(gauge_fit(40.0), None);
    }
}
#[cfg(test)]
mod baseline_probe {
    use super::*;
    /// The bottom of "x" in inline code and of "х" in the Russian text
    /// around it land on the same pixel row, at several text sizes.
    #[test]
    fn inline_code_sits_on_the_text_baseline() {
        if !std::path::Path::new("C:/Windows/Fonts/CascadiaMono.ttf").exists() {
            return;
        }
        for size in [14.0f32, 16.0, 20.0, 24.0] {
        let ctx = egui::Context::default();
        ctx.set_fonts(crate::font_definitions());
        let mut cache = CommonMarkCache::default();
        let mut text = vec![];
        let mut code = vec![];
        for _ in 0..2 {
            text.clear();
            code.clear();
            let out = ctx.run(egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(800.0, 400.0))), ..Default::default() }, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    ui.style_mut().text_styles.insert(egui::TextStyle::Body, egui::FontId::proportional(size));
                    ui.style_mut().text_styles.insert(egui::TextStyle::Monospace, egui::FontId::monospace((size * crate::INLINE_CODE).max(12.0)));
                    CommonMarkViewer::new().show(ui, &mut cache, "хх `xx` хх");
                });
            });
            for clipped in &out.shapes {
                if let egui::Shape::Text(t) = &clipped.shape {
                    for row in &t.galley.rows {
                        for g in &row.glyphs {
                            if g.chr == 'x' || g.chr == 'х' {
                                let bottom = t.pos.y + row.pos.y + g.pos.y + g.uv_rect.offset.y + g.uv_rect.size.y;
                                if g.chr == 'x' { code.push(bottom) } else { text.push(bottom) }
                            }
                        }
                    }
                }
            }
        }
        assert!(!text.is_empty() && !code.is_empty());
        let gap = code[0] - text[0];
        assert!(gap.abs() <= 1.0, "size {size}: code baseline is {gap} px off the text");
        }
    }
}

#[cfg(test)]
mod sidebar_tests {
    use super::*;

    fn chat(project: &str, title: &str, updated: u64, pinned: bool) -> crate::model::Chat {
        let mut c = crate::model::Chat::new();
        c.agent.project = project.into();
        c.title = title.into();
        c.updated = updated;
        c.pinned = pinned;
        c
    }

    #[test]
    fn chats_are_grouped_by_project_newest_group_first() {
        let chats = vec![
            chat("D:/a", "A1", 100, false),
            chat("D:/b", "B1", 150, false),
            chat("D:/a", "A2", 200, false),
            chat("", "None", 50, false),
            chat("D:/a", "A pinned", 10, true),
        ];
        let groups = crate::ui::sidebar::chat_groups(&chats, "");
        let shape: Vec<(&str, Vec<&str>)> = groups.iter().map(|(p, list)| (p.as_str(), list.iter().map(|c| c.title.as_str()).collect())).collect();
        assert_eq!(shape, vec![("D:/a", vec!["A pinned", "A2", "A1"]), ("D:/b", vec!["B1"]), ("", vec!["None"])]);
        let found = crate::ui::sidebar::chat_groups(&chats, "B1");
        assert_eq!(found.len(), 1, "groups without a match are hidden");
    }

    /// The chat panel follows its size: a floating one does not spread over
    /// the window, a docked one narrows when its stored width does.
    #[test]
    fn chat_panel_neither_spreads_when_floating_nor_refuses_to_narrow() {
        let run = |app: &mut App, ctx: &egui::Context, frames: usize| {
            for frame in 0..frames {
                let _ = ctx.run(
                    egui::RawInput {
                        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1400.0, 850.0))),
                        time: Some(frame as f64 / 60.0),
                        ..Default::default()
                    },
                    |ctx| {
                        app.panel_container(ctx, layout::PanelKind::Chats, App::sidebar_contents);
                        egui::CentralPanel::default().show(ctx, |ui| {
                            ui.label("Chat");
                        });
                    },
                );
            }
        };
        let mut app = crate::app_tests::app();
        for n in 0..8u64 {
            app.store.insert_chat(chat(["D:/a", ""][(n % 2) as usize], &format!("A long chat title number {n} that gets cut"), n, false));
        }
        app.store.layout.chats.dock = layout::Dock::Floating;
        app.store.layout.chats.floating_size = [260.0, 600.0];
        let ctx = crate::theme::test_context();
        run(&mut app, &ctx, 30);
        let floating = app.store.layout.chats.floating_size[0];
        assert!(floating < 300.0, "the floating chat panel spread to {floating}");

        let mut app = crate::app_tests::app();
        for n in 0..8u64 {
            app.store.insert_chat(chat(["D:/a", ""][(n % 2) as usize], &format!("A long chat title number {n} that gets cut"), n, false));
        }
        app.store.layout.chats.dock = layout::Dock::Left;
        app.store.layout.chats.width = 400.0;
        let ctx = crate::theme::test_context();
        run(&mut app, &ctx, 5);
        let edge = app.store.layout.chats.width;
        // Drag the panel's edge 150 px to the left, as a user narrows it.
        let mut time = 1.0;
        let mut drag = |app: &mut App, events: Vec<egui::Event>| {
            time += 1.0 / 60.0;
            let _ = ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1400.0, 850.0))),
                    time: Some(time),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    app.panel_container(ctx, layout::PanelKind::Chats, App::sidebar_contents);
                    egui::CentralPanel::default().show(ctx, |ui| {
                        ui.label("Chat");
                    });
                },
            );
        };
        let at = |x: f32| egui::pos2(x, 500.0);
        let press = |x: f32, pressed: bool| egui::Event::PointerButton { pos: at(x), button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE };
        drag(&mut app, vec![egui::Event::PointerMoved(at(edge))]);
        drag(&mut app, vec![press(edge, true)]);
        for step in 1..=15 {
            drag(&mut app, vec![egui::Event::PointerMoved(at(edge - step as f32 * 10.0))]);
        }
        drag(&mut app, vec![press(edge - 150.0, false)]);
        for _ in 0..3 {
            drag(&mut app, vec![]);
        }
        let docked = app.store.layout.chats.width;
        assert!(docked < edge - 100.0, "the docked chat panel kept {docked} (from {edge})");
    }

    /// Every row's "⋯" button lines up, however long the list.
    #[test]
    fn chat_menu_buttons_line_up_down_the_list() {
        let mut app = crate::app_tests::app();
        for n in 0..30u64 {
            let project = ["D:/a", "D:/b", ""][(n % 3) as usize];
            app.store.insert_chat(chat(project, &format!("A rather long chat title number {n} that gets cut"), n, false));
        }
        let ctx = crate::theme::test_context();
        ctx.enable_accesskit();
        let mut xs = vec![];
        for frame in 0..3 {
            let out = ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1200.0, 700.0))),
                    time: Some(frame as f64 / 60.0),
                    ..Default::default()
                },
                |ctx| {
                    app.panel_container(ctx, layout::PanelKind::Chats, App::sidebar_contents);
                    egui::CentralPanel::default().show(ctx, |ui| {
                        ui.label("Chat");
                    });
                },
            );
            xs = out
                .platform_output
                .accesskit_update
                .map(|update| {
                    update
                        .nodes
                        .iter()
                        .filter(|(_, node)| node.label().is_some_and(|l| l.contains('⋯')))
                        .filter_map(|(_, node)| node.bounds().map(|b| (b.y0, b.x1.round())))
                        .collect::<Vec<_>>()
                })
                .unwrap_or_default();
            // The topmost "⋯" is the panel's own menu, not a chat row's.
            xs.sort_by(|a: &(f64, f64), b| a.0.total_cmp(&b.0));
            if !xs.is_empty() {
                xs.remove(0);
            }
        }
        let xs: Vec<f64> = xs.into_iter().map(|(_, x)| x).collect();
        assert!(xs.len() >= 6, "menu buttons found: {xs:?}");
        let (min, max) = xs.iter().fold((f64::MAX, f64::MIN), |(a, b), &x| (a.min(x), b.max(x)));
        assert!(max - min < 1.0, "the menu buttons drift: {xs:?}");
    }

    /// Grouped rows sit inside a header; they must not push the docked
    /// chat panel wider frame after frame.
    #[test]
    fn grouped_chat_list_keeps_the_panel_width() {
        let mut app = crate::app_tests::app();
        app.store.chats[0].agent.project = "D:/projects/alpha".into();
        app.store.insert_chat(chat("D:/projects/beta", "A chat with a rather long title that gets truncated", 5, false));
        app.store.insert_chat(chat("", "Loose chat", 3, false));
        let ctx = crate::theme::test_context();
        let mut widths = vec![];
        for frame in 0..12 {
            let _ = ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1200.0, 850.0))),
                    time: Some(frame as f64 / 60.0),
                    ..Default::default()
                },
                |ctx| {
                    app.panel_container(ctx, layout::PanelKind::Chats, App::sidebar_contents);
                    egui::CentralPanel::default().show(ctx, |ui| {
                        ui.label("Chat");
                    });
                },
            );
            widths.push(app.store.layout.chats.width);
        }
        assert!((widths[3] - widths[11]).abs() < 2.0, "the chat panel grew: {widths:?}");
    }
}

#[cfg(test)]
mod subagent_switch_tests {
    use super::*;
    #[test]
    fn the_sub_agent_switch_sits_under_the_composer_and_is_saved_with_the_chat() {
        let mut app = crate::app_tests::app();
        let i = app.index();
        app.store.chats[i].agent.enabled = true;
        let ctx = crate::theme::test_context();
        let mut time = 0.0;
        let mut frame_of = |app: &mut App, click: Option<egui::Pos2>, label: &str| -> Option<egui::Pos2> {
            time += 0.1;
            let mut events = vec![];
            if let Some(pos) = click {
                events.push(egui::Event::PointerMoved(pos));
                for pressed in [true, false] {
                    events.push(egui::Event::PointerButton { pos, pressed, button: egui::PointerButton::Primary, modifiers: egui::Modifiers::NONE });
                }
            }
            let output = ctx.run(
                egui::RawInput { events, time: Some(time), screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1000.0, 800.0))), ..Default::default() },
                |ctx| app.composer(ctx),
            );
            output.shapes.iter().find_map(|s| match &s.shape {
                egui::Shape::Text(t) if t.galley.job.text == label => Some(t.pos + t.galley.rect.center().to_vec2()),
                _ => None,
            })
        };
        let mut frame = |app: &mut App, click: Option<egui::Pos2>| frame_of(app, click, tr("Sub-agents"));
        frame(&mut app, None);
        let at = frame(&mut app, None).expect("the switch is shown in agent mode");
        frame(&mut app, Some(at));
        assert!(app.store.chats[i].agent.subagents);
        let saved = crate::model::Store::load(&app.data_file).unwrap();
        assert!(saved.chats.iter().any(|c| c.id == app.store.chats[i].id && c.agent.subagents), "saved at once");
        // With sub-agents on, Shared / Isolated sit next to the switch.
        use crate::subagent::ContextStrategy;
        drop(frame);
        assert_eq!(app.store.chats[i].agent.subagent_context, ContextStrategy::Isolated, "Isolated by default");
        frame_of(&mut app, None, "Shared");
        let shared = frame_of(&mut app, None, "Shared").expect("the context switch is shown");
        frame_of(&mut app, Some(shared), "Shared");
        assert_eq!(app.store.chats[i].agent.subagent_context, ContextStrategy::Shared);
        let saved = crate::model::Store::load(&app.data_file).unwrap();
        assert!(saved.chats.iter().any(|c| c.id == app.store.chats[i].id && c.agent.subagent_context == ContextStrategy::Shared), "saved at once");
        let mut frame = |app: &mut App, click: Option<egui::Pos2>| frame_of(app, click, tr("Sub-agents"));
        let at = frame(&mut app, None).unwrap();
        frame(&mut app, Some(at));
        assert!(!app.store.chats[i].agent.subagents, "a second click turns it off");
        // Read-only: shown, but it cannot be switched on.
        app.store.chats[i].agent.read_only = true;
        frame(&mut app, None);
        let at = frame(&mut app, None).expect("still shown");
        frame(&mut app, Some(at));
        assert!(!app.store.chats[i].agent.subagents);
        // Chat mode: no switch at all.
        app.store.chats[i].agent.enabled = false;
        frame(&mut app, None);
        assert!(frame(&mut app, None).is_none());
    }
}
#[cfg(test)]
mod subagent_chat_tests {
    use super::*;
    use crate::agent_tools::{Action, State};
    use crate::model::{ReplyBlock::*, SubAgent, SubAgentEvent, SubStatus};

    /// What a two-step orchestrated answer sends: orchestrator lines, then
    /// per worker its start, its own thinking, text and tools, and its end.
    fn orchestrated(app: &mut App) {
        let id = app.request_id;
        let tool = |n: u64| Event::AgentAction(id, Action {
            id: n, state: State::Done, tool: "read_file".into(), project: String::new(),
            arguments: serde_json::json!({"path":format!("{n}.rs")}),
            result: String::new(), before: None, after: None, image: None,
        });
        let start = |step: usize, goal: &str| Event::SubAgent(id, SubAgentEvent::Start(SubAgent {
            step, steps: 2, attempt: 1, goal: goal.into(), brief: format!("YOUR STEP ({step} of 2): {goal}"),
            max_turns: 10, ..Default::default()
        }));
        let end = |status, summary: &str| Event::SubAgent(id, SubAgentEvent::End { status, summary: summary.into() });
        for event in [
            Event::Reasoning("План: 2 шага\n".into()),
            start(1, "add A"), Event::SubAgent(id, SubAgentEvent::Turn(1)),
            Event::Reasoning("worker one thinks".into()), tool(1), Event::Chunk("worker one text".into()),
            Event::SubAgent(id, SubAgentEvent::Turn(2)), end(SubStatus::Done, "A added"),
            Event::Reasoning("✓ Шаг 1/2\n".into()),
            start(2, "use A"), tool(2), end(SubStatus::Failed, "no luck"),
            Event::Chunk("Отчёт".into()),
        ] { app.tx.send(event).unwrap(); }
    }

    #[test]
    fn a_workers_thinking_text_and_tools_go_to_its_own_sub_chat() {
        let mut app = crate::app_tests::app();
        let ctx = theme::test_context();
        app.store.chats[0].messages.push(Message::new("assistant", String::new()));
        app.start_reply_tracking();
        orchestrated(&mut app);
        app.poll(&ctx);
        app.persist();
        let mut store = crate::storage::load(&app.data_file).unwrap();
        let m = store.chats[0].messages.last_mut().unwrap();
        assert_eq!(m.content, "Отчёт", "a worker's text stays out of the answer");
        assert!(!m.reasoning.contains("worker one"), "and so does its thinking");
        assert_eq!(m.agent_actions.len(), 2, "its actions stay in the answer for undo and the changes panel");
        let expected = vec![Thinking(0..m.reasoning.find('✓').unwrap()),
            crate::model::ReplyBlock::SubAgent { index: 0, actions: 0..1 }, Thinking(m.reasoning.find('✓').unwrap()..m.reasoning.len()),
            crate::model::ReplyBlock::SubAgent { index: 1, actions: 1..2 }, Text(0..m.content.len())];
        assert_eq!(m.reply_blocks().as_ref(), expected.as_slice());
        let first = &m.subagents[0];
        assert_eq!((first.status, first.turn, first.summary.as_str()), (SubStatus::Done, 2, "A added"));
        assert_eq!(first.content, "worker one text");
        assert_eq!(first.blocks, [Thinking(0..17), Tools(0..1), Text(0..15)]);
        assert_eq!(m.subagents[1].status, SubStatus::Failed);
        assert_eq!(m.subagents[1].blocks, [Tools(1..2)]);
        // Kept with the answer's version.
        m.regenerate("retry".into());
        assert!(m.subagents.is_empty());
        m.select_version(0);
        assert_eq!(m.subagents.len(), 2);
    }

    #[test]
    fn tokens_go_to_the_open_worker_or_to_the_orchestrator() {
        let mut m = Message::new("assistant", String::new());
        let usage = |worker, prompt, cached, output| SubAgentEvent::Usage { worker, prompt: Some(prompt), cached: Some(cached), output: Some(output) };
        m.subagent_event(usage(false, 3000, 0, 200));
        m.subagent_event(SubAgentEvent::Start(SubAgent { step: 1, steps: 2, ..Default::default() }));
        m.subagent_event(usage(true, 6000, 4000, 300));
        m.subagent_event(usage(true, 8100, 6000, 150));
        m.subagent_event(SubAgentEvent::End { status: SubStatus::Done, summary: "ok".into() });
        m.subagent_event(usage(false, 3500, 3000, 100));
        let sub = m.subagents[0].tokens;
        assert_eq!((sub.requests, sub.context, sub.input, sub.cached, sub.output), (2, 8100, 14100, 10000, 450));
        assert_eq!((m.orchestrator.requests, m.orchestrator.context, m.orchestrator.output), (2, 3500, 300), "outside a worker: the orchestrator's");
        m.save_version();
        m.regenerate("x".into());
        assert!(m.orchestrator.is_empty());
        m.select_version(0);
        assert_eq!(m.orchestrator.requests, 2, "kept with its version");
    }

    #[test]
    fn a_stopped_answer_does_not_leave_a_worker_running() {
        let mut m = Message::new("assistant", String::new());
        m.subagent_event(SubAgentEvent::Start(SubAgent { step: 1, steps: 1, ..Default::default() }));
        m.append_text("half");
        m.close_subagents(SubStatus::Stopped);
        assert_eq!(m.subagents[0].status, SubStatus::Stopped);
        m.append_text("after");
        assert_eq!((m.content.as_str(), m.subagents[0].content.as_str()), ("after", "half"));
    }

    #[test]
    fn the_card_opens_the_sub_chat_and_back_returns_to_the_answer() {
        let mut app = crate::app_tests::app();
        let ctx = theme::test_context();
        app.store.chats[0].messages.push(Message::new("user", "Add A and use it".into()));
        app.store.chats[0].messages.push(Message::new("assistant", String::new()));
        app.start_reply_tracking();
        orchestrated(&mut app);
        app.poll(&ctx);
        app.busy = false;
        let mut time = 0.0;
        let mut frame = |app: &mut App, click: Option<egui::Pos2>| -> Vec<(String, egui::Pos2)> {
            time += 0.1;
            let mut events = vec![];
            if let Some(pos) = click {
                events.push(egui::Event::PointerMoved(pos));
                for pressed in [true, false] {
                    events.push(egui::Event::PointerButton { pos, pressed, button: egui::PointerButton::Primary, modifiers: egui::Modifiers::NONE });
                }
            }
            let output = ctx.run(
                egui::RawInput { events, time: Some(time), screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1100.0, 900.0))), ..Default::default() },
                |ctx| app.conversation(ctx),
            );
            if let Some(t) = output.shapes.iter().find_map(|s| match &s.shape {
                egui::Shape::Text(t) if t.galley.job.text.starts_with("YOUR STEP") => Some(t.clone()),
                _ => None,
            }) {
                assert_eq!(t.galley.job.halign, egui::Align::LEFT, "the brief reads from the left, like a chat message");
            }
            output.shapes.iter().filter_map(|s| match &s.shape {
                egui::Shape::Text(t) => Some((t.galley.job.text.clone(), t.pos + t.galley.rect.center().to_vec2())),
                _ => None,
            }).collect()
        };
        let at = |texts: &[(String, egui::Pos2)], text: &str| texts.iter().find(|(t, _)| t == text).map(|(_, p)| *p);
        frame(&mut app, None);
        let texts = frame(&mut app, None);
        assert!(texts.iter().any(|(t, _)| t == "add A") && texts.iter().any(|(t, _)| t == "use A"), "a card per worker");
        assert!(!texts.iter().any(|(t, _)| t.contains("worker one text")), "the worker's text is in its chat, not the answer");
        let open = texts.iter().filter(|(t, _)| t == tr("Open chat ›")).map(|(_, p)| *p).next().expect("an open button");
        frame(&mut app, Some(open));
        assert_eq!(app.subagent_view, Some((app.store.chats[0].id, 1, 0)));
        frame(&mut app, None);
        let texts = frame(&mut app, None);
        assert!(texts.iter().any(|(t, _)| t == "YOUR STEP (1 of 2): add A"), "the step brief as the first message");
        assert!(texts.iter().any(|(t, _)| t.contains("worker one text")));
        assert!(texts.iter().any(|(t, _)| t == "A added"), "its report");
        assert!(!texts.iter().any(|(t, _)| t == "Отчёт"), "the answer is not shown under it");
        let back = at(&texts, tr("← Back to chat")).expect("a way back");
        frame(&mut app, Some(back));
        assert_eq!(app.subagent_view, None);
        let texts = frame(&mut app, None);
        assert!(texts.iter().any(|(t, _)| t == "Отчёт"));
    }
}
