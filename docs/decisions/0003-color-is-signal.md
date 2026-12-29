# 0003: Color is signal

**Status: accepted, 25 December 2026.** The owner asked for a look that is beautiful, color-coded and accessible, with signals that can be seen as a first-class part of the program.

## Decision

Only sound has color. What belongs to the program is neutral gray. The color of a track is at full strength where its sound is heard at that moment, dimmed where a clip waits for its turn, and gone where the track is muted. The mix is all tracks together, so it is white. Red is recording or over.

The sound itself is drawn wherever something is done to it. Each track has a scope that shows its last bar in time with the song.

## Why

- A set is watched from an arm's length, in the dark, with one eye on a controller. "Who is sounding?" is the question, and that is what the strongest contrast on screen should answer. If every clip is colorful all the time, as elsewhere, color only says which column it is.
- A scope that scrolls never stands still, and shows less the faster the music is. Ours knows the exact beat of every sound that it draws, because every device is told that, however late it is. So it can be drawn over itself bar after bar, and the kick stays where the kick is.

## What a song says

`hue`, in degrees around OKLCH, or nothing. Not a color: how light a color has to be depends on what it is on, and that is up to the theme. So every hue can be read in both themes, also in themes that don't exist yet, and an older program leaves it as it is.

## How the palette was found

Eleven hues, 25 to 60 degrees apart, without the reds. How light each is differs as much as its hue allows, because that is all that is left to people who see fewer colors. Of 400,000 orders, this one keeps tracks beside each other furthest apart. Measured in Oklab, the smallest difference between neighbors is 21 for most people, and 9 for people with protanopia, deuteranopia or tritanopia, by the model of Machado, Oliveira and Fernandes (2009). 8 is what two marks need that touch. The first four are 17 apart in any order for most people. For some others two of those four are only 5.7 apart, which is why every track also has its name.

Tests in `theme.rs` hold all of this, for both themes.

## Not decided

A typeface of our own. A color for a single clip. Themes other than light and dark.
