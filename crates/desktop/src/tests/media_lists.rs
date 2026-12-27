use super::*;
use crate::info_panel::InfoView;
use crate::widgets::painted;
use bt_chat_core::model::MediaTab::{Files, Links, Media};

fn assert_text_in_row(cx: &mut VisualTestContext, row: &'static str, expected: &[&str]) {
    let area = bounds(cx, row).expect("row is on screen");
    let entries = painted::take();
    for text in expected {
        assert!(
            entries.iter().any(|entry| matches!(
                entry,
                painted::Entry::Painted { bounds, kept, .. }
                    if kept == text && area.contains(&bounds.center())
            )),
            "{row} did not show {text}"
        );
    }
}

fn load(h: &Harness, chat: &str, tab: MediaTab, before: Option<MessageTs>) -> u64 {
    let commands = h.commands();
    let [Command::LoadMedia { request, .. }] = commands.as_slice() else {
        panic!("expected one media read, got {commands:?}");
    };
    assert_eq!(
        commands,
        [Command::LoadMedia {
            chat: ChatId(chat.into()),
            tab,
            before,
            request: *request,
        }]
    );
    *request
}

fn open_files(h: &Harness, cx: &mut VisualTestContext) -> u64 {
    open_info(h, cx);
    click(cx, "info-row-media");
    load(h, "g", Files, None)
}

fn page(tab: MediaTab, request: u64, items: Vec<MediaListItem>, next: Option<i64>) -> ClientEvent {
    ClientEvent::MediaLoaded {
        chat: chat_g(),
        tab,
        request,
        page: MediaChunk {
            items,
            more: next.is_some(),
            next,
        },
    }
}

fn failed(tab: MediaTab, request: u64) -> ClientEvent {
    ClientEvent::MediaFailed {
        chat: chat_g(),
        tab,
        request,
        reason: MediaFailure::Failed,
    }
}

fn file(timestamp: i64) -> MediaListItem {
    MediaListItem::File {
        timestamp,
        author: Some("Борис".into()),
        media: original("doc"),
        name: "отчёт.pdf".into(),
        size: 1536,
    }
}

fn pictures(timestamp: MessageTs, ids: &[&str]) -> MediaListItem {
    MediaListItem::Picture {
        timestamp,
        author: None,
        pictures: ids.iter().map(|id| picture(id)).collect(),
    }
}

fn grid(h: &Harness, cx: &mut VisualTestContext) -> u64 {
    click(cx, "media-tab-media");
    load(h, "g", Media, None)
}

#[gpui::test]
fn grid_opens_a_gallery_outside_history_and_loads_every_preview_once(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_files(&h, cx);
    let request = grid(&h, cx);
    let items = vec![pictures(50, &["a", "b", "c"]), pictures(40, &["d"])];
    h.feed(cx, [page(Media, request, items, None)]);
    let fetch = |id| Command::FetchMedia(picture(id).media);
    assert_eq!(h.commands(), [fetch("a"), fetch("d")]);
    let first = bounds(cx, "media-thumb-50").unwrap();
    let second = bounds(cx, "media-thumb-40").unwrap();
    assert!(first.right() <= second.left());
    assert!(shown(cx, "media-count-50-3"));
    assert!(!shown(cx, "media-count-40-1"));

    let dir = tempfile::tempdir().unwrap();
    let ready = |id: &str| {
        let path = dir.path().join(format!("{id}.png"));
        std::fs::write(&path, PNG_1X1).unwrap();
        ClientEvent::MediaReady {
            media: picture(id).media,
            path,
        }
    };
    h.feed(cx, [ready("d")]);
    assert!(shown(cx, "media-thumb-40-loaded"));
    click(cx, "media-thumb-50");
    assert_eq!(viewer_at(&h, cx), Some((50, 0)));
    assert_eq!(h.commands(), [fetch("b"), fetch("c")]);
    click(cx, "viewer-next");
    click(cx, "viewer-next");
    assert_eq!(viewer_at(&h, cx), Some((50, 2)));
    h.feed(cx, [ready("a"), ready("b")]);
    assert!(!shown(cx, "viewer-image-loaded"));
    h.feed(cx, [ready("c")]);
    assert!(shown(cx, "viewer-pos-3-3"));
    assert!(shown(cx, "viewer-image-loaded"));
    assert!(h.commands().is_empty());
    h.desktop
        .update(cx, |d, cx| d.set_info_view(InfoView::Root, cx));
    cx.run_until_parked();
    assert_eq!(viewer_at(&h, cx), None);
}

#[gpui::test]
fn only_the_grid_viewer_closes_with_the_panel_for_a_shared_message(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    go_online(&h, cx);
    open_with(&h, cx, vec![four_pictures()]);
    click(cx, "chat-header");
    h.commands();
    for from_grid in [false, true] {
        click(cx, "info-row-media");
        load(&h, "g", Files, None);
        let request = grid(&h, cx);
        h.feed(
            cx,
            [page(
                Media,
                request,
                vec![pictures(ts(2), &["v/1", "v/2", "v/3", "v/4"])],
                None,
            )],
        );
        if from_grid {
            click(cx, "media-thumb-2");
        } else {
            open_viewer(&h, cx, ts(2), 0);
        }
        assert_eq!(viewer_at(&h, cx), Some((ts(2), 0)));
        click(cx, "viewer-next");
        assert!(h.commands().is_empty());
        h.desktop
            .update(cx, |d, cx| d.set_info_view(InfoView::Root, cx));
        cx.run_until_parked();
        assert_eq!(viewer_at(&h, cx), (!from_grid).then_some((ts(2), 1)));
        h.desktop.update(cx, |d, cx| d.close_viewer(cx));
        cx.run_until_parked();
    }
}

#[gpui::test]
fn deleting_a_grid_message_closes_either_viewer_and_discards_late_items(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    go_online(&h, cx);
    open_with(&h, cx, vec![four_pictures()]);
    click(cx, "chat-header");
    h.commands();
    click(cx, "info-row-media");
    load(&h, "g", Files, None);
    let request = grid(&h, cx);
    let delete = |timestamp| ClientEvent::MessageDeleted {
        chat: chat_g(),
        timestamp,
    };
    h.feed(
        cx,
        [
            delete(5),
            page(
                Media,
                request,
                vec![
                    pictures(5, &["late"]),
                    pictures(4, &["outside"]),
                    pictures(3, &["removed"]),
                    pictures(2, &["v/1"]),
                    pictures(1, &["upsert"]),
                ],
                None,
            ),
        ],
    );
    assert!(!shown(cx, "media-thumb-5"));
    assert!(
        !h.commands()
            .contains(&Command::FetchMedia(picture("late").media))
    );
    open_viewer(&h, cx, 2, 0);
    assert_eq!(viewer_at(&h, cx), Some((2, 0)));
    h.feed(cx, [delete(2)]);
    assert_eq!(viewer_at(&h, cx), None);
    click(cx, "media-thumb-4");
    assert_eq!(viewer_at(&h, cx), Some((4, 0)));
    h.feed(cx, [delete(4)]);
    assert_eq!(viewer_at(&h, cx), None);
    h.feed(
        cx,
        [ClientEvent::MessageUpserted(message(
            "g",
            1,
            "alice",
            false,
            MessageBody::Deleted,
        ))],
    );
    h.feed(
        cx,
        [ClientEvent::MessageUpserted(message(
            "g",
            3,
            "alice",
            false,
            MessageBody::Gallery {
                items: vec![picture("removed")],
                caption: None,
            },
        ))],
    );
    click(cx, "media-thumb-3");
    assert_eq!(viewer_at(&h, cx), Some((3, 0)));
    h.feed(cx, [history("g", vec![text("g", 2), text("g", 6)], true)]);
    assert_eq!(viewer_at(&h, cx), None);
    assert!(
        h.store
            .read_with(cx, |s, _| s.media_list(Media).unwrap().items.is_empty())
    );
}

#[gpui::test]
fn grid_retries_a_failed_page_only_on_click_and_handles_empty_pages(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_files(&h, cx);
    let request = grid(&h, cx);
    h.feed(cx, [page(Media, request, vec![], Some(29))]);
    let request = load(&h, "g", Media, Some(29));
    h.feed(cx, [failed(Media, request)]);
    assert!(shown(cx, "media-error"));
    assert!(h.commands().is_empty());
    click(cx, "media-retry");
    let request = load(&h, "g", Media, Some(29));
    painted::clear();
    h.feed(cx, [page(Media, request, vec![], None)]);
    assert_text_in_row(cx, "media-empty", &["В этом чате нет изображений"]);
}

fn assert_closed(h: &Harness, cx: &mut VisualTestContext) {
    assert_eq!(info_view(h, cx), InfoView::Root);
    h.store.read_with(cx, |store, _| {
        assert!(store.media_list(Files).is_none());
        assert!(store.media_list(Links).is_none());
    });
}

#[gpui::test]
fn every_chat_opens_files_and_switching_chat_drops_the_lists(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    let mut chats = people_chats();
    chats.push(chat("ch", ChatKind::Channel, "Канал", Some(1)));
    h.feed(
        cx,
        [
            ClientEvent::ChatsReplaced(chats),
            ClientEvent::Connection(ConnectionState::Online),
            ClientEvent::Profile(profile_of(Some("Я"), None)),
        ],
    );
    for (id, row) in [
        ("g", row!("g")),
        ("ch", row!("ch")),
        ("p", row!("p")),
        ("s", row!("s")),
    ] {
        click(cx, row);
        h.feed(cx, [chunk(id, 1..=2, true)]);
        assert_closed(&h, cx);
        click(cx, "chat-header");
        h.commands();
        assert!(y(cx, "info-row-search") < y(cx, "info-row-media"));
        if id != "ch" {
            assert!(y(cx, "info-row-media") < y(cx, "info-row-important"));
        }
        click(cx, "info-row-media");
        assert_eq!(info_view(&h, cx), InfoView::Media(Files));
        assert!(shown(cx, "media-view"));
        assert!(shown(cx, "media-loading"));
        load(&h, id, Files, None);
    }
}

#[gpui::test]
fn tab_switches_keep_the_lists_but_each_panel_exit_forgets_both(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_info(&h, cx);
    for exit in ["info-back", "info-close", "chat-header", "escape"] {
        click(cx, "info-row-media");
        let request = load(&h, "g", Files, None);
        h.feed(cx, [page(Files, request, vec![file(5)], None)]);
        click(cx, "media-tab-links");
        load(&h, "g", Links, None);
        click(cx, "media-tab-files");
        assert!(h.commands().is_empty());
        if exit == "escape" {
            cx.simulate_keystrokes("escape");
        } else {
            click(cx, exit);
        }
        assert_closed(&h, cx);
        if !info_open(&h, cx) && exit != "escape" {
            click(cx, "chat-header");
            h.commands();
        }
    }
}

#[gpui::test]
fn file_actions_share_the_timeline_transfer_in_both_directions(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    go_online(&h, cx);
    open_with(&h, cx, vec![file_message(5)]);
    click(cx, "chat-header");
    h.commands();
    click(cx, "info-row-media");
    let request = load(&h, "g", Files, None);
    painted::clear();
    h.feed(cx, [page(Files, request, vec![file(5)], None)]);
    assert!(shown(cx, "media-file-5-download"));
    assert_text_in_row(
        cx,
        "media-file-row-5",
        &["отчёт.pdf", "1,5 КБ · 00:00 · Борис"],
    );
    assert!(h.commands().is_empty());
    let download = Command::Download {
        media: original("doc"),
        name: Some("отчёт.pdf".into()),
    };
    click(cx, "media-file-5-download");
    assert_eq!(h.commands(), std::slice::from_ref(&download));
    assert!(shown(cx, msg!(5, "cancel")));
    assert!(shown(cx, "media-file-5-status"));
    click(cx, "media-file-5-cancel");
    assert_eq!(h.commands(), [Command::CancelDownload(original("doc"))]);
    h.feed(cx, [ClientEvent::DownloadCancelled(original("doc"))]);
    click(cx, msg!(5, "download"));
    assert_eq!(h.commands(), std::slice::from_ref(&download));
    click(cx, "media-file-5-cancel");
    assert_eq!(h.commands(), [Command::CancelDownload(original("doc"))]);
    h.feed(
        cx,
        [ClientEvent::DownloadFailed {
            media: original("doc"),
            reason: DownloadFailure::Network,
        }],
    );
    click(cx, "media-file-5-retry");
    assert_eq!(h.commands(), [download]);
    let dir = tempfile::tempdir().unwrap();
    let path = saved_file(&dir, "отчёт.pdf");
    saved(&h, cx, &original("doc"), &path);
    assert!(shown(cx, "media-file-5-saved"));
    let log = record_store_events(&h, cx);
    click(cx, "media-file-5-reveal");
    assert_eq!(take_events(&log), [StoreEvent::Reveal(path)]);
    assert!(h.commands().is_empty());
}

#[gpui::test]
fn links_retry_only_on_click_and_each_address_has_its_own_read_only_row(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_files(&h, cx);
    click(cx, "media-tab-links");
    let request = load(&h, "g", Links, None);
    h.feed(cx, [failed(Links, request)]);
    assert!(shown(cx, "media-error"));
    assert!(!shown(cx, "media-empty"));
    click(cx, "media-tab-files");
    click(cx, "media-tab-links");
    assert!(h.commands().is_empty());
    click(cx, "media-retry");
    let request = load(&h, "g", Links, None);
    let link = |timestamp, address: &str, title| MediaListItem::Link {
        timestamp,
        author: None,
        address: address.into(),
        title,
    };
    let links = vec![
        link(5, "https://a.test", None),
        link(5, "https://b.test", Some("Вторая".into())),
        link(4, "https://c.test", None),
    ];
    painted::clear();
    h.feed(cx, [page(Links, request, links, None)]);
    assert!(y(cx, "media-link-row-5-0") < y(cx, "media-link-row-5-1"));
    assert!(y(cx, "media-link-row-5-1") < y(cx, "media-link-row-4-0"));
    assert_text_in_row(cx, "media-link-row-5-1", &["Вторая", "https://b.test"]);
    click(cx, "media-link-row-5-1");
    assert_eq!(info_view(&h, cx), InfoView::Media(Links));
    assert!(h.commands().is_empty());
}

#[gpui::test]
fn only_a_visible_end_pages_and_a_failed_page_keeps_the_rows(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    let request = open_files(&h, cx);
    let files = (11..=50).rev().map(file).collect();
    h.feed(cx, [page(Files, request, files, Some(10))]);
    assert!(y(cx, "media-file-row-50") < y(cx, "media-file-row-49"));
    assert!(h.commands().is_empty());
    let position = bounds(cx, "media-view").unwrap().center();
    let end = || ScrollWheelEvent {
        position,
        delta: ScrollDelta::Pixels(point(px(0.), px(-1_000_000.))),
        ..Default::default()
    };
    cx.simulate_event(end());
    cx.simulate_event(end());
    let request = load(&h, "g", Files, Some(10));
    assert!(shown(cx, "media-more"));
    h.feed(cx, [failed(Files, request)]);
    assert!(y(cx, "media-file-row-11") < y(cx, "media-error"));
    cx.simulate_event(end());
    assert!(h.commands().is_empty());
    click(cx, "media-retry");
    let request = load(&h, "g", Files, Some(10));
    h.feed(cx, [page(Files, request, vec![file(10)], None)]);
    cx.simulate_event(end());
    assert!(y(cx, "media-file-row-11") < y(cx, "media-file-row-10"));
    assert!(h.commands().is_empty());
}

#[gpui::test]
fn skipped_rows_page_immediately_and_only_the_last_page_can_be_empty(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    let request = open_files(&h, cx);
    h.feed(cx, [page(Files, request, vec![], Some(30))]);
    let request = load(&h, "g", Files, Some(30));
    assert!(shown(cx, "media-more"));
    assert!(!shown(cx, "media-empty"));
    painted::clear();
    h.feed(cx, [page(Files, request, vec![], None)]);
    assert_text_in_row(cx, "media-empty", &["В этом чате нет файлов"]);
    click(cx, "media-tab-links");
    let request = load(&h, "g", Links, None);
    painted::clear();
    h.feed(cx, [page(Links, request, vec![], None)]);
    assert_text_in_row(cx, "media-empty", &["В этом чате нет ссылок"]);
    assert!(h.commands().is_empty());
}

#[gpui::test]
fn offline_open_waits_for_the_connection(cx: &mut TestAppContext) {
    let (h, cx) = harness(cx);
    open_info(&h, cx);
    h.feed(cx, [ClientEvent::Connection(ConnectionState::Offline)]);
    click(cx, "info-row-media");
    assert!(shown(cx, "media-offline"));
    assert!(h.commands().is_empty());
    go_online(&h, cx);
    let request = load(&h, "g", Files, None);
    h.feed(cx, [page(Files, request, vec![file(5)], None)]);
    assert!(shown(cx, "media-file-row-5"));
    assert!(h.commands().is_empty());
}
