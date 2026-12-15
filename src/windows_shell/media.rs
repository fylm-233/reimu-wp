use super::Action;
use crate::Snapshot;
use std::sync::mpsc::Sender;
use windows::{
    core::{Result, HSTRING},
    Foundation::{TimeSpan, TypedEventHandler},
    Media::*,
    Win32::{
        Foundation::HWND,
        System::WinRT::{ISystemMediaTransportControlsInterop, RoGetActivationFactory},
    },
};

pub(super) struct Media {
    controls: SystemMediaTransportControls,
    buttons: i64,
    seek: Option<i64>,
    current: Option<usize>,
    playing: Option<bool>,
    seconds: Option<(u64, u64)>,
}

fn time(seconds: f64) -> TimeSpan {
    TimeSpan {
        Duration: (seconds * 10_000_000.0) as i64,
    }
}
impl Media {
    pub fn new(hwnd: HWND, tx: Sender<Action>) -> Result<Self> {
        let controls: SystemMediaTransportControls = unsafe {
            let factory: ISystemMediaTransportControlsInterop = RoGetActivationFactory(
                &HSTRING::from("Windows.Media.SystemMediaTransportControls"),
            )?;
            factory.GetForWindow(hwnd)?
        };
        controls.SetIsEnabled(false)?;
        controls.SetIsNextEnabled(true)?;
        controls.SetIsPreviousEnabled(true)?;
        controls.SetIsPlayEnabled(true)?;
        controls.SetIsPauseEnabled(true)?;
        let events = tx.clone();
        let buttons = controls.ButtonPressed(&TypedEventHandler::<
            SystemMediaTransportControls,
            SystemMediaTransportControlsButtonPressedEventArgs,
        >::new(move |_, args| {
            if let Some(args) = args.as_ref() {
                use SystemMediaTransportControlsButton as B;
                let action = match args.Button()? {
                    B::Next => Action::Next,
                    B::Previous => Action::Previous,
                    B::Play => Action::Play,
                    B::Pause => Action::Pause,
                    _ => return Ok(()),
                };
                let _ = events.send(action);
            }
            Ok(())
        }))?;
        let seek = controls
            .PlaybackPositionChangeRequested(&TypedEventHandler::<
                SystemMediaTransportControls,
                PlaybackPositionChangeRequestedEventArgs,
            >::new(move |_, args| {
                if let Some(args) = args.as_ref() {
                    let _ = tx.send(Action::Seek(
                        args.RequestedPlaybackPosition()?.Duration as f64 / 10_000_000.0,
                    ));
                }
                Ok(())
            }))
            .ok();
        Ok(Self {
            controls,
            buttons,
            seek,
            current: None,
            playing: None,
            seconds: None,
        })
    }
    pub fn sync(&mut self, s: &Snapshot) -> Result<()> {
        let c = &self.controls;
        let Some(track) = s.current_track() else {
            if self.current.is_some() {
                c.SetIsEnabled(false)?;
                self.current = None;
            }
            return Ok(());
        };
        if self.current != s.current {
            let display = c.DisplayUpdater()?;
            display.ClearAll()?;
            display.SetType(MediaPlaybackType::Music)?;
            let music = display.MusicProperties()?;
            music.SetTitle(&HSTRING::from(&track.title))?;
            music.SetArtist(&HSTRING::from(&track.artist))?;
            music.SetAlbumTitle(&HSTRING::from(&track.album))?;
            display.Update()?;
            c.SetIsEnabled(true)?;
            self.current = s.current;
            self.playing = None;
        }
        if self.playing != Some(s.playing) {
            c.SetPlaybackStatus(if s.playing {
                MediaPlaybackStatus::Playing
            } else {
                MediaPlaybackStatus::Paused
            })?;
            self.playing = Some(s.playing);
            self.seconds = None;
        }
        let seconds = (s.position as u64, s.duration as u64);
        if s.duration > 0.0 && self.seconds != Some(seconds) {
            let t = SystemMediaTransportControlsTimelineProperties::new()?;
            t.SetStartTime(time(0.0))?;
            t.SetMinSeekTime(time(0.0))?;
            t.SetEndTime(time(s.duration))?;
            t.SetMaxSeekTime(time(s.duration))?;
            t.SetPosition(time(s.position.clamp(0.0, s.duration)))?;
            c.UpdateTimelineProperties(&t)?;
            self.seconds = Some(seconds);
        }
        Ok(())
    }
}
impl Drop for Media {
    fn drop(&mut self) {
        let _ = self.controls.RemoveButtonPressed(self.buttons);
        if let Some(token) = self.seek {
            let _ = self.controls.RemovePlaybackPositionChangeRequested(token);
        }
        let _ = self.controls.SetIsEnabled(false);
    }
}
