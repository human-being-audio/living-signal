//! The time, launches and levels reported to the window.

use super::{Coming, Now, ON_ITS_WAY, OnTrack, OutOfRange, Run};
use headless::Quantize;

impl Run {
    pub(super) fn look(&self) -> Result<Now, OutOfRange> {
        let (heard, performance) = (self.player.heard()?, self.player.performance());
        let song = self.player.song();
        let mut causes = std::collections::HashMap::new();
        let on = |track: usize| {
            let launched = self.launched.get(&song.track_id(track));
            let launched = launched.map_or(&[][..], Vec::as_slice);
            let on = |at| launched.iter().find(|launch| launch.at == at);
            let (source, since) = performance.source_at(track, heard);
            let next = performance.coming_after(track, heard).map(|next| {
                let launch = on(next.at);
                if let Some(cause) = launch.and_then(|launch| launch.cause.as_ref()) {
                    causes.insert(song.track_id(track), cause.clone());
                }
                Ok(Coming {
                    at: performance.place(next.at)?,
                    to: next.to,
                    row: launch.and_then(|launch| launch.row),
                    held: launch.is_some_and(|launch| launch.held),
                })
            });
            Ok(OnTrack {
                source,
                since,
                row: since.and_then(on).and_then(|launch| launch.row),
                next: next.transpose()?,
            })
        };
        let lands = |scene| {
            let launch = self.player.would_land(scene, Quantize::Bar).ok()?;
            performance.place(launch.position).ok()
        };
        let tracks = (0..song.track_count()).map(on);
        let position = self.position()?;
        let rate = self.player.song().tempo().sample_rate();
        Ok(Now {
            position,
            place: performance.place(position)?,
            speed: performance.route().speed_at(self.heard()?)?,
            settled: self.player.settled(rate / ON_ITS_WAY)?,
            tracks: tracks.collect::<Result<_, _>>()?,
            causes,
            lands: self.scenes.iter().map(lands).collect(),
            changing: self.player.is_changing() || self.waiting.is_some(),
            changes: self.changes,
            late: self.player.health().late,
            too_fast: self.player.too_fast(),
            controls: (0..self.player.song().control_count())
                .map(|control| self.player.control(control))
                .collect(),
            held: (0..song.control_count())
                .map(|control| self.player.held_control(control).is_some())
                .collect(),
            touched: self.touched,
        })
    }
}
