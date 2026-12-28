use super::*;

fn parse(text: &str) -> SceneEdit {
    let lines = split_lines(text);
    let start = lines
        .iter()
        .position(|l| {
            let t = l.text[quote_prefix(&l.text).len()..].trim();
            t.strip_prefix("[!")
                .and_then(|r| r.split_once(']'))
                .is_some_and(|(k, _)| scene_kind(k).is_some())
        })
        .unwrap();
    let quoted = lines[start].text.trim_start().starts_with('>');
    let mut end = start + 1;
    while end < lines.len() {
        let t = lines[end].text.trim();
        if quoted {
            if !t.starts_with('>') {
                break;
            }
        } else if t.starts_with("[!/") {
            break;
        }
        end += 1;
    }
    SceneEdit::new(text, start, end).unwrap()
}

#[test]
fn crawl_edits_preserve_unknown_content_quotes_and_mixed_endings() {
    let text = "# Before\r\n>[!opening]- Siege\r\n>preface: Far away\r\n>![[old.png|300]]\n>custom: keep\r\n>end: ![[end.png]]\r\n>First paragraph.\r\n><!-- private\r\n>music: hidden.mp3\r\n>-->\r\n>Second paragraph.\r\n>[!/opening]\r\nAfter";
    let mut s = parse(text);
    assert_eq!(s.render(), text);
    assert_eq!(s.get("logo").as_deref(), Some("old.png"));
    assert_eq!(s.get("music"), None);
    assert_eq!(
        s.narrative(),
        "First paragraph.\r\nSecond paragraph.".replace('\r', "")
    );
    s.set_title("New siege");
    s.set_media("logo", Some("new.png"));
    s.set_media("music", Some("Audio/Music/Crawl/theme.mp3"));
    s.set_preface(None);
    s.set_narrative("Changed paragraph.\nSecond paragraph.");
    let expected = "# Before\r\n>[!opening]- New siege\r\n>preface: none\r\n>![[new.png|300]]\n>custom: keep\r\n>end: ![[end.png]]\r\n>Changed paragraph.\r\n><!-- private\r\n>music: hidden.mp3\r\n>-->\r\n>Second paragraph.\r\n>[!/opening]\r\nAfter";
    // Inserted fields use the opening line's ending and the existing quote prefix.
    let actual = s.render();
    assert!(
        actual.contains(">music: Audio/Music/Crawl/theme.mp3\r\n"),
        "{actual:?}"
    );
    assert_eq!(
        actual.replace(">music: Audio/Music/Crawl/theme.mp3\r\n", ""),
        expected
    );
}

#[test]
fn legend_edits_aliases_and_retains_legacy_images() {
    let text = "[!chronicle] Tale\nstyle: fog\n![[legacy.png]]\n\nOld **story**.\n// keep this\nLast line.\n[!/chronicle]\n";
    let mut s = parse(text);
    s.set_look("embers");
    s.set_media("end", Some("Castle.png"));
    s.set_narrative("New **story**.\nLast line.\nAdded line.");
    let out = s.render();
    assert!(out.contains("style: embers\n"));
    assert!(out.contains("![[legacy.png]]\n"));
    assert!(out.contains("// keep this\n"));
    assert!(out.contains("end: ![[Castle.png]]\n"));
    assert_eq!(s.narrative(), "New **story**.\nLast line.\nAdded line.");
    assert!(out.starts_with("[!chronicle] Tale\n"));
    assert!(out.ends_with("[!/chronicle]\n"));
}

#[test]
fn gallery_reorders_and_removes_only_slides() {
    let text = "[!slides]\r\nauto: 5\r\n![[A.png|200]]\r\nCaption stays.\r\n![[B.png]] ![[C.png]]\r\ncustom: x\r\n[!/slides]\r\n";
    let mut s = parse(text);
    s.move_slide(0, 1);
    assert_eq!(s.slides(), ["B.png", "A.png", "C.png"]);
    s.move_slide(2, -1);
    assert_eq!(s.slides(), ["B.png", "C.png", "A.png"]);
    s.remove_slide(0);
    s.add_slide("D.png");
    s.add_slide("D.png");
    s.set_interval(None);
    s.set_flag("loop", false);
    s.set_flag("showTitle", true);
    assert_eq!(s.slides(), ["C.png", "A.png", "D.png"]);
    assert_eq!(s.interval(), None);
    assert!(!s.flag("loop"));
    assert!(s.flag("showTitle"));
    let out = s.render();
    assert!(out.contains("Caption stays.\r\n"));
    assert!(out.contains("custom: x\r\n"));
    assert!(out.contains("![[A.png|200]]"));
    assert!(!out.replace("\r\n", "").contains('\n'));

    let mut mixed = parse("[!gallery]\n![First](A.png)\n![[B.png]]\n[!/gallery]");
    assert_eq!(mixed.slides(), ["B.png", "A.png"]);
    mixed.move_slide(1, -1);
    assert_eq!(mixed.slides(), ["A.png", "B.png"]);
    let scene = &crate::scenes::extract_scenes(&mixed.render())[0];
    assert_eq!(crate::scenes::scene_images(scene), ["A.png", "B.png"]);
}

#[test]
fn video_phone_and_hyperspace_edit_explicit_and_implicit_fields() {
    let mut video = parse("[!clip] Vision\n![[one.mp4]]\nExtra notes.\n[!/clip]");
    video.set_media("video", Some("Handouts/two.webm"));
    video.set_flag("mute", true);
    assert_eq!(video.get("video").as_deref(), Some("Handouts/two.webm"));
    assert!(video.flag("mute"));
    video.set_media("video", None);
    assert_eq!(video.get("video"), None);
    assert!(video.render().contains("Extra notes."));

    let mut phone = parse("> [!call] Incoming\n> [[Mara]]\n> ![[ring.mp3]]\n> Keep me.");
    assert_eq!(phone.get("npc").as_deref(), Some("Mara"));
    phone.set_media("npc", Some("Alden"));
    phone.set_media("ring", None);
    assert_eq!(phone.get("npc").as_deref(), Some("Alden"));
    assert_eq!(phone.get("ring"), None);
    phone.set_media("npc", None);
    assert_eq!(phone.get("npc"), None);
    assert!(phone.render().ends_with("> Keep me."));

    let mut jump =
        parse("[!jump] Kestrel\n![[ship.png]]\n![[planet.png]]\nwhoosh: a.wav\n[!/jump]");
    jump.set_media("ship", None);
    assert_eq!(jump.get("ship"), None);
    assert_eq!(jump.get("planet").as_deref(), Some("planet.png"));
    jump.set_media("planet", Some("other.png"));
    jump.set_media("enter", Some("Audio/Sfx/b.wav"));
    jump.set_media("loop", Some("Audio/Sfx/c.wav"));
    jump.set_media("exit", Some("Audio/Sfx/d.wav"));
    assert_eq!(jump.get("planet").as_deref(), Some("other.png"));
    assert_eq!(jump.get("enter").as_deref(), Some("Audio/Sfx/b.wav"));
    assert!(jump.render().contains("whoosh: ![[Audio/Sfx/b.wav]]"));
    jump.set_media("loop", None);
    assert_eq!(jump.get("loop"), None);
}

#[test]
fn empty_unterminated_scenes_keep_missing_final_newline() {
    let mut s = parse("> [!gallery]");
    s.add_slide("A.png");
    assert_eq!(s.render(), "> [!gallery]\n> ![[A.png]]");
    s.remove_slide(0);
    assert_eq!(s.render(), "> [!gallery]");

    let mut crawl = parse("[!crawl]\r\n[!/crawl]\r\n");
    crawl.set_narrative("New story.\r\nSecond line.");
    assert_eq!(
        crawl.render(),
        "[!crawl]\r\nNew story.\r\nSecond line.\r\n[!/crawl]\r\n"
    );
}
