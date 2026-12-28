use super::*;

fn throw(faces: Vec<(u32, i32)>) -> DiceThrow {
    DiceThrow {
        expr: "test".into(),
        total: faces.iter().map(|(_, v)| *v).sum(),
        detail: String::new(),
        faces,
        started_at: 1_700_000_000_000,
        look_preset: None,
        dropped: Vec::new(),
        mode: None,
        source: String::new(),
    }
}

fn spec(sides: u32, value: i32) -> Spec {
    plan(&[(sides, value)], &[]).remove(0)
}

#[test]
fn every_polyhedron_has_the_expected_closed_geometry() {
    for (sides, vertices, edges) in [
        (4, 4, 6),
        (6, 8, 12),
        (8, 6, 12),
        (10, 12, 20),
        (12, 20, 30),
        (20, 12, 30),
    ] {
        let mesh = Mesh::new(&spec(sides, 1));
        assert_eq!(mesh.faces.len(), sides as usize, "d{sides}");
        let mut unique: Vec<V> = Vec::new();
        let mut edge_counts: Vec<((V, V), usize)> = Vec::new();
        for face in &mesh.faces {
            assert!(face.normal.dot(face.center) > 0.0);
            assert!((face.normal.len() - 1.0).abs() < 1e-4);
            for i in 0..face.vertices.len() {
                let a = face.vertices[i];
                let b = face.vertices[(i + 1) % face.vertices.len()];
                if !unique.iter().any(|p| p.dist(a) < 0.001) {
                    unique.push(a);
                }
                if let Some((_, count)) = edge_counts.iter_mut().find(|((c, d), _)| {
                    (a.dist(*c) < 0.001 && b.dist(*d) < 0.001)
                        || (a.dist(*d) < 0.001 && b.dist(*c) < 0.001)
                }) {
                    *count += 1;
                } else {
                    edge_counts.push(((a, b), 1));
                }
            }
        }
        assert_eq!(unique.len(), vertices, "d{sides} vertices");
        assert_eq!(edge_counts.len(), edges, "d{sides} edges");
        assert!(edge_counts.iter().all(|(_, count)| *count == 2));
        assert!(!mesh.triangles.is_empty());
        for t in &mesh.triangles {
            assert!(
                t.normal.dot(average(&t.p)) > 0.0,
                "d{sides} outward triangle"
            );
        }
        assert_eq!(
            mesh.decals.len(),
            if sides == 4 { 12 } else { sides as usize }
        );
    }
}

#[test]
fn every_result_tumbles_and_lands_on_the_correct_face() {
    for sides in [4, 6, 8, 10, 12, 20] {
        for value in 1..=sides {
            let s = spec(sides, value as i32);
            let mesh = Arc::new(Mesh::new(&s));
            let mut rng = Rng(value as u64 * 31 + sides as u64);
            let die = Die::new(s.clone(), mesh.clone(), 0, landing_grid(1)[0], &mut rng);
            let early = die.sample(0.1);
            let middle = die.sample(0.3);
            let end = die.sample(1.0);
            assert!(early.position.dist(middle.position) > 0.1);
            assert!(
                early.rotation.rot(X).dist(middle.rotation.rot(X)) > 0.01
                    || early.rotation.rot(Y).dist(middle.rotation.rot(Y)) > 0.01
            );
            let result = &mesh.faces[mesh.result];
            assert_eq!(result.label, value.to_string());
            if sides == 4 {
                assert!(end.rotation.rot(result.normal).dot(-Y) > 0.999);
                let top = mesh.decals.iter().filter(|d| d.label == s.label).count();
                assert_eq!(top, 3);
                for d in mesh.decals.iter().filter(|d| d.label == s.label) {
                    assert!(end.rotation.rot(d.center).y > 0.0);
                }
            } else {
                assert!(
                    end.rotation.rot(result.normal).dot(landing_target()) > 0.999,
                    "d{sides} result {value}"
                );
                let decal = mesh.decals.iter().find(|d| d.face == mesh.result).unwrap();
                assert!(end.rotation.rot(decal.up).y > 0.0);
                assert!(end.rotation.rot(decal.right).x > 0.9);
            }
            let near = die.sample(0.9999);
            assert!(near.position.dist(end.position) < 0.001);
            assert!(near.rotation.rot(X).dist(end.rotation.rot(X)) < 0.001);
            assert!(near.rotation.rot(Y).dist(end.rotation.rot(Y)) < 0.001);
            assert_eq!(end.position, die.end);
        }
    }
}

#[test]
fn percentile_rolls_use_tens_and_ones_dice() {
    for (value, tens, ones) in [
        (1, "00", "1"),
        (9, "00", "9"),
        (10, "10", "0"),
        (47, "40", "7"),
        (99, "90", "9"),
        (100, "00", "0"),
        (-47, "40", "7"),
    ] {
        let dice = plan(&[(100, value)], &[]);
        assert_eq!(dice.len(), 2);
        assert_eq!(dice[0].label, tens);
        assert_eq!(dice[1].label, ones);
        assert_eq!(dice[0].set, FaceSet::Tens);
        assert_eq!(dice[1].set, FaceSet::Ones);
        for d in dice {
            let mesh = Mesh::new(&d);
            assert_eq!(mesh.faces.len(), 10);
            assert_eq!(mesh.faces[mesh.result].label, d.label);
        }
    }
    assert_eq!(plan(&vec![(100, 50); 10], &[]).len(), 12);
    assert!(plan(&[], &[]).is_empty());
    let unusual = spec(7, 7);
    let mesh = Mesh::new(&unusual);
    assert_eq!(mesh.faces[mesh.result].label, "7");
}

#[test]
fn advantage_discards_only_the_unused_die() {
    let faces = [(20, 20), (20, 3)];
    assert_eq!(
        dropped_faces(&faces, "[20, 3] (advantage: keep 20)"),
        vec![1]
    );
    assert_eq!(
        dropped_faces(&faces, "[20, 3] (disadvantage: keep 3)"),
        vec![0]
    );
    assert!(dropped_faces(&[(20, 8), (20, 8)], "[8, 8] (advantage: keep 8)").is_empty());
    assert!(dropped_faces(&faces, "[20, 3]").is_empty());
    let dice = plan(&faces, &[0]);
    assert!(dice[0].dropped);
    assert_eq!(dice[0].flair(), Flair::None);
    assert_eq!(spec(20, 20).flair(), Flair::Crit);
    assert_eq!(spec(20, 1).flair(), Flair::Fail);
}

#[test]
fn saved_electron_dice_preferences_and_old_throws_are_supported() {
    let dir = std::env::temp_dir().join(format!(
        "tableside-dice-prefs-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("settings.json"),
        r#"{"diceLookPreset":"sapphire","showDiceToPlayers":true}"#,
    )
    .unwrap();
    let prefs = tableside_core::settings::app_settings(&dir);
    let ctx = egui::Context::default();
    sync_preference(&ctx, &prefs);
    let index = ctx.data(|d| d.get_temp::<usize>(preference_id())).unwrap();
    assert_eq!(presets()[index].id, "sapphire");
    tableside_core::settings::save_setting(&dir, "diceLookPreset", serde_json::json!("bronze"))
        .unwrap();
    let prefs = tableside_core::settings::app_settings(&dir);
    assert_eq!(prefs["diceLookPreset"], "bronze");
    assert_eq!(prefs["showDiceToPlayers"], true);
    std::fs::remove_dir_all(&dir).unwrap();

    let ids: Vec<&str> = presets().iter().map(|p| p.id.as_str()).collect();
    assert_eq!(
        ids,
        [
            "ivory", "obsidian", "ruby", "frost", "steel", "jade", "bone", "amber", "emerald",
            "bronze", "sapphire", "arcane"
        ]
    );
    assert_eq!(preset_index(None), 0);
    assert_eq!(preset_index(Some("unknown")), 0);

    let old: DiceThrow = serde_json::from_value(serde_json::json!({
        "expr": "1d6", "total": 4, "detail": "[4]", "faces": [[6, 4]], "startedAt": 1
    }))
    .unwrap();
    assert!(old.dropped.is_empty());
    assert!(old.look_preset.is_none());
}

#[test]
fn rendered_dice_have_transparent_backgrounds_and_distinct_materials() {
    let t = throw(vec![
        (4, 3),
        (6, 6),
        (8, 5),
        (10, 9),
        (100, 42),
        (12, 11),
        (20, 20),
    ]);
    let mut scene = Scene::new(&t, 0);
    let ivory = scene.frame(THROW_MS, 960, 540);
    assert_eq!(ivory.len(), 8);
    for sprite in &ivory {
        let sprite = sprite.as_ref().expect("each landed die is visible");
        assert!(sprite.x + sprite.width <= 960);
        assert!(sprite.y + sprite.height <= 540);
        assert_eq!(sprite.pixels[0].a(), 0);
        let opaque = sprite.pixels.iter().filter(|p| p.a() > 200).count();
        assert!(opaque > 500, "rendered area: {opaque}");
        assert!(opaque < sprite.pixels.len());
    }
    scene.set_preset(preset_index(Some("obsidian")));
    let obsidian = scene.frame(THROW_MS, 960, 540);
    let brightness = |s: &Sprite| -> f32 {
        let visible: Vec<_> = s.pixels.iter().filter(|p| p.a() == 255).collect();
        visible.iter().map(|p| p.r() as f32).sum::<f32>() / visible.len().max(1) as f32
    };
    assert!(
        brightness(ivory[1].as_ref().unwrap()) > brightness(obsidian[1].as_ref().unwrap()) + 40.0
    );
    for d in &scene.dice {
        for g in &scene.prepared[scene
            .dice
            .iter()
            .position(|other| std::ptr::eq(other, d))
            .unwrap()]
        .glyphs
        {
            assert!(g.pixels.iter().filter(|p| p[0] > 0.5).count() > 30);
        }
    }
}

#[test]
fn tv_overlay_reuses_settled_frames_and_releases_finished_throws() {
    let ctx = egui::Context::default();
    let t = throw(vec![(20, 20), (100, 100)]);
    let run = |elapsed: Option<i64>| {
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(640.0, 360.0))),
            ..Default::default()
        };
        let mut output = ctx.run_ui(input, |ui| match elapsed {
            Some(ms) => draw(ui, &t, t.started_at + ms),
            None => clear(ui.ctx()),
        });
        output.textures_delta.clear();
        output
    };
    let output = run(Some(200));
    assert!(!output.shapes.is_empty());
    let scene = ctx
        .data(|d| d.get_temp::<Arc<Mutex<Scene>>>(cache_id(&ctx)))
        .unwrap();
    assert_eq!(scene.lock().dice.len(), 3);
    run(Some(2000));
    let texture = scene.lock().textures[0].as_ref().unwrap().0.id();
    run(Some(3000));
    assert_eq!(scene.lock().textures[0].as_ref().unwrap().0.id(), texture);
    assert_eq!(scene.lock().rendered, Some((THROW_MS, 640, 360)));
    run(None);
    assert!(ctx
        .data(|d| d.get_temp::<Arc<Mutex<Scene>>>(cache_id(&ctx)))
        .is_none());
}

fn composite(scene: &mut Scene, elapsed: i64, width: usize, height: usize) -> image::RgbaImage {
    let sprites = scene.frame(elapsed, width, height);
    let mut img =
        image::RgbaImage::from_pixel(width as u32, height as u32, image::Rgba([38, 48, 52, 255]));
    let camera = scene.camera.unwrap();
    let shadow = shadow_image();
    // Render shadows by intersecting each pixel ray with the shadow plane.
    for (i, die) in scene.dice.iter().enumerate() {
        let center = shadow_center(die, &scene.poses[i]);
        let radius = shadow_radius(die);
        for y in 0..height {
            for x in 0..width {
                let ray = camera.forward
                    + camera.right * ((x as f32 + 0.5 - width as f32 / 2.0) / camera.focal)
                    - camera.up * ((y as f32 + 0.5 - height as f32 / 2.0) / camera.focal);
                if ray.y.abs() < 1e-6 {
                    continue;
                }
                let t = (center.y - camera.position.y) / ray.y;
                if t <= 0.0 {
                    continue;
                }
                let p = camera.position + ray * t;
                let u = (p.x - center.x) / radius;
                let w = (p.z - center.z) / radius;
                if u.abs() < 1.0 && w.abs() < 1.0 {
                    let sx = (((u + 1.0) * 0.5 * 128.0) as usize).min(127);
                    let sy = (((w + 1.0) * 0.5 * 128.0) as usize).min(127);
                    let opacity = if die.spec.dropped { 0.35 } else { 0.85 };
                    let a = shadow[(sx, sy)].a() as f32 / 255.0 * opacity;
                    let dst = img.get_pixel_mut(x as u32, y as u32);
                    for c in 0..3 {
                        dst[c] = (dst[c] as f32 * (1.0 - a)) as u8;
                    }
                }
            }
        }
    }
    for &i in &scene.order {
        if let Some(s) = &sprites[i] {
            for y in 0..s.height {
                for x in 0..s.width {
                    let src = s.pixels[y * s.width + x];
                    let dst = img.get_pixel_mut((s.x + x) as u32, (s.y + y) as u32);
                    let inv = 1.0 - src.a() as f32 / 255.0;
                    for (c, value) in [src.r(), src.g(), src.b()].into_iter().enumerate() {
                        dst[c] = (value as f32 + dst[c] as f32 * inv).round().min(255.0) as u8;
                    }
                }
            }
        }
    }
    img
}

/// Manual visual check: TABLESIDE_DICE_PREVIEW=/tmp/dice cargo test ... -- --ignored
#[test]
#[ignore]
fn export_dice_previews() {
    let dir = std::path::PathBuf::from(
        std::env::var("TABLESIDE_DICE_PREVIEW").unwrap_or_else(|_| "/tmp/dice-preview".into()),
    );
    std::fs::create_dir_all(&dir).unwrap();
    let faces = vec![
        (4, 3),
        (6, 6),
        (8, 5),
        (10, 9),
        (100, 42),
        (12, 11),
        (20, 17),
    ];
    let mut scene = Scene::new(&throw(faces), 0);
    for (name, elapsed) in [("flight", 250), ("bounce", 1050), ("landed", 1600)] {
        let start = std::time::Instant::now();
        let _ = scene.frame(elapsed, 1280, 720);
        println!("{name}: {:?}", start.elapsed());
        composite(&mut scene, elapsed, 1280, 720)
            .save(dir.join(format!("rust-{name}.png")))
            .unwrap();
    }
    let mut sheet = image::RgbaImage::new(1280, 1440);
    for (i, preset) in presets().iter().enumerate() {
        let mut t = throw(vec![(4, 4), (6, 2), (8, 7), (10, 3), (12, 12), (20, 20)]);
        t.dropped = vec![1];
        let mut scene = Scene::new(&t, i);
        let img = composite(&mut scene, 1600, 1280, 720);
        let crop = image::imageops::crop_imm(&img, 80, 180, 960, 360).to_image();
        let small = image::imageops::resize(&crop, 640, 240, image::imageops::FilterType::Triangle);
        image::imageops::replace(
            &mut sheet,
            &small,
            (i % 2) as i64 * 640,
            (i / 2) as i64 * 240,
        );
        println!("preset row {}: {}", i, preset.id);
    }
    sheet.save(dir.join("rust-presets.png")).unwrap();

    let mut crit = Scene::new(&throw(vec![(20, 20)]), 0);
    composite(&mut crit, 1200, 1280, 720)
        .save(dir.join("rust-crit.png"))
        .unwrap();
    let mut fail = Scene::new(&throw(vec![(20, 1)]), 0);
    composite(&mut fail, 1600, 1280, 720)
        .save(dir.join("rust-fail.png"))
        .unwrap();
}
