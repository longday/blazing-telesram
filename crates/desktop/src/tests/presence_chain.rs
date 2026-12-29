use super::*;
use crate::yandex_backend::tests::heartbeat_event;

#[gpui::test]
fn only_a_heartbeat_for_the_open_person_reaches_the_card(cx: &mut TestAppContext) {
    let (h, cx) = online_with_people(cx);
    let request = open_card(&h, cx, "anna", "Анна");
    h.feed(cx, [card_answer(request, card_of("anna", "Анна"))]);
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let at = Clock::system().now_us();
    h.feed(cx, [rt.block_on(heartbeat_event("other", at))]);
    assert!(!shown(cx, "user-card-dot"));
    assert!(!shown(cx, "user-card-presence"));
    let heartbeat = rt.block_on(heartbeat_event("anna", at));
    h.feed(cx, [heartbeat.clone()]);
    assert!(shown(cx, "user-card-dot"));
    assert!(shown(cx, "user-card-presence"));
    click(cx, "user-card-close");
    h.feed(cx, [heartbeat]);
    assert!(card_view(&h, cx).is_none());
}
