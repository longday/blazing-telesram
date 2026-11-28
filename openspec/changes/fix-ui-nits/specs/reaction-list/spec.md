# Spec Delta

## ADDED Requirements

### Requirement: The list stays inside the timeline

The reactors list SHALL lie wholly inside the timeline area (below the chat header and the pinned message bar, above the composer with its reply or edit bar), at least 8 px from the area's edges, and SHALL NOT cover the header, the pinned message bar or the composer at any window size.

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
