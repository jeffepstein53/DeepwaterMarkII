//! Services of the "news" domain, ported from the Qt app's src/wire and src/news: the real-time wire and its archive,
//! the economic calendar and its actuals (Myfxbook, wire headlines, statistics offices), release histories, the news
//! feed and its articles, the automated read, the translation hooks, the trading sessions. Typed wrappers: ui/api/{wire,news,calendar}.ts.
pub mod actualspace;
pub mod article;
pub mod autoread;
pub mod calendar;
pub mod feed;
pub mod headline;
pub mod history;
pub mod official;
pub mod preload;
pub mod robots;
pub mod rss;
pub mod sessions;
pub mod translate;
pub mod tvpage;
pub mod util;
pub mod value;
pub mod wire;

use chrono::{DateTime, Duration, NaiveDate, Utc};
use dw_core::Registry;
use serde::Deserialize;
use serde_json::Value as J;

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase")]
struct ItemsArgs {
    #[serde(default)]
    filter: wire::Filter,
    max: Option<i64>,
}
#[derive(Deserialize)]
struct Range {
    from: DateTime<Utc>,
    to: DateTime<Utc>,
}
#[derive(Deserialize)]
struct OwnerActive {
    owner: String,
    active: bool,
}
#[derive(Deserialize, Default)]
struct WeekArgs {
    /// Any day of the week (YYYY-MM-DD); default: this week. Or an offset in weeks from this week.
    week: Option<NaiveDate>,
    offset: Option<i64>,
    /// load the week now rather than answer from its file (the background daemon)
    #[serde(default)]
    wait: bool,
}
#[derive(Deserialize)]
struct Key {
    key: String,
}
#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase")]
struct LateArgs {
    late_sec: Option<i64>,
}
#[derive(Deserialize, Default)]
struct Limit {
    limit: Option<usize>,
}
#[derive(Deserialize)]
struct Id {
    id: String,
}
#[derive(Deserialize)]
struct Channel {
    channel: String,
}
#[derive(Deserialize)]
struct TvReport {
    #[serde(default)]
    state: String,
    /// the app page's origin and the player page's URL (what YouTube sees as the origin)
    #[serde(default)]
    page: String,
    #[serde(default)]
    player: String,
}
#[derive(Deserialize)]
struct Url {
    url: String,
}
#[derive(Deserialize)]
struct TitleText {
    title: String,
    #[serde(default)]
    text: String,
}
#[derive(Deserialize)]
struct Texts {
    texts: Vec<String>,
    #[serde(default)]
    lang: String,
}
#[derive(Deserialize)]
struct Text {
    text: String,
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct WeekView {
    week: NaiveDate,
    current_week: NaiveDate,
    events: Vec<calendar::EventView>,
    note: String,
    has_data: bool,
    last_refresh: Option<DateTime<Utc>>,
    last_actuals: Option<DateTime<Utc>>,
    attribution: String,
}

fn week_view(w: NaiveDate) -> WeekView {
    WeekView {
        week: w,
        current_week: calendar::current_week(),
        events: calendar::events_of(w).iter().map(calendar::EventView::of).collect(),
        note: calendar::week_note(w),
        has_data: calendar::has_data(w),
        last_refresh: calendar::last_refresh(),
        last_actuals: calendar::last_actuals(),
        attribution: wire::attribution(),
    }
}

pub fn register(r: &mut Registry) {
    wire::register_sources(r);
    calendar::register_sources(r);
    history::register_sources(r);
    official::register_sources(r);
    feed::register_sources(r);

    // the translations made since the last save, written as a phone's app goes to the background (ended there without
    // notice, it lost them)
    r.on_save(translate::flush);

    // background services that run from launch in the Qt app: the wire archive, the calendar's recording and actuals
    r.on_start(|| {
        // DW_NEWS_SELFTEST (the Qt app's WireBridge::start): the data-headline self-test and the archive review on
        // stderr, then the app ends with the number of failed cases as its exit code
        if std::env::var_os("DW_NEWS_SELFTEST").is_some() {
            let fails = headline::self_test();
            dw_core::procs::quit();
            std::process::exit(fails);
        }
        wire::start();
        calendar::start_background();
    });

    // ---------------------------------------------------------------------------------------- wire
    r.method("wire.items", |a: ItemsArgs| async move { Ok(wire::items(a.filter, a.max.unwrap_or(-1)).iter().map(wire::view).collect::<Vec<_>>()) });
    r.method("wire.counts", |_: J| async { Ok(wire::counts()) });
    r.method("wire.between", |a: Range| async move {
        Ok(tokio::task::spawn_blocking(move || wire::between(a.from, a.to)).await?.iter().map(wire::view).collect::<Vec<_>>())
    });
    r.method("wire.movers", |_: J| async { Ok(wire::movers()) });
    r.method("wire.status", |_: J| async { Ok(wire::status()) });
    // the first archived day (YYYY-MM-DD), from the archive's file names; null when there is none (Session Recap's note)
    r.method("wire.archiveStart", |_: J| async {
        let mut days: Vec<String> = std::fs::read_dir(dw_core::paths::data("wire"))
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|e| e.file_name().to_str().and_then(|n| n.strip_suffix(".jsonl")).filter(|d| d.len() == 10).map(str::to_string))
            .collect();
        days.sort();
        Ok(days.into_iter().next())
    });
    // News › Squawk's TV: the official embed player (the Qt app's TvPane kYouTube)
    r.source(dw_core::Source {
        id: "youtube-embed".into(),
        publisher: "YouTube (channels' own live streams)".into(),
        hosts: vec!["www.youtube.com".into(), "www.youtube-nocookie.com".into()],
        access: dw_core::Access::Keyless,
        pace_ms: 1000,
        data: "Official embed player of the channels' live streams (Bloomberg Television, Yahoo Finance, CNBC Television)".into(),
        terms: "YouTube Terms / API Services policies allow embedding public videos with the official player; nothing is downloaded or re-hosted by the app; loaded only while News › Squawk is visible".into(),
        pages: vec!["news/squawk".into()],
        ..Default::default()
    });
    r.method("wire.setActive", |a: OwnerActive| async move {
        wire::set_active(&a.owner, a.active);
        Ok(())
    });
    r.method("wire.refresh", |_: J| async {
        wire::refresh_now();
        Ok(())
    });
    r.method("wire.threshold", |a: Id| async move { Ok(Some(wire::threshold(&a.id)).filter(|t| t.is_finite())) });
    r.method("wire.sessions", |a: Range| async move { Ok(sessions::sessions_between(a.from, a.to)) });

    // ---------------------------------------------------------------------------------------- calendar
    r.method("calendar.week", |a: WeekArgs| async move {
        let cur = calendar::current_week();
        let w = match (a.week, a.offset) {
            (Some(d), _) => util::week_start(d),
            (None, Some(o)) => cur + Duration::days(7 * o),
            _ => cur,
        };
        if a.wait {
            calendar::load(w).await;
        } else {
            calendar::load_shown(w).await;
        }
        Ok(week_view(w))
    });
    r.method("calendar.cached", |a: WeekArgs| async move {
        let w = a.week.map(util::week_start).unwrap_or_else(calendar::current_week);
        Ok(week_view(w))
    });
    r.method("calendar.events", |a: Range| async move { Ok(calendar::events_between(a.from, a.to).iter().map(calendar::EventView::of).collect::<Vec<_>>()) });
    r.method("calendar.event", |a: Key| async move { Ok(calendar::find_event(&a.key).map(|e| calendar::EventView::of(&e))) });
    r.method("calendar.history", |a: Key| async move {
        let e = calendar::find_event(&a.key).ok_or_else(|| anyhow::anyhow!("unknown event"))?;
        Ok(history::fetch(&e).await)
    });
    r.method("calendar.recordedReleases", |a: Key| async move {
        let sk = a.key.clone();
        Ok(tokio::task::spawn_blocking(move || calendar::recorded_releases(&sk)).await?)
    });
    // the app shell's watchdog: releases still without a figure 30 min after their time
    r.method("calendar.missingResults", |_: J| async move { Ok(calendar::missing_results(1800, None).iter().map(calendar::EventView::of).collect::<Vec<_>>()) });
    r.method("calendar.missing", |a: LateArgs| async move { Ok(calendar::missing_results(a.late_sec.unwrap_or(1800), None).iter().map(calendar::EventView::of).collect::<Vec<_>>()) });
    r.method("calendar.recordedWeeks", |_: J| async { Ok(calendar::recorded_weeks()) });
    r.method("calendar.refresh", |_: J| async {
        calendar::refresh().await;
        Ok(())
    });
    r.method("calendar.refreshActuals", |_: J| async {
        calendar::fetch_myfxbook().await;
        Ok(calendar::last_actuals())
    });
    r.method("calendar.parseHeadline", |a: Text| async move {
        Ok(headline::parse_data_headline(&a.text).map(|h| {
            serde_json::json!({"currency": h.currency, "country": h.country, "indicator": h.indicator, "period": h.period, "name": h.name,
                "actual": h.actual, "forecast": h.forecast, "previous": h.previous, "revised": h.revised, "structured": h.structured})
        }))
    });

    // ---------------------------------------------------------------------------------------- news feed
    r.method("feed.stories", |a: Limit| async move { Ok(feed::snapshot(a.limit)) });
    r.method("feed.story", |a: Id| async move { Ok(feed::find(&a.id)) });
    r.method("feed.setActive", |a: OwnerActive| async move {
        feed::set_active(&a.owner, a.active);
        Ok(())
    });
    r.method("feed.refresh", |_: J| async {
        feed::poll(true).await;
        Ok(feed::snapshot(None))
    });
    r.method("feed.image", |a: Url| async move { Ok(feed::image(&a.url).await) });
    // the reader's article: read from the story's page when the feed gives a summary only (article.rs)
    r.method("feed.article", |a: Id| async move { Ok(article::read(&a.id).await) });
    // a story's preview picture: the feed's, else its page's og:image (fetched behind the page's other requests)
    r.method("feed.cover", |a: Id| async move { Ok(article::cover(&a.id).await) });
    // the daemon, every 15 min: the feed refreshed, then its images and translations prepared (preload.rs), within
    // `budget` seconds
    r.method("feed.preload", |a: J| async move {
        let budget = std::time::Duration::from_secs(a.get("budget").and_then(|b| b.as_u64()).unwrap_or(300));
        let t = std::time::Instant::now();
        feed::poll(true).await;
        Ok(preload::run(budget.saturating_sub(t.elapsed())).await)
    });
    r.method("feed.classify", |a: TitleText| async move {
        let mut s = feed::Story { title: a.title, summary: a.text, ..Default::default() };
        feed::classify(&mut s);
        Ok(s)
    });
    r.method("news.autoRead", |a: TitleText| async move { Ok(autoread::auto_read(&a.title, &a.text)) });

    // ---------------------------------------------------------------------------------------- translation
    r.method("translate.state", |_: J| async { Ok(translate::state()) });
    r.method("translate.cached", |a: Texts| async move { Ok(translate::cached(&a.texts)) });
    r.method("translate.texts", |a: Texts| async move { Ok(translate::translate(&a.texts, if a.lang.is_empty() { "fr" } else { &a.lang }).await) });

    // ---------------------------------------------------------------------------------------- Squawk TERMINAL TV
    r.method("squawk.tvPage", |a: Channel| async move { Ok(serde_json::json!({ "url": tvpage::page_url(&a.channel).await })) });
    // DW_SQUAWK_TV_REPORT (test hook): the pane reports each player message, written to stderr for scripts
    r.method("squawk.tvReport", |a: TvReport| async move {
        if std::env::var_os("DW_SQUAWK_TV_REPORT").is_some() {
            eprintln!("[squawk-tv] {} page={} player={}", a.state.chars().take(80).collect::<String>(), a.page.chars().take(80).collect::<String>(), a.player.chars().take(120).collect::<String>());
        }
        Ok(())
    });
}
