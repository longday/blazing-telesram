# reaction-list Specification

## Purpose
Lets the user see who reacted to a message: a read-only list of the people, their reactions and when they reacted, opened from the message context menu.

## Requirements

### Requirement: Reactor list availability
The user SHALL be able to open a list of the people who reacted to a sent message that is not deleted and has at least one reaction. A message without reactions, a deleted message, and a message that is pending or failed SHALL offer no list.

#### Scenario: Message with reactions
- **GIVEN** a sent message that has reactions
- **WHEN** the user opens its list
- **THEN** the list of the people who reacted is shown

#### Scenario: No reactions
- **WHEN** a message has no reactions, is deleted, or is still pending
- **THEN** no list can be opened for it

### Requirement: Opening the list
The context menu of a sent, non-deleted message that has at least one reaction SHALL offer an entry «Кто отреагировал». Choosing it SHALL open the list in a popover anchored where the menu was, and SHALL close the menu. Escape or a click outside SHALL close the popover. A chip click and a right click on a chip SHALL keep their present behaviour (toggling the own reaction, opening the menu).

#### Scenario: Entry in the menu
- **GIVEN** a sent message with reactions
- **WHEN** the user right-clicks it
- **THEN** the menu offers «Кто отреагировал»

#### Scenario: Entry chosen
- **WHEN** the user chooses «Кто отреагировал»
- **THEN** the menu closes and the list opens next to where the menu was

#### Scenario: Closing
- **GIVEN** the list is open
- **WHEN** the user presses Escape or clicks outside it
- **THEN** the list closes

#### Scenario: Chips unchanged
- **WHEN** the user left-clicks a reaction chip
- **THEN** their own reaction is toggled as before and no list opens

### Requirement: Reactor entries
Each entry SHALL show the person's avatar and name, the emoji of the reaction they chose (the neutral glyph for a type the client has no emoji for), and when they reacted. The user's own entry SHALL be marked. Entries SHALL be in the order the server reports them, in one flat list: the list SHALL NOT be grouped, tabbed or filtered by reaction type.

#### Scenario: Entries of two people
- **GIVEN** a sent message that two people reacted to, one with 👍 and one with ❤️
- **WHEN** the user opens its list
- **THEN** two entries are shown, one with each person's name and emoji and the time of their reaction

#### Scenario: Own reaction
- **GIVEN** the user's own reaction is among the message's reactions
- **WHEN** the user opens the list
- **THEN** the user's entry is marked as theirs and the others are not

#### Scenario: Unknown reaction type
- **WHEN** an entry's reaction type has no confirmed emoji
- **THEN** the entry shows the neutral glyph instead of being hidden

#### Scenario: Mixed types in one list
- **GIVEN** a message with reactions of several types
- **WHEN** the user opens its list
- **THEN** all entries are in one list, each with its own emoji, and there are no tabs or sections

### Requirement: Complete or labelled
The list SHALL NOT present a partial list as complete. It SHALL either show every person who reacted, or state how many of how many entries it shows, using the message's known reaction counts. Entries the server reports without an identity the client can show SHALL be counted as accounted for and reported as entries the list could not show; they SHALL NOT be dropped silently.

#### Scenario: Complete list
- **GIVEN** the server returns every person who reacted
- **WHEN** the list is shown
- **THEN** it states no shortfall

#### Scenario: Partial list
- **GIVEN** a message with 45 reactions of which the list holds 30
- **WHEN** the list is shown
- **THEN** it says 30 of 45 are shown

#### Scenario: Known count lower than the list
- **GIVEN** the message's known reaction count is lower than the number of people the server has
- **WHEN** the user reaches the end of the loaded entries
- **THEN** the remaining people are still offered, because the end of the list is decided from the server's pages, not from the count

#### Scenario: Known count higher than the list
- **GIVEN** the message's known reaction count is higher than the number of people the server returns
- **WHEN** the server has no more entries
- **THEN** no further page is requested or offered, and the list says how many of how many it shows

#### Scenario: Unidentifiable entry
- **WHEN** the server reports a reaction without any identity for the person
- **THEN** the entry is counted toward the total and the list says how many entries it could not show

### Requirement: Loading more
The list SHALL load the first page of 30 entries and, when the server has more, show a «Показать ещё» row at its end. Choosing the row SHALL request the next page and append it, one request per choice. The row SHALL be offered according to the server's pages, never the message's known counts, and be absent when there are no more entries. While loading it SHALL show that; if that page fails, the shown entries SHALL stay and the row SHALL offer to try again.

#### Scenario: More entries
- **GIVEN** the first page is shown and the server has more entries
- **WHEN** the user chooses «Показать ещё»
- **THEN** the next page is requested and its entries are appended below the shown ones

#### Scenario: No more entries
- **GIVEN** the server returned every entry
- **WHEN** the list is shown
- **THEN** there is no «Показать ещё» row and no further request is made

#### Scenario: Next page fails
- **GIVEN** the first page is shown
- **WHEN** the request for the next page fails
- **THEN** the shown entries stay and the row offers to try again

### Requirement: List stays current
While the list is open, a change of the message's reactions SHALL make it read again from the first page after about one second (a burst causes one read), whatever it showed meanwhile, including a failure of an earlier read. Shown entries SHALL stay until the new first page replaces them; paging then starts over. A failed re-read SHALL show the failure with a way to try again. A deleted message is the exception (see "Deleted message").

#### Scenario: Someone reacts while the list is open
- **GIVEN** the list is open
- **WHEN** another person adds a reaction to the message
- **THEN** the list reads again from the first page and shows the new entry without user action

#### Scenario: Burst of changes
- **WHEN** several reactions to the message change within a second
- **THEN** one re-read follows, not one per change

#### Scenario: Deep list refreshed
- **GIVEN** the user loaded several pages
- **WHEN** the reactions change
- **THEN** the list shows the first page again and «Показать ещё» continues from there

#### Scenario: Re-read fails
- **GIVEN** the list is open and the re-read fails
- **WHEN** the failure arrives
- **THEN** the list shows the failure with a retry instead of entries of an earlier time

### Requirement: Names of reactors
An entry's name SHALL come from the data the server sent with the reaction; when that has none, from the user lookup the client already uses for message authors; when that has none, SHALL be the placeholder "Неизвестный". An entry SHALL NOT show a blank name or a raw user id.

#### Scenario: Name in the reply
- **WHEN** the server sends a display name with the reaction
- **THEN** the entry shows it without any further request

#### Scenario: Name from the lookup
- **WHEN** the server sends no name but the user lookup knows the person
- **THEN** the entry shows the looked-up name

#### Scenario: No name anywhere
- **WHEN** neither the reply nor the lookup has a name
- **THEN** the entry shows "Неизвестный"

### Requirement: Opening the list is a read
Opening the list, and anything it does to show more entries, SHALL only read from the server. It SHALL NOT add, change or remove a reaction, send any other write, or change the reactions the message shows. The list SHALL NOT be written to the offline cache and SHALL NOT survive closing it or restarting the client.

#### Scenario: Reading changes nothing
- **WHEN** the user opens the list of a message and closes it
- **THEN** no reaction was sent and the message's chips are unchanged

#### Scenario: Not persisted
- **WHEN** the client is restarted
- **THEN** no reactor list is available until the user opens one again

### Requirement: Failed and offline list
While the list loads, the user SHALL see that it is loading. When the server refuses or the request fails, the list SHALL show the reason and a way to try again (the one exception is a deleted message, see "Deleted message"). When the client has no connection, the list SHALL say «Нет соединения» and offer to try again, SHALL NOT show entries from an earlier time as current, and SHALL NOT keep the list in the offline cache. A failure SHALL NOT change the message's chips.

#### Scenario: Loading
- **WHEN** the user opens the list and the answer has not arrived
- **THEN** a loading state is shown

#### Scenario: Refused
- **WHEN** the server refuses the list
- **THEN** the list shows the reason and a retry, and the chips stay

#### Scenario: Offline
- **GIVEN** the client is offline
- **WHEN** the user opens the list
- **THEN** it says «Нет соединения» with a retry and shows no entries, and no request is sent

### Requirement: Deleted message
While the list is open or loading and its message is deleted, the list SHALL say that the message is gone («Сообщение удалено») with no entries, SHALL offer no retry (none could succeed) and SHALL NOT read again when reactions change.

#### Scenario: Message deleted meanwhile
- **GIVEN** the list is loading or shown
- **WHEN** the message is deleted
- **THEN** the list shows «Сообщение удалено» and no entries, and no retry

### Requirement: Answers match the list shown
The list SHALL show only answers to the request that belongs to the list currently open. An answer to a list the user closed, to an earlier opening of the same message, or to a page requested before a refresh SHALL be discarded, whether it carries entries or a failure.

#### Scenario: Reopened message
- **GIVEN** the user opened the list of a message, closed it and opened it again before the first answer arrived
- **WHEN** the first answer arrives
- **THEN** it changes nothing, and the list shows the answer to the second opening

#### Scenario: Refresh with an older page in flight
- **GIVEN** the list is refreshed while a request for an older page is still out
- **WHEN** the older page or its failure arrives
- **THEN** it is discarded and the refreshed first page is not mixed with it

### Requirement: The list stays between the header and the composer

The reactors list SHALL lie, vertically, wholly inside the timeline area (below the chat header and the pinned message bar, above the composer with its reply or edit bar), at least 8 px from the area's top and bottom edges, and SHALL NOT cover the header, the pinned message bar or the composer at any window size. Horizontally the list stays inside the window with an 8 px margin, as before; it is not limited to the timeline's left and right edges and may lie over the sidebar or the info panel.

#### Scenario: A message at the bottom of the chat
- **GIVEN** a message in the last visible row of the timeline, just above the composer
- **WHEN** the user opens its reactors list
- **THEN** the list ends at least 8 px above the composer's top edge and covers no part of the composer

#### Scenario: A taller composer
- **GIVEN** a reply or edit bar that makes the composer taller
- **WHEN** the user opens the list for a message near the bottom
- **THEN** the list ends above the taller composer

#### Scenario: A long list in a small window
- **GIVEN** the smallest window, a pinned message bar, and a message with many reactors
- **WHEN** the user opens the list
- **THEN** the list is no taller than the timeline minus the margins, lies between the bar and the composer, and scrolls

#### Scenario: A resize with the list open
- **GIVEN** a tall list open in a large window
- **WHEN** the window is made smaller so that the list no longer fits
- **THEN** the list is limited to the smaller timeline and still covers neither the bar nor the composer

### Requirement: The list is placed at the menu's point and moves only as far as it must

The list SHALL be placed at the point the context menu opened at. A list that fits below that point inside the timeline SHALL be drawn exactly there; one that would not fit SHALL be moved up just enough to fit; one taller than the area SHALL be limited to the area's height and scroll inside. A click outside it SHALL still close it.

#### Scenario: A list that fits is where the menu was
- **GIVEN** an anchor with room for the whole list below it inside the timeline
- **WHEN** the list opens
- **THEN** its top-left corner is at the anchor

#### Scenario: A list that does not fit moves up
- **GIVEN** an anchor with less room below it than the list's height
- **WHEN** the list opens
- **THEN** the list's bottom edge is at the margin above the composer and the list still covers the anchor point

#### Scenario: A click outside still closes
- **GIVEN** the list is open
- **WHEN** the user clicks the composer, the header or the sidebar
- **THEN** the list closes

### Requirement: A reactor's name that does not fit ends with an ellipsis

A reactor's name in the reaction list SHALL be one line. When a name does not fit and its box is at least as wide as `…`, it SHALL end with `…` wholly inside the box; when the box is narrower than `…`, nothing SHALL be painted outside the box, the box SHALL NOT grow and nothing SHALL overflow. A name that fits SHALL be whole, and a name SHALL be cut again when its room changes. The «Вы» mark beside the current user's name SHALL stay in place.

#### Scenario: A long name ends with an ellipsis

- **GIVEN** a reactor whose name is longer than the list's name field, a field at least as wide as `…`
- **WHEN** the list is shown
- **THEN** the name ends with `…` inside the row

#### Scenario: The own-reaction mark stays

- **GIVEN** the current user is a reactor with a name longer than the name field, a field at least as wide as `…`
- **WHEN** the list is shown
- **THEN** the name ends with `…` and the «Вы» mark is shown after it, inside the row

#### Scenario: A change of room cuts the text again

- **GIVEN** a name that does not fit its box
- **WHEN** the room for it changes (the window is resized and the list's width follows it)
- **THEN** the name keeps its cut where the room does not change. While the original still does not fit and the box can hold `…`: after the box narrows the kept text is never longer, after it widens never shorter, unchanged when the box width is unchanged; for a long text the kept text changes when the box width changes by at least 100 px. If the original now fits, it is shown whole without `…`; below the width of `…`, only the room rule applies.

#### Scenario: A name that fits is whole

- **GIVEN** a name that fits its line
- **WHEN** the list is shown
- **THEN** it is shown whole with no ellipsis
