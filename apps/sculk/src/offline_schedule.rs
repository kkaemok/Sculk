//! Explicitly time-bounded scheduler harness. It only uses the mock adapter.
use crate::{ConsoleMock, Host, Result};
use sculk_bot::{Event, RoomId, Schedule, StopReason};
use std::{sync::Arc, time::Duration};
use tokio::{sync::watch, time::Instant};

pub(super) fn run(host: &Host<'_>) -> Result<()> {
    let settings = &host.config.offline_schedule;
    if settings.timers.is_empty() {
        return Err("configure at least one offline timer".into());
    }
    let (mut storage, counters) = host.open_storage()?;
    let (mut bot, _) = host.compile(counters.clone())?;
    bot.outbound(Arc::new(ConsoleMock));
    if let Some(activity) = host.config.statistics.open(&host.offline_rooms()?)? {
        bot.activity(activity);
    }
    eprintln!(
        "Starting the Sculk {} offline scheduler.",
        crate::build_version::display()
    );
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?
        .block_on(async {
            let rooms = host.offline_rooms()?;
            let mut schedule = Schedule::new(&rooms)?;
            for timer in &settings.timers {
                schedule.add(
                    RoomId::new(timer.room)?,
                    Duration::from_millis(timer.after_ms),
                    timer.every_ms.map(Duration::from_millis),
                )?;
            }
            let deadline = Instant::now() + Duration::from_millis(settings.run_for_ms);
            let (stop, cancel) = watch::channel(false);
            let interrupt = tokio::signal::ctrl_c();
            tokio::pin!(interrupt);
            let mut completed = 0;
            while !schedule.is_empty() && completed < 256 {
                let event = tokio::select! { biased;
                    signal = &mut interrupt => { signal?; break; }
                    _ = tokio::time::sleep_until(deadline) => break,
                    event = schedule.next() => event,
                };
                let (sender, source) = sculk_bot::channel(1)?;
                sender.try_send(Event::Scheduled(event))?;
                drop(sender);
                let run = bot.run_source(source, cancel.clone());
                tokio::pin!(run);
                let report = tokio::select! { biased;
                    signal = &mut interrupt => {
                        signal?;
                        stop.send_replace(true);
                        run.await;
                        break;
                    }
                    _ = tokio::time::sleep_until(deadline) => {
                        stop.send_replace(true);
                        run.await;
                        break;
                    }
                    result = &mut run => result,
                };
                if report.stop != StopReason::Exhausted
                    || report.shutdown.is_err()
                    || report.failures != 0
                {
                    return Err("offline scheduled handler failed".into());
                }
                if let Some(storage) = &mut storage {
                    storage
                        .save(&counters)
                        .map_err(|_| "cannot save offline scheduled state")?;
                }
                completed += 1;
            }
            println!("Offline schedule ended. Events completed={completed}.");
            Ok(())
        })
}
