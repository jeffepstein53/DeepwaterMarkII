# Charts tab — origin and licences

The Charts tab (tauri/ui/pages/charts, tauri/src-tauri/crates/dw-charts) is a port of **Quant Terminal**
(quant-terminal/ at the repo root), used under its MIT licence:

    MIT License
    Copyright (c) 2026 Lewis Jackson

    Permission is hereby granted, free of charge, to any person obtaining a copy of this software and associated
    documentation files (the "Software"), to deal in the Software without restriction, including without limitation
    the rights to use, copy, modify, merge, publish, distribute, sublicense, and/or sell copies of the Software, and
    to permit persons to whom the Software is furnished to do so, subject to the following conditions:

    The above copyright notice and this permission notice shall be included in all copies or substantial portions
    of the Software.

    THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO
    THE WARRANTIES OF MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
    AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION OF
    CONTRACT, TORT OR OTHERWISE, ARISING FROM, OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS
    IN THE SOFTWARE.

The interface follows Quant Terminal's browser code; the indicators, backtests, quant checks, data providers, alerts
and local API are Rust ports of its JavaScript.

The chart is drawn with **TradingView Lightweight Charts** 5.2.1, as in Quant Terminal (Apache License 2.0,
Copyright 2023 TradingView, Inc.; https://www.apache.org/licenses/LICENSE-2.0). The chart settings window credits it
with a link to tradingview.com.

Custom indicators (JavaScript files) run in **QuickJS-ng** 0.16.2, as bundled by the `rquickjs-sys` 0.14 crate (MIT
License, Copyright (c) 2017-2026 Fabrice Bellard, 2017-2024 Charlie Gordon, 2023-2026 Ben Noordhuis, 2023-2026 Saúl
Ibarra Corretgé).

Pine Script® runs in **PineTS** 0.13.1 (tauri/third_party/pinets, by LuxAlgo / QuantForge, **AGPL-3.0-only**; full
text in tauri/third_party/pinets/LICENSE, origin in tauri/third_party/pinets/SOURCES.md), inside QuickJS-ng. Because
the app ships it, Deepwater as a whole is distributed under the AGPL-3.0 (LICENSE at the repo root; the user's choice,
2026-11-18). Pine Script® is a trademark of TradingView, Inc.; Deepwater and PineTS are not affiliated with
TradingView.

Deepwater is not affiliated with Quant Terminal, Part-Time Quant or TradingView.
Left out on purpose (user's choice, 2026-11-16): the Part-Time Quant Academy ribbon, the Help link to
part-timequant.com and the PTQ tab / connector.
