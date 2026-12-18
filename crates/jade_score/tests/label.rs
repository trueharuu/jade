use jade_core::spin::Spin;
use jade_score::Event;

fn event(spin: Spin, lines: u32, b2b: bool, combo: Option<u32>, pc: bool) -> String {
    Event {
        b2b,
        combo,
        spin,
        lines,
        pc,
    }
    .to_string()
}

#[test]
fn labels_follow_jade_old() {
    assert_eq!(event(Spin::None, 1, false, None, false), "1");
    assert_eq!(event(Spin::None, 4, false, None, false), "Quad");
    assert_eq!(event(Spin::Full, 2, true, Some(2), false), "B2B TSD+2");
    assert_eq!(event(Spin::Mini, 1, false, None, false), "TSMS");
    assert_eq!(event(Spin::Full, 3, false, Some(0), false), "TST");
    assert_eq!(event(Spin::None, 4, true, Some(1), true), "B2B Quad+1 PC");
}
