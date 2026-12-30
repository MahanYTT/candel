// Candel native market access and quote controls. AGPL-3.0-or-later.
use super::view::{bold, button, col, input, muted, primary, row};
use super::*;
use candel_feed::{StockKeySource, StockQuote};
use gpui::{Div, Stateful};
// A verified reference belongs to this user-requested observation only. Do not
// mutate the underlying directory row, currency, watchlist or chart identity.
enum NativeClose {
    Exact(Box<candel_feed::PublishedClose>),
    Verified(Box<candel_feed::OpenFigiTwseClose>),
}
impl NativeClose {
    fn published(&self) -> &candel_feed::PublishedClose {
        match self {
            Self::Exact(q) => q,
            Self::Verified(v) => &v.published,
        }
    }
    fn matches(&self, hit: &SearchHit) -> bool {
        let q = self.published();
        q.symbol == hit.symbol
            && q.mic_code == hit.symbol.exchange
            && match self {
                Self::Exact(_) => {
                    Terminal::twse_allowed(hit)
                        && Some(q.currency.as_str()) == hit.currency.as_deref()
                        && q.instrument_type == hit.kind
                }
                Self::Verified(v) => {
                    candel_feed::twse_openfigi_eligible(hit)
                        && q.currency == "TWD"
                        && q.instrument_type == "Common Stock"
                        && !v.venue_figi.is_empty()
                }
            }
    }
}
pub(super) struct MarketUi {
    pub key_input: Entity<TextInput>,
    pub(super) quote_focus: gpui::FocusHandle,
    pub access_open: bool,
    pub(super) twse_focus: gpui::FocusHandle,
    twse_lane: Lane,
    twse: Option<NativeClose>,
    twse_error: String,
    access_note: String,
    quote_lane: Lane,
    quote: Option<StockQuote>,
    quote_error: String,
}
impl MarketUi {
    pub fn new(cx: &mut Context<Terminal>) -> Self {
        Self {
            quote_focus: cx.focus_handle().tab_index(0).tab_stop(true),
            key_input: cx.new(|cx| TextInput::secret("Paste a Twelve Data API key", cx)),
            access_open: false,
            twse_focus: cx.focus_handle().tab_index(0).tab_stop(true),
            twse_lane: Lane::default(),
            twse: None,
            twse_error: String::new(),
            access_note: String::new(),
            quote_lane: Lane::default(),
            quote: None,
            quote_error: String::new(),
        }
    }
    #[cfg(feature = "native-qa")]
    pub(super) fn qa_quote(&self) -> Option<&StockQuote> {
        self.quote.as_ref()
    }
    #[cfg(feature = "native-qa")]
    pub(super) fn qa_quote_status(&self) -> (bool, &str) {
        (self.quote_lane.task.is_some(), &self.quote_error)
    }
    pub(super) fn cancel_quote(&mut self) -> bool {
        if self.quote_lane.task.is_none() {
            if self.twse_lane.task.is_none() {
                return false;
            }
            self.twse_lane.stop();
            self.twse_error = "Request cancelled.".into();
            return true;
        }
        self.quote_lane.stop();
        self.quote_error = "Request cancelled.".into();
        true
    }
    #[cfg(feature = "native-qa")]
    pub(super) fn qa_twse(&self) -> (bool, Option<&candel_feed::PublishedClose>, &str) {
        (
            self.twse_lane.task.is_some(),
            self.twse.as_ref().map(NativeClose::published),
            &self.twse_error,
        )
    }
    #[cfg(feature = "native-qa")]
    pub(super) fn qa_twse_reference(&self) -> Option<&candel_feed::OpenFigiTwseClose> {
        match self.twse.as_ref() {
            Some(NativeClose::Verified(v)) => Some(v),
            _ => None,
        }
    }
    pub fn clear_quote(&mut self) {
        self.twse_lane.stop();
        self.twse = None;
        self.twse_error.clear();
        self.quote_lane.stop();
        self.quote = None;
        self.quote_error.clear();
    }
}
fn counted(n: u64) -> String {
    let raw = n.to_string();
    let mut result = String::with_capacity(raw.len() + raw.len() / 3);
    for (i, c) in raw.chars().enumerate() {
        if i > 0 && (raw.len() - i).is_multiple_of(3) {
            result.push(',');
        }
        result.push(c);
    }
    result
}
fn published_activity(
    session: &candel_feed::PublishedSession,
    volume_unit: Option<&str>,
) -> (String, String) {
    let opening = format!(
        "Open {} · High {} · Low {}",
        session.open_decimal.as_deref().unwrap_or("not reported"),
        session.high_decimal.as_deref().unwrap_or("not reported"),
        session.low_decimal.as_deref().unwrap_or("not reported")
    );
    let volume = match (session.volume, volume_unit) {
        (Some(v), Some("shares")) => format!("{} shares", counted(v)),
        (Some(v), Some("fund_units")) => format!("{} fund units", counted(v)),
        (Some(v), _) => format!("{} (unit not supplied)", counted(v)),
        (None, _) => "not reported".into(),
    };
    (
        opening,
        format!(
            "Volume {volume} · Transactions {}",
            session
                .transactions
                .map(counted)
                .unwrap_or_else(|| "not reported".into())
        ),
    )
}
fn timestamp(s: i64) -> String {
    chrono::DateTime::from_timestamp(s, 0)
        .map(|d| d.format("%Y-%m-%d %H:%M UTC").to_string())
        .unwrap_or_else(|| "Provider time unavailable".into())
}
impl Terminal {
    pub(super) fn open_market_access(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.results_open {
            self.dismiss_search(w, cx);
        }
        self.desk.playing = false;
        self.desk.reset_tool();
        self.market_ui.access_note.clear();
        self.market_ui
            .key_input
            .update(cx, |field, cx| field.reset(w, cx));
        self.market_ui.access_open = true;
        self.market_ui
            .key_input
            .read(cx)
            .focus_handle(cx)
            .focus(w, cx);
        cx.notify();
    }
    pub(super) fn close_market_access(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.market_ui
            .key_input
            .update(cx, |field, cx| field.reset(w, cx));
        self.market_ui.access_open = false;
        self.root_focus.focus(w, cx);
        cx.notify();
    }
    pub(super) fn save_market_key(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        // Read the value exactly once. Never show it, put it on the clipboard, or
        // put it in a diagnostic, event payload, persisted state or model context.
        let result = self
            .router
            .set_stock_key(Some(self.market_ui.key_input.read(cx).content.as_ref()));
        self.market_ui
            .key_input
            .update(cx, |field, cx| field.reset(w, cx));
        if result.is_err() {
            self.market_ui.access_note = "Not saved. Enter a valid Twelve Data API key.".into();
            cx.notify();
            return;
        }
        self.credentials_changed("Session key set. No request has been sent.", cx);
    }
    fn credentials_changed(&mut self, note: &str, cx: &mut Context<Self>) {
        // This preference applies only to Twelve Data, not an already published TWSE close.
        self.market_ui.quote_lane.stop();
        self.market_ui.quote = None;
        self.market_ui.quote_error.clear();
        if self
            .equity_listing()
            .is_some_and(|h| h.market_provider_id() == Some("twelve"))
            && self.history_request != HistoryRequest::Import
        {
            self.fetch.stop();
            self.data_error =
                "Market data access changed. Retry to fetch history with the current setting."
                    .into();
        }
        self.market_ui.access_note = note.into();
        cx.notify();
    }
    pub(super) fn market_access_form(&self, w: &Window, cx: &mut Context<Self>) -> Stateful<Div> {
        let status=match self.router.stock_key_source() {
            Ok(StockKeySource::Session)=>"Using the key entered for this session.",
            Ok(StockKeySource::Environment)=>"Using a key from the launch environment.",
            Ok(StockKeySource::NotConfigured)=>"No market-data key is configured.",
            Err(_)=>"The configured key could not be used. Enter a valid session key or check the launch environment.",
        };
        col().id("market-access-form").track_focus(&self.modal_focus).role(gpui::Role::Dialog).aria_label("Market data access").overflow_y_scroll().p_4().gap_3()
            .child(row().justify_between().gap_2().child(bold("Market data access").text_size(px(19.)))
                .child(button("close-market-access","Close",false).on_click(cx.listener(|s,_,w,cx|s.close_market_access(w,cx)))))
            .child(muted(status))
            .child(muted("Quotes and historical bars use Twelve Data. Your plan determines the exchanges and delay. A stock in the directory is not a promise of price access."))
            .child(bold("Twelve Data API key"))
            .child(input(&self.market_ui.key_input,w,cx))
            .child(muted("Masked, used only in this process and never saved to disk. Setting a key does not fetch prices."))
            .child(row().gap_2().flex_wrap()
                .child(primary("save-market-key","Use session key").on_click(cx.listener(|s,_,w,cx|s.save_market_key(w,cx))))
                .child(button("forget-market-key","Disable for this session",false).on_click(cx.listener(|s,_,w,cx|{
                    s.market_ui.key_input.update(cx,|field,cx|field.reset(w,cx));
                    if s.router.set_stock_key(None).is_ok() {s.credentials_changed("Market credentials disabled for this session.",cx);}
                    else { s.market_ui.access_note="Could not change market credentials.".into(); cx.notify(); }
                })))
                .child(button("environment-market-key","Use launch setting",false).track_focus(&self.modal_last).on_click(cx.listener(|s,_,w,cx|{
                    s.market_ui.key_input.update(cx,|field,cx|field.reset(w,cx));
                    s.router.use_environment_stock_key();
                    s.credentials_changed("Launch setting selected. No request has been sent.",cx);
                }))))
            .when(!self.market_ui.access_note.is_empty(),|e|e.child(bold(self.market_ui.access_note.clone())))
            .child(muted("On restart, Candel checks TWELVE_DATA_API_KEY again. An offline CSV or a supported public crypto pair does not need a stock key."))
    }
    pub(super) fn uses_twelve_history(&self) -> bool {
        self.listing.as_ref().is_some_and(|h| {
            h.reference_provider == Some(candel_feed::ReferenceProvider::TwelveData)
                && (self
                    .chart
                    .as_ref()
                    .is_some_and(|c| c.series.symbol == h.symbol)
                    || self
                        .price_history
                        .as_ref()
                        .is_some_and(|p| p.data.symbol == h.symbol))
        })
    }
    pub(super) fn equity_listing(&self) -> Option<&SearchHit> {
        self.listing.as_ref().filter(|h| {
            h.market_provider_id() == Some("twelve")
                || Self::twse_allowed(h)
                || candel_feed::twse_openfigi_eligible(h)
        })
    }
    fn fetch_quote(&mut self, cx: &mut Context<Self>) {
        if self.market_ui.quote_lane.task.is_some() {
            return;
        }
        let Some(hit) = self
            .equity_listing()
            .filter(|h| h.market_provider_id() == Some("twelve"))
            .cloned()
        else {
            return;
        };
        let expected = hit.clone();
        let router = self.router.clone();
        self.market_ui.quote_error.clear();
        let job = self.runtime.spawn(async move {
            router
                .fetch_stock_quote(&hit)
                .await
                .map_err(|e| e.to_string())
        });
        let id = self.market_ui.quote_lane.begin(job.abort_handle());
        cx.notify();
        cx.spawn(async move |entity, cx| {
            let outcome = job
                .await
                .unwrap_or_else(|_| Err("Quote request interrupted.".into()));
            let _ = entity.update(cx, |this, cx| {
                if !this.market_ui.quote_lane.finish(id)
                    || !this.equity_listing().is_some_and(|now| {
                        now.symbol == expected.symbol && now.currency == expected.currency
                    })
                {
                    return;
                }
                match outcome {
                    Ok(quote)
                        if quote.symbol == expected.symbol
                            && expected
                                .currency
                                .as_deref()
                                .is_none_or(|c| c == quote.currency) =>
                    {
                        this.market_ui.quote = Some(quote);
                    }
                    Ok(_) => {
                        this.market_ui.quote_error =
                            "Provider returned a different listing or currency. Quote withheld."
                                .into()
                    }
                    Err(error) => this.market_ui.quote_error = error,
                }
                cx.notify();
            });
        })
        .detach();
    }
    pub(super) fn quote_panel(&self, cx: &mut Context<Self>) -> Div {
        let busy = self.market_ui.quote_lane.task.is_some();
        let q = self.market_ui.quote.as_ref();
        if !self
            .equity_listing()
            .is_some_and(|h| h.market_provider_id() == Some("twelve"))
        {
            return if self
                .equity_listing()
                .is_some_and(|h| Self::twse_allowed(h) || candel_feed::twse_openfigi_eligible(h))
            {
                self.twse_panel(cx)
            } else {
                col().child(muted(
                    "No priced quote source is verified for this directory record.",
                ))
            };
        }
        let mut panel = col()
            .gap_2()
            .pt_2()
            .when(self.equity_listing().is_some_and(Self::twse_allowed),|p|p.child(self.twse_panel(cx)))
            .child(bold("Twelve Data daily quote"))
            .child(muted(
            "Requested separately from chart history. Nothing streams or refreshes automatically.",
        ));
        if let Some(q) = q {
            panel = panel
                .child(bold(format!(
                    "{} {} · {}",
                    chart::exact(q.close.raw(), 2),
                    q.currency,
                    q.symbol
                )))
                .child(muted(format!(
                    "Session {} · {} ({})",
                    q.session_date, q.exchange_name, q.mic_code
                )))
                .child(super::view::twelve_credit("quote-data-credit", cx))
                .child(muted("Prices may be delayed."))
                .child(muted(
                    q.daily_change()
                        .map(|(amount, pct)| {
                            format!(
                                "Against previous close: {} ({pct:+.2}%)",
                                chart::signed_exact(amount.raw())
                            )
                        })
                        .unwrap_or_else(|| {
                            "Previous close not supplied; daily change unavailable.".into()
                        }),
                ))
                .child(muted(
                    q.last_quote_at_s
                        .map(|t| format!("Latest minute bar: {}", timestamp(t)))
                        .unwrap_or_else(|| "No minute-bar time supplied.".into()),
                ))
                .child(muted(format!(
                    "Received: {} · {}",
                    timestamp(q.received_at_s),
                    match q.market_open {
                        Some(true) => "provider reported open",
                        Some(false) => "provider reported closed",
                        None => "market state not supplied",
                    }
                )));
        }
        if !self.market_ui.quote_error.is_empty() {
            let prefix = if q.is_some() {
                "Refresh failed. Showing the previous snapshot."
            } else {
                "Quote unavailable."
            };
            panel = panel.child(muted(format!("{prefix} {}", self.market_ui.quote_error)));
        }
        panel.child(
            row()
                .gap_2()
                .flex_wrap()
                .when(!busy, |r| {
                    r.child(
                        button(
                            "request-equity-quote",
                            if q.is_some() {
                                "Refresh quote"
                            } else {
                                "Request quote"
                            },
                            false,
                        )
                        .track_focus(&self.market_ui.quote_focus)
                        .on_click(cx.listener(|s, _, _, cx| s.fetch_quote(cx))),
                    )
                })
                .when(busy, |r| {
                    r.child(muted("Requesting quote…")).child(
                        button("cancel-equity-quote", "Cancel quote", false).on_click(cx.listener(
                            |s, _, _, cx| {
                                s.market_ui.quote_lane.stop();
                                s.market_ui.quote_error = "Request cancelled.".into();
                                cx.notify();
                            },
                        )),
                    )
                }),
        )
    }
}
impl Terminal {
    fn request_twse(&mut self, cx: &mut Context<Self>) {
        if self.market_ui.twse_lane.task.is_some() {
            return;
        }
        let Some(hit) = self
            .equity_listing()
            .filter(|h| Self::twse_allowed(h) || candel_feed::twse_openfigi_eligible(h))
            .cloned()
        else {
            return;
        };
        let expected = hit.clone();
        let router = self.router.clone();
        let job = self.runtime.spawn(async move {
            if candel_feed::twse_openfigi_eligible(&hit) {
                router
                    .fetch_twse_close_via_openfigi(&hit.symbol)
                    .await
                    .map(|q| NativeClose::Verified(Box::new(q)))
            } else {
                router
                    .fetch_twse_close(&hit)
                    .await
                    .map(|q| NativeClose::Exact(Box::new(q)))
            }
            .map_err(|e| e.to_string())
        });
        let id = self.market_ui.twse_lane.begin(job.abort_handle());
        self.market_ui.twse_error.clear();
        cx.notify();
        cx.spawn(async move|entity,cx|{
            let outcome=job.await.unwrap_or_else(|_|Err("Exchange close request interrupted.".into()));
            let _=entity.update(cx,|s,cx|{
                if !s.market_ui.twse_lane.finish(id) || s.equity_listing()!=Some(&expected){return;}
                match outcome {
                    Ok(q) if q.matches(&expected) => s.market_ui.twse=Some(q),
                    Ok(_)=>s.market_ui.twse_error="The public source returned another listing, type or currency. Close withheld.".into(),
                    Err(msg)=>s.market_ui.twse_error=msg,
                }
                cx.notify();
            });
        }).detach();
    }
    fn twse_panel(&self, cx: &mut Context<Self>) -> Div {
        let state = &self.market_ui;
        // Link the actual dated edition, not invariably the slower OAS mirror.
        let edition = state
            .twse
            .as_ref()
            .map(|q| q.published().resource_url)
            .unwrap_or(candel_feed::TWSE_DATASET_URL);
        let verify = self
            .equity_listing()
            .is_some_and(candel_feed::twse_openfigi_eligible);
        let mut pane=col().gap_2().pt_2().child(bold("Taiwan Stock Exchange")).child(muted(if verify {
            "This issuer record alone does not establish a trading currency or security class. On request, OpenFIGI checks the venue-specific TWD common stock, then TWSE supplies its dated close. No stock key, live quote or historical chart."
        } else {
            "Official published session close for this TWD listing. No stock key required. Not a current quote or chart history."
        }));
        if let Some(result) = &state.twse {
            let q = result.published();
            let (prices, activity) = published_activity(&q.session, q.volume_unit());
            pane = pane.child(muted(format!("Reported session activity · {}", q.currency)));
            pane=pane.child(bold(format!("{} {} · {}",q.close_decimal,q.currency,q.symbol)))
                .child(muted(format!("Trading session {} (Asia/Taipei) · {}",q.session_date,q.mic_code)))
                .child(muted(q.source_label())).child(muted(prices)).child(muted(activity))
                .child(muted(format!("Source snapshot retrieved {}. No minute price or prior close is provided by this source.",timestamp(q.received_at_s))));
        }
        if let Some(NativeClose::Verified(ref verified)) = state.twse {
            pane = pane
                .child(muted(format!(
                    "{}: {} · venue FIGI {}",
                    verified.reference_provider, verified.reference_name, verified.venue_figi
                )))
                .child(muted(format!(
                    "TWSE security: {} · listing identity checked {}",
                    verified.official_name,
                    timestamp(verified.published.reference_checked_at_s)
                )))
                .child(muted(
                    "Applies to this observation only. The original issuer record is unchanged.",
                ));
        }
        if !state.twse_error.is_empty() {
            pane = pane.child(muted(format!(
                "{} {}",
                if state.twse.is_some() {
                    "Refresh failed. Previous exchange close shown."
                } else {
                    "Exchange close unavailable."
                },
                state.twse_error
            )));
        }
        if state.twse_lane.task.is_some() {
            pane = pane
                .child(muted(if verify {
                    "Verifying the TWD listing and checking the published close."
                } else {
                    "Checking the published exchange close."
                }))
                .child(
                    button("stop-twse-close", "Cancel close request", false).on_click(cx.listener(
                        |s, _, _, cx| {
                            s.market_ui.twse_lane.stop();
                            s.market_ui.twse_error = "Request cancelled.".into();
                            cx.notify();
                        },
                    )),
                );
        } else {
            pane = pane.child(
                button(
                    "request-twse-close",
                    if verify && state.twse.is_none() {
                        "Verify TWD listing & show TWSE close"
                    } else if verify {
                        "Recheck listing & close"
                    } else if state.twse.is_some() {
                        "Refresh exchange close"
                    } else {
                        "Get published close"
                    },
                    false,
                )
                .track_focus(&state.twse_focus)
                .on_click(cx.listener(|s, _, _, cx| s.request_twse(cx))),
            );
        }
        if verify {
            pane = pane.child(muted(candel_feed::OPENFIGI_ATTRIBUTION)).child(
                row()
                    .gap_2()
                    .flex_wrap()
                    .child(
                        button("openfigi-source", "OpenFIGI reference ↗", false).on_click(
                            cx.listener(|_, _, _, cx| {
                                cx.open_url(candel_feed::OPENFIGI_REFERENCE_URL)
                            }),
                        ),
                    )
                    .child(button("openfigi-use", "OpenFIGI use ↗", false).on_click(
                        cx.listener(|_, _, _, cx| cx.open_url(candel_feed::OPENFIGI_USE_URL)),
                    )),
            );
        }
        pane.child(muted(candel_feed::TWSE_ATTRIBUTION)).child(
            row()
                .gap_2()
                .flex_wrap()
                .child(
                    button("twse-source", "Official dataset ↗", false)
                        .on_click(cx.listener(move |_, _, _, cx| cx.open_url(edition))),
                )
                .child(button("twse-license", "Data license ↗", false).on_click(
                    cx.listener(|_, _, _, cx| cx.open_url(candel_feed::TWSE_LICENSE_URL)),
                )),
        )
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reported_session_keeps_zero_unknown_and_units_separate() {
        let mut v = candel_feed::PublishedSession {
            open_decimal: None,
            high_decimal: Some("12.340".into()),
            low_decimal: None,
            volume: Some(0),
            transactions: None,
        };
        let (p, a) = published_activity(&v, Some("shares"));
        assert_eq!(p, "Open not reported · High 12.340 · Low not reported");
        assert_eq!(a, "Volume 0 shares · Transactions not reported");
        v.volume = Some(1_234_567);
        v.transactions = Some(0);
        assert_eq!(
            published_activity(&v, Some("fund_units")).1,
            "Volume 1,234,567 fund units · Transactions 0"
        );
        assert!(published_activity(&v, None).1.contains("unit not supplied"));
        v.volume = None;
        assert!(published_activity(&v, Some("shares"))
            .1
            .contains("Volume not reported"));
    }
    #[test]
    fn quote_time_displays_utc_and_never_uses_receipt_as_price_time() {
        assert_eq!(timestamp(0), "1970-01-01 00:00 UTC");
        assert_eq!(timestamp(i64::MAX), "Provider time unavailable");
    }
}
