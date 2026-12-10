use super::keys::{parse, Chord, Key, Modifier, Named};
use super::picture::{fit, fitted, jpeg, Picture};
use super::*;
use serde_json::json;

const SHOT: Shot = Shot { width: 1280, height: 800, screen_width: 2560, screen_height: 1600 };

#[test]
fn a_point_is_a_share_of_the_screen_and_needs_a_picture_first() {
    assert!(share(None, 1, 1).is_err(), "a click with nothing seen yet must not guess");
    let (x, y) = share(Some(SHOT), 639, 399).unwrap();
    assert!((x - 0.5).abs() < 0.001 && (y - 0.5).abs() < 0.001, "{x} {y}");
    assert!(share(Some(SHOT), 1280, 10).is_err());
    assert!(share(Some(SHOT), -1, 10).is_err());
}

#[test]
fn each_action_is_read_from_its_job() {
    let click = read_act("click", &json!({ "x": 0, "y": 0, "button": "right", "double": true }), Some(SHOT)).unwrap();
    assert!(matches!(click, Act::Click { button: Button::Right, double: true, .. }), "{click:?}");
    assert!(read_act("click", &json!({ "x": 0, "y": 0, "button": "thumb" }), Some(SHOT)).is_err());
    assert_eq!(read_act("type", &json!({ "text": "hi" }), None).unwrap(), Act::Type("hi".into()));
    assert!(read_act("type", &json!({ "text": "x".repeat(MAX_TYPE_CHARS + 1) }), None).is_err());
    let scroll = read_act("scroll", &json!({ "x": 5, "y": 5, "down": 500 }), Some(SHOT)).unwrap();
    assert!(matches!(scroll, Act::Scroll { down: MAX_SCROLL_NOTCHES, .. }), "{scroll:?}");
    assert!(read_act("drag", &json!({}), Some(SHOT)).is_err());
}

#[test]
fn keys_are_read_as_the_agent_names_them_on_its_own_computer() {
    assert_eq!(parse("ctrl+s").unwrap(), vec![Chord { mods: vec![Modifier::Ctrl], key: Key::Char('s') }]);
    assert_eq!(parse("Return").unwrap(), vec![Chord { mods: vec![], key: Key::Named(Named::Enter) }]);
    assert_eq!(parse("ctrl+shift+T F5").unwrap().len(), 2);
    assert_eq!(parse("alt+F4").unwrap()[0].key, Key::Named(Named::F(4)));
    assert_eq!(parse("cmd+c").unwrap()[0].mods, vec![Modifier::Super]);
    assert!(parse("hyper+x").is_err());
    assert!(parse("ctrl+nonsense").is_err());
    assert!(parse("   ").is_err());
}

#[test]
fn a_big_screen_is_sent_small_in_its_own_shape() {
    assert_eq!(fitted(2560, 1600), (1280, 800));
    assert_eq!(fitted(1920, 1080), (1280, 720));
    assert_eq!(fitted(2880, 1920), (1200, 800));
    assert_eq!(fitted(800, 600), (800, 600), "a small screen is sent as it is");
}

#[test]
fn shrinking_averages_what_each_pixel_covers() {
    let (w, h) = (2560u32, 1600u32);
    let rgb = (0..h).flat_map(|_| (0..w).flat_map(|x| if x < w / 2 { [0, 0, 0] } else { [255, 255, 255] })).collect();
    let small = fit(&Picture { width: w, height: h, rgb });
    assert_eq!((small.width, small.height), (1280, 800));
    assert_eq!(&small.rgb[..3], &[0, 0, 0]);
    assert_eq!(&small.rgb[small.rgb.len() - 3..], &[255, 255, 255]);
    let out = jpeg(&small).unwrap();
    assert_eq!(&out[..2], &[0xFF, 0xD8], "a JPEG");
    assert!(out.len() <= magnus_local_proto::MAX_IMAGE_BYTES);
}

#[test]
fn pictures_are_read_from_png_and_from_windows_pixels() {
    let mut png_bytes = vec![];
    {
        let mut enc = png::Encoder::new(&mut png_bytes, 2, 1);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        let mut w = enc.write_header().unwrap();
        w.write_image_data(&[1, 2, 3, 255, 4, 5, 6, 255]).unwrap();
    }
    assert_eq!(Picture::from_png(&png_bytes).unwrap(), Picture { width: 2, height: 1, rgb: vec![1, 2, 3, 4, 5, 6] });
    assert!(Picture::from_png(b"not a png").is_err());
    assert_eq!(Picture::from_bgra(1, 1, &[3, 2, 1, 0]).rgb, vec![1, 2, 3]);
}

#[test]
fn the_agents_own_input_is_not_the_person_using_the_computer() {
    *OWN_INPUT.lock().unwrap() = None;
    assert!(!last_input_was_ours(Duration::from_secs(5)));
    acted();
    assert!(last_input_was_ours(Duration::ZERO), "the input just sent was the agent's");
    *OWN_INPUT.lock().unwrap() = Some(Instant::now() - Duration::from_secs(20));
    assert!(!last_input_was_ours(Duration::from_secs(2)), "the person moved after the agent's last input");
}

#[cfg(target_os = "linux")]
#[test]
fn xdotool_is_told_screen_pixels_and_ydotool_only_what_it_can_do() {
    let click = Act::Click { at: (0.5, 0.25), button: Button::Left, double: true };
    assert_eq!(linux::xdotool(&click, (2560, 1600)).unwrap(), vec![vec!["mousemove", "1280", "400", "click", "--repeat", "2", "1"]]);
    let keys = Act::Keys(parse("ctrl+s Return").unwrap());
    assert_eq!(linux::xdotool(&keys, (1, 1)).unwrap(), vec![vec!["key", "--", "ctrl+s", "Return"]]);
    let typed = Act::Type("-rf; echo".into());
    assert_eq!(linux::xdotool(&typed, (1, 1)).unwrap()[0].last().map(String::as_str), Some("-rf; echo"), "text is one argument after --");
    assert!(linux::ydotool(&keys, (1, 1)).is_err());
    assert_eq!(linux::ydotool(&click, (100, 100)).unwrap()[0], vec!["mousemove", "--absolute", "-x", "50", "-y", "25"]);
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
#[test]
fn run_bounded_kills_hung_subprocess_on_timeout() {
    let mut cmd = std::process::Command::new("sleep");
    cmd.arg("10");
    let err = run_bounded(&mut cmd, Duration::from_millis(100)).unwrap_err();
    assert_eq!(err.kind(), std::io::ErrorKind::TimedOut);
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
#[test]
fn run_bounded_drains_large_stdout_and_stderr_without_deadlocking() {
    let mut cmd = std::process::Command::new("sh");
    cmd.args(["-c", "head -c 262144 /dev/zero | tr '\\0' 'a'; head -c 262144 /dev/zero | tr '\\0' 'b' >&2"]);
    let out = run_bounded(&mut cmd, Duration::from_secs(5)).unwrap();
    assert!(out.status.success(), "{:?}", out.status);
    assert_eq!(out.stdout.len(), 262_144);
    assert_eq!(out.stderr.len(), 262_144);
}
