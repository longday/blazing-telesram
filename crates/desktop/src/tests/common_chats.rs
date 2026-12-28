use super::*;

#[gpui::test]
fn common_chats_are_requested_once_only_after_details(cx: &mut TestAppContext) {
    let (h, cx) = online_with_people(cx);
    let request = open_card(&h, cx, "anna", "Анна");
    assert!(!shown(cx, "user-card-common"));
    h.feed(cx, [card_answer(request, card_of("anna", "Анна"))]);
    card_reads(h.commands(), "anna", request);
    h.feed(cx, [card_answer(request, card_of("anna", "Анна"))]);
    assert!(h.commands().is_empty());
}

fn group(id: &str) -> CommonChat {
    CommonChat {
        chat: ChatId(id.into()),
        title: format!("Группа {id}"),
        avatar: None,
    }
}

fn groups(user: &str, request: u64, items: Vec<CommonChat>) -> ClientEvent {
    ClientEvent::CommonChats {
        user: UserId(user.into()),
        request,
        items,
    }
}

fn details(h: &Harness, cx: &mut VisualTestContext) -> u64 {
    let request = open_card(h, cx, "anna", "Анна");
    h.feed(cx, [card_answer(request, full_card("anna", "Анна"))]);
    card_reads(h.commands(), "anna", request);
    request
}

#[gpui::test]
fn common_chats_keep_server_order_and_only_loaded_rows_open(cx: &mut TestAppContext) {
    let (h, cx) = online_with_people(cx);
    cx.simulate_resize(size(px(1200.), px(1000.)));
    let request = details(&h, cx);
    let mut unknown = group("z");
    unknown.avatar = Some(media("z-avatar", MediaKind::Avatar));
    h.feed(cx, [groups("anna", request, vec![unknown, group("g")])]);
    assert_eq!(
        h.commands(),
        [Command::FetchMedia(media("z-avatar", MediaKind::Avatar))]
    );
    h.store.read_with(cx, |s, _| {
        assert_eq!(
            crate::user_card::common_title(s.common_chats()),
            "Общие чаты 2"
        );
    });
    assert!(y(cx, "user-card-nickname") < y(cx, "user-card-common"));
    assert!(y(cx, "user-card-common-0") < y(cx, "user-card-common-1"));
    assert!(!shown(cx, "user-card-common-2"));
    assert!(shown(cx, "user-card-common-1-avatar-initials"));
    click(cx, "user-card-common-0");
    assert!(card_is_open(&h, cx));
    assert!(h.commands().is_empty());
    click(cx, "user-card-common-1");
    cx.run_until_parked();
    assert!(!card_is_open(&h, cx));
    assert_eq!(selected_chat(&h, cx), Some(chat_g()));
    assert_eq!(h.commands(), [Command::OpenChat(chat_g())]);
}

#[gpui::test]
fn common_chats_discard_previous_rows_and_late_or_misdirected_replies(cx: &mut TestAppContext) {
    let (h, cx) = online_with_people(cx);
    let first = details(&h, cx);
    h.feed(cx, [groups("anna", first, vec![group("g")])]);
    assert!(shown(cx, "user-card-common"));
    click(cx, "user-card-close");
    let next = details(&h, cx);
    h.store
        .read_with(cx, |s, _| assert!(s.common_chats().is_empty()));
    h.feed(
        cx,
        [
            groups("anna", first, vec![group("g")]),
            groups("bob", next, vec![group("g")]),
        ],
    );
    h.store
        .read_with(cx, |s, _| assert!(s.common_chats().is_empty()));
    h.feed(cx, [groups("anna", next, vec![group("z")])]);
    h.store
        .read_with(cx, |s, _| assert_eq!(s.common_chats(), &[group("z")]));
}

#[gpui::test]
fn empty_or_failed_common_chats_leave_the_details_alone(cx: &mut TestAppContext) {
    let (h, cx) = online_with_people(cx);
    let next = details(&h, cx);
    h.feed(cx, [groups("anna", next, vec![])]);
    assert!(!shown(cx, "user-card-common"));
    assert!(!shown(cx, "user-card-error"));
    assert!(shown(cx, "user-card-email"));
    h.feed(cx, [groups("anna", next, vec![group("g")])]);
    assert!(!shown(cx, "user-card-common"));
}

#[gpui::test]
fn disconnect_discards_pending_groups_and_does_not_fetch_their_avatars(cx: &mut TestAppContext) {
    let (h, cx) = online_with_people(cx);
    let request = details(&h, cx);
    let mut row = group("g");
    row.avatar = Some(media("late-avatar", MediaKind::Avatar));
    h.feed(
        cx,
        [
            ClientEvent::Connection(ConnectionState::Offline),
            groups("anna", request, vec![row]),
        ],
    );
    assert!(h.commands().is_empty());
    assert!(!shown(cx, "user-card-common"));
    assert!(shown(cx, "user-card-offline"));
}

#[gpui::test]
fn common_chats_scroll_to_the_last_row_between_fixed_controls(cx: &mut TestAppContext) {
    let (h, cx) = online_with_people(cx);
    cx.simulate_resize(size(px(1000.), px(460.)));
    let request = details(&h, cx);
    let mut rows: Vec<_> = (0..30).map(|i| group(&i.to_string())).collect();
    rows.push(group("g"));
    h.feed(cx, [groups("anna", request, rows)]);
    let header = y(cx, "user-card-header");
    let actions = y(cx, "user-card-close");
    wheel_card(cx, -10_000.);
    assert_eq!(y(cx, "user-card-header"), header);
    assert_eq!(y(cx, "user-card-close"), actions);
    let viewport = bounds(cx, "user-card-scroll").unwrap();
    let last = bounds(cx, "user-card-common-30").unwrap();
    assert!(last.top() >= viewport.top() && last.bottom() <= viewport.bottom() + px(1.));
    click(cx, "user-card-common-30");
    cx.run_until_parked();
    assert_eq!(selected_chat(&h, cx), Some(chat_g()));
}
