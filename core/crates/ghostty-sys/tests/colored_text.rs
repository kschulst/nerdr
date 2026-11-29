use ghostty_sys::*;
use std::ptr;

fn cell_text_and_style(term: GhosttyTerminal, x: u16) -> (String, GhosttyStyle) {
    let point = GhosttyPoint {
        tag: GHOSTTY_POINT_TAG_ACTIVE,
        value: GhosttyPointValue {
            coordinate: GhosttyPointCoordinate { x, y: 0 },
        },
    };
    let mut r = GhosttyGridRef::default();
    let mut style = GhosttyStyle::default();
    let mut cps = [0u32; 8];
    let mut n = 0usize;
    unsafe {
        assert_eq!(
            ghostty_terminal_grid_ref(term, point, &mut r),
            GHOSTTY_SUCCESS
        );
        assert_eq!(ghostty_grid_ref_style(&r, &mut style), GHOSTTY_SUCCESS);
        assert_eq!(
            ghostty_grid_ref_graphemes(&r, cps.as_mut_ptr(), 8, &mut n),
            GHOSTTY_SUCCESS
        );
    }
    let text = cps[..n].iter().filter_map(|c| char::from_u32(*c)).collect();
    (text, style)
}

#[test]
fn reads_back_red_text() {
    let mut term: GhosttyTerminal = ptr::null_mut();
    let input = b"\x1b[31mhei\x1b[0m";
    unsafe {
        assert_eq!(
            ghostty_terminal_new(ptr::null(), &mut term, 80, 24),
            GHOSTTY_SUCCESS
        );
        ghostty_terminal_vt_write(term, input.as_ptr(), input.len());
    }

    let mut text = String::new();
    for x in 0..3 {
        let (t, style) = cell_text_and_style(term, x);
        text += &t;
        assert_eq!(style.fg_color.tag, GHOSTTY_STYLE_COLOR_PALETTE as u8);
        assert_eq!(unsafe { style.fg_color.value.palette }, 1);
    }
    assert_eq!(text, "hei");

    let (_, after) = cell_text_and_style(term, 3);
    assert!(unsafe { ghostty_style_is_default(&after) });

    unsafe { ghostty_terminal_free(term) };
}
